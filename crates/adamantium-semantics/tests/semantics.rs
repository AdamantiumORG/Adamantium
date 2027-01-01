#[test]
fn reports_duplicate_identifiers() {
    let tokens = adamantium_lexer::lex("name name").unwrap();
    assert_eq!(adamantium_semantics::analyze("name name", &tokens).len(), 1);
}

#[test]
fn duplicate_diagnostics_keep_source_order_and_spans() {
    let source = "first second first second first";
    let tokens = adamantium_lexer::lex(source).unwrap();
    let parsed = adamantium_parser::parse(source, &tokens);
    let resolution_errors = adamantium_semantics::resolve(&parsed).err().unwrap();
    let analysis_errors = adamantium_semantics::analyze(source, &tokens);
    for errors in [&resolution_errors, &analysis_errors] {
        assert_eq!(errors.len(), 3);
        for (error, identifier) in errors.iter().zip(&parsed.identifiers[2..]) {
            assert_eq!(error.span(), identifier.span);
            assert_eq!(
                error.message,
                format!("duplicate identifier '{}'", identifier.name)
            );
        }
    }
}

#[test]
fn name_resolution_and_type_checking_have_separate_outputs() {
    let source = "value";
    let tokens = adamantium_lexer::lex(source).unwrap();
    let parsed = adamantium_parser::parse(source, &tokens);
    let resolution = adamantium_semantics::resolve(&parsed).unwrap();
    assert_eq!(resolution.definitions.len(), 1);

    let mut types = adamantium_types::TypeInterner::default();
    let hir = adamantium_semantics::type_check(&resolution, &mut types);
    assert_eq!(hir.definitions[0].span, resolution.definitions[0].span);
    assert!(types.kind(hir.definitions[0].ty).is_some());
}

#[test]
fn records_lower_to_typed_fields_equality_and_match_control_flow() {
    let source = "record Point(x:int,y:int) {} fun main() { let p=Point(x=1,y=2); match p { Point(x=1,y=2) => { print.newline(42); }, _ => { print.newline(0); } } }";
    let parsed =
        adamantium_parser::mature::parse_modules(&[(String::new(), source.into())]).unwrap();
    let typed = adamantium_semantics::mature::check(&parsed).unwrap();
    assert_eq!(typed.classes[0].fields.len(), 2);
    assert!(
        typed
            .functions
            .iter()
            .any(|function| function.name == "Point____eq__")
    );
    let main = typed
        .functions
        .iter()
        .find(|function| function.name == "main")
        .unwrap();
    assert!(
        main.instructions
            .iter()
            .any(|instruction| matches!(instruction, adamantium_ir::typed::Statement::If(..)))
    );
}
