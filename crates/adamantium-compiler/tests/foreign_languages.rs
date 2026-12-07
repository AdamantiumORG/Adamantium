use adamantium_compiler::frontend_diagnostics;
use adamantium_diagnostics::{Applicability, Renderer};

#[test]
fn foreign_declarations_offer_precise_reviewable_edits() {
    for (source, foreign, replacement) in [
        ("let count = 10;", "let", "var"),
        ("fn calculate() {}", "fn", "fun"),
        ("def calculate():\n    pass", "def", "fun"),
        ("public class Counter() {}", "public", "pub"),
        ("function calculate() {}", "function", "fun"),
        ("const count = 10;", "const", "var static"),
        ("func calculate() {}", "func", "fun"),
        ("auto count = 10;", "auto", "var"),
        ("local count = 10;", "local", "var"),
        ("pub fn calculate() {}", "fn", "fun"),
    ] {
        let diagnostics = frontend_diagnostics(source);
        let diagnostic = diagnostics
            .iter()
            .find(|d| d.code == "E114")
            .unwrap_or_else(|| panic!("missing foreign diagnostic for {source}: {diagnostics:?}"));
        assert_eq!(
            &source[diagnostic.span().start as usize..diagnostic.span().end as usize],
            foreign
        );
        assert_eq!(diagnostic.suggestions.len(), 1);
        let suggestion = &diagnostic.suggestions[0];
        assert_eq!(suggestion.applicability, Applicability::MaybeIncorrect);
        assert_eq!(
            suggestion.apply(source).unwrap(),
            source.replacen(foreign, replacement, 1)
        );
    }
}

#[test]
fn valid_names_literals_comments_and_ambiguous_patterns_are_untouched() {
    for source in [
        "fun main(){ var let = 1; var fn = 2; let = fn; }",
        "fun function() {} fun main(){ function(); }",
        "fun main(){ var text = \"let count = 1;\"; /* fn calculate() {} */ }",
        "// def calculate():\nfun main() {}",
        "class Counter(pub value:int) { fun current() result:int { result=self.value; } }",
        "fun main(){ var x=None; var static y=1; print.newline(y); }",
        "fun main(){ object.append(1); object.push(1); console.log(1); }",
        "fun main(){ var null=1; var undefined=2; var nil=3; }",
        "fun main(){ receiver.function(); receiver.let = 1; }",
        "fun main(){ foo(let, fn); }",
    ] {
        assert!(
            frontend_diagnostics(source)
                .iter()
                .all(|d| d.code != "E114"),
            "{source}"
        );
    }
}

#[test]
fn multiple_languages_preserve_indentation_unicode_and_colored_diffs() {
    let source = "// café\nfun main(){\n    let first = 1;\n    local second = 2;\n}";
    let diagnostics = frontend_diagnostics(source);
    let foreign = diagnostics
        .iter()
        .filter(|d| d.code == "E114")
        .collect::<Vec<_>>();
    assert_eq!(foreign.len(), 2);
    let rendered = Renderer::new("main.ad", source, true).render(foreign[0]);
    assert!(
        rendered.contains("\x1b[31m   -     let first = 1;"),
        "{rendered}"
    );
    assert!(
        rendered.contains("\x1b[32m   +     var first = 1;"),
        "{rendered}"
    );
}

#[test]
fn disabling_foreign_hints_preserves_ordinary_errors() {
    let options = adamantium_compiler::FrontendOptions {
        foreign_language_suggestions: false,
    };
    assert!(
        adamantium_compiler::frontend_diagnostics_with_options("let count = 1;", options)
            .is_empty()
    );
    let errors = adamantium_compiler::frontend_diagnostics_with_options("var count = ;", options);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, "E110");
}

#[test]
fn comments_between_declaration_tokens_do_not_change_detection() {
    let source = "let /* name */ count = 1;";
    let diagnostic = frontend_diagnostics(source)
        .into_iter()
        .find(|d| d.code == "E114")
        .unwrap();
    assert_eq!(
        diagnostic.suggestions[0].apply(source).unwrap(),
        "var /* name */ count = 1;"
    );
}

#[test]
fn rust_literal_printing_gets_a_safe_printing_hint() {
    let source = "fun main(){ println!(\"hello\"); }";
    let diagnostics = frontend_diagnostics(source);
    let diagnostic = diagnostics.iter().find(|d| d.code == "E114").unwrap();
    assert_eq!(
        diagnostic.suggestions[0].apply(source).unwrap(),
        "fun main(){ print.newline(\"hello\"); }"
    );
    for source in [
        "fun main(){ println!(\"hello {}\", name); }",
        "fun main(){ println!(\"hello {name}\"); }",
        "fun println() {} fun main(){ println(); }",
        "fun main(){ receiver.println(\"hello\"); }",
    ] {
        assert!(
            frontend_diagnostics(source)
                .iter()
                .all(|d| d.code != "E114"),
            "{source}"
        );
    }
}

#[test]
fn go_short_declarations_offer_multiple_span_aware_edits() {
    let source = "fun main(){ count := 10; }";
    let diagnostic = frontend_diagnostics(source)
        .into_iter()
        .find(|d| d.code == "E114")
        .unwrap();
    assert_eq!(
        &source[diagnostic.span().start as usize..diagnostic.span().end as usize],
        ":="
    );
    assert_eq!(
        diagnostic.suggestions[0].apply(source).unwrap(),
        "fun main(){ var count = 10; }"
    );
}

#[test]
fn printing_edits_preserve_comments_between_macro_tokens() {
    let source = "fun main(){ println /* explanation */ !(\"hello\"); }";
    let diagnostic = frontend_diagnostics(source)
        .into_iter()
        .find(|d| d.code == "E114")
        .unwrap();
    assert_eq!(
        diagnostic.suggestions[0].apply(source).unwrap(),
        "fun main(){ print.newline /* explanation */ (\"hello\"); }"
    );
}

#[test]
fn rust_mutable_bindings_preserve_the_binding_name_and_spacing() {
    let source = "fun main(){ let mut count = 10; }";
    let diagnostic = frontend_diagnostics(source)
        .into_iter()
        .find(|d| d.code == "E114")
        .unwrap();
    assert_eq!(
        diagnostic.suggestions[0].apply(source).unwrap(),
        "fun main(){ var  count = 10; }"
    );
}

#[test]
fn lua_local_functions_explain_the_default_private_visibility() {
    let source = "local function calculate() {}";
    let diagnostic = frontend_diagnostics(source)
        .into_iter()
        .find(|d| d.code == "E114")
        .unwrap();
    assert_eq!(
        diagnostic.suggestions[0].apply(source).unwrap(),
        " fun calculate() {}"
    );
    assert!(diagnostic.suggestions[0].message.contains("private"));
}
