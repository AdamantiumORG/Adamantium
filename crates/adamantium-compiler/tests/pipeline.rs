#[test]
fn connects_compiler_layers() {
    assert!(
        adamantium_compiler::architecture_smoke_test("fun main")
            .unwrap()
            .contains("ret")
    );
}

#[test]
fn exposes_every_compiler_phase_in_order() {
    assert_eq!(
        adamantium_compiler::pipeline_layers(),
        [
            "lexer",
            "parser",
            "ast",
            "name-resolution",
            "type-checking",
            "hir",
            "mir",
            "ir",
            "codegen",
            "nasm",
            "linker",
        ]
    );
}

#[test]
fn reports_all_lexer_errors_in_one_compiler_pass() {
    let diagnostics = adamantium_compiler::architecture_smoke_test("? fun main ~")
        .expect_err("invalid characters should produce diagnostics");
    assert_eq!(diagnostics.len(), 2);
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code == "E100")
    );
    assert_eq!(diagnostics[0].span().start, 0);
    assert_eq!(diagnostics[1].span().start, 11);
    assert_eq!(diagnostics[0].stage, adamantium_diagnostics::Stage::Lexing);
}

#[test]
fn keeps_lexer_and_parser_diagnostics_separate() {
    let lexical = adamantium_compiler::architecture_smoke_test("var x = @;").unwrap_err();
    assert_eq!(lexical.len(), 1);
    assert_eq!(lexical[0].code, "E100");
    assert!(lexical[0].message.contains("unexpected character '@'"));

    let syntax = adamantium_compiler::architecture_smoke_test("var x = ;").unwrap_err();
    assert_eq!(syntax.len(), 1);
    assert_eq!(syntax[0].code, "E110");
    assert_eq!(syntax[0].message, "expected expression after '='");
    assert_eq!(syntax[0].stage, adamantium_diagnostics::Stage::Parsing);
}

#[test]
fn parser_recovery_reports_multiple_independent_diagnostics() {
    let diagnostics =
        adamantium_compiler::architecture_smoke_test("var first = ; var valid = 1; var second = ;")
            .unwrap_err();
    assert_eq!(diagnostics.len(), 2);
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.stage == adamantium_diagnostics::Stage::Parsing)
    );
    assert!(diagnostics[1].span().start > diagnostics[0].span().start);
}

#[test]
fn production_frontend_preflight_keeps_recovering_after_nested_errors() {
    let source = "fun main(){ var first = ; if true { var nested += ; } var final = ; }";
    let diagnostics = adamantium_compiler::frontend_diagnostics(source);
    assert_eq!(diagnostics.len(), 3);
    assert!(
        diagnostics
            .windows(2)
            .all(|pair| pair[0].span().start < pair[1].span().start)
    );
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code == "E110")
    );
}

#[test]
fn missing_semicolons_have_exact_machine_applicable_edits() {
    let source = "fun main() {\nvar first = 10\nvar second = 20\n}";
    let diagnostics = adamantium_compiler::frontend_diagnostics(source);
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(diagnostics[0].code, "E111");
    assert_eq!(diagnostics[0].span(), adamantium_lexer::Span::empty_at(27));
    let suggestions = diagnostics
        .iter()
        .flat_map(|d| d.suggestions.clone())
        .collect::<Vec<_>>();
    let fixed = adamantium_diagnostics::apply_machine_applicable(source, &suggestions).unwrap();
    assert_eq!(fixed, "fun main() {\nvar first = 10;\nvar second = 20;\n}");
    assert!(adamantium_compiler::frontend_diagnostics(&fixed).is_empty());
}

#[test]
fn unclosed_delimiter_has_a_cautious_insertion_suggestion() {
    let source = "fun main() { print.newline(1";
    let diagnostics = adamantium_compiler::frontend_diagnostics(source);
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(diagnostics[1].suggestions.len(), 1);
    assert_eq!(diagnostics[1].suggestions[0].edits[0].replacement, ")");
    assert_eq!(
        diagnostics[1].suggestions[0].applicability,
        adamantium_diagnostics::Applicability::MaybeIncorrect
    );
}

#[test]
fn unexpected_closing_delimiter_suggests_deleting_the_token() {
    let source = "fun main() {}]";
    let diagnostics = adamantium_compiler::frontend_diagnostics(source);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].suggestions.len(), 1);
    let fixed = diagnostics[0].suggestions[0].apply(source).unwrap();
    assert_eq!(fixed, "fun main() {}");
    assert!(adamantium_compiler::frontend_diagnostics(&fixed).is_empty());
}

#[test]
fn parenthesized_initializer_fix_is_inserted_after_the_closing_token() {
    let source = "fun main() { var x = (1) }";
    let diagnostics = adamantium_compiler::frontend_diagnostics(source);
    let fixed = diagnostics[0].suggestions[0].apply(source).unwrap();
    assert_eq!(fixed, "fun main() { var x = (1); }");
}

#[test]
fn closing_delimiter_suggestion_does_not_insert_inside_a_line_comment() {
    let source = "fun main() { // unfinished";
    let diagnostic = adamantium_compiler::frontend_diagnostics(source).remove(0);
    let fixed = diagnostic.suggestions[0].apply(source).unwrap();
    assert_eq!(fixed, "fun main() { // unfinished\n}");
    assert!(adamantium_compiler::frontend_diagnostics(&fixed).is_empty());
}
