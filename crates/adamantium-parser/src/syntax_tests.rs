use super::*;

#[test]
fn numeric_literal_keeps_legacy_dot_cast_tokens() {
    let tokens = lexer::lex("42.as(u64)").unwrap();
    assert!(matches!(tokens[0].0, tokens::Token::Number(ref value) if value == "42"));
    assert_eq!(tokens[1].0, tokens::Token::Symbol('.'));
    assert!(tokens[2].0.is_word("as"));
    assert_eq!(tokens[3].0, tokens::Token::Symbol('('));
    let result = parse("fun main() { let number=42.as(u64); }");
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn professional_mode_requires_explicit_concrete_types() {
    assert!(validate_professional("fun main() { var value=10:i32; }").is_ok());
    assert!(validate_professional("fun main() { var ch value=10:i32; }").is_ok());
    assert!(validate_professional("fun main() { var static value=10:i32; }").is_ok());
    assert!(validate_professional("fun main() { var value=10; }").is_err());
    assert!(validate_professional("fun main() { var value=10:int; }").is_err());
    assert!(validate_professional("fun add(value:int) result:i32 { result=value; }").is_err());
    assert!(
        validate_professional("class Item(pub value:int) { fun __new__() {} } fun main() {}")
            .is_err()
    );

    let static_by_default = parse_modules_with_mode(
        &[(
            String::new(),
            "fun main() { var value=10:i32; value=20; }".into(),
        )],
        true,
    )
    .unwrap_err();
    assert!(
        static_by_default.contains("cannot modify static variable 'value'"),
        "{static_by_default}"
    );
    assert!(
        parse_modules_with_mode(
            &[(
                String::new(),
                "fun main() { var ch value=10:i32; value=20; }".into(),
            )],
            true,
        )
        .is_ok()
    );
}

#[test]
fn refactored_frontend_preserves_single_and_multifile_results() {
    let source = "fun main() { var value=1+2; print.newline(value); }";
    let single = parse(source).unwrap();
    let multifile = parse_modules(&[(String::new(), source.into())]).unwrap();

    assert_eq!(single.functions.len(), multifile.functions.len());
    assert_eq!(single.functions[0].name, multifile.functions[0].name);
    assert_eq!(single.functions[0].types, multifile.functions[0].types);
    assert_eq!(
        single.functions[0].statements.len(),
        multifile.functions[0].statements.len()
    );

    let error = parse("fun main() { var value=@; }").unwrap_err();
    assert!(error.starts_with("1:24:"), "{error}");
}

#[test]
fn parses_package_modules_and_single_symbol_imports() {
    let files = vec![
        (
            "ExamplePackage".into(),
            "pub fun ping(_value:string) result:string { result=_value; }".into(),
        ),
        (
            "".into(),
            "mod ExamplePackage; use ExamplePackage:ping; fun main() { print.newline(ping(\"ok\")); }"
                .into(),
        ),
    ];
    assert!(parse_modules(&files).is_ok());
    assert_eq!(
        package_dependencies(&files[1].1).unwrap(),
        vec!["ExamplePackage"]
    );
}

#[test]
fn parses_argumentless_exit() {
    let program = parse("fun main() { exit(); print.newline(\"unreachable\"); }").unwrap();
    assert!(matches!(
        program.functions[0].statements[0],
        Statement::Exit(None)
    ));
    assert!(matches!(
        parse("fun main() { exit(code=7); }").unwrap().functions[0].statements[0],
        Statement::Exit(Some(Expr::Integer(7)))
    ));
    assert!(parse("fun main() { exit(1); }").is_err());
    assert!(parse("fun main() { exit; }").is_err());
}

#[test]
fn rejects_invalid_access_with_specific_diagnostics() {
    for body in [
        "var a = 1; a.missing();",
        "var a = 1; print.newline(a.field);",
        "var a = 1; print.newline(a[0]);",
        "var a = 1; a[0] = 2;",
        "var a = 1; a();",
        "var a = 1; print.newline(a());",
        "print.newline(module::value);",
        "module::call();",
        "var a = 1; var b = a.clamp(0,10);",
        "print.newline((1).field);",
    ] {
        let error = parse(&format!("fun main() {{ {body} }}"))
            .and_then(|program| adamantium_semantics::mature::check(&program).map(|_| ()))
            .unwrap_err();
        assert!(error.contains("invalid access"), "{body}: {error}");
    }
    assert!(parse("fun main() { var a = 1; a.clamp(0,10); print.newline(a:i64); }").is_ok());
}

#[test]
fn parses_enum_declarations_and_values() {
    let program = parse(
        "enum MyTable { option, second_option, } fun main() { var a = MyTable.option; a = MyTable.second_option; print.newline(a); }",
    )
    .unwrap();
    assert!(matches!(
        program.functions[0].statements[0],
        Statement::Assign(_, Expr::EnumVariant(Type::Enum(0), 0))
    ));
    assert!(matches!(
        program.functions[0].statements[1],
        Statement::Assign(_, Expr::EnumVariant(Type::Enum(0), 1))
    ));

    for (source, expected) in [
        ("enum Empty {} fun main() {}", "at least one variant"),
        (
            "enum Duplicate { option, option } fun main() {}",
            "already declared",
        ),
        (
            "enum MyTable { option } fun main() { var a = MyTable.missing; }",
            "has no variant 'missing'",
        ),
        (
            "enum MyTable { option } enum MyTable { other } fun main() {}",
            "enum 'MyTable' is already declared",
        ),
        (
            "enum MyTable { option } fun main() { var MyTable = 1; }",
            "conflicts with an enum",
        ),
    ] {
        let error = parse(source).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn type_aliases_resolve_to_the_original_type() {
    let program = parse(
        "define Number = int; define Numbers = List[Number]; fun identity(value:Number) result:Number { result=value; } fun main() { var number=identity(7:Number); var numbers=List[1,2]:Numbers; print.newline(number); print.newline(numbers[0]); }",
    )
    .unwrap();
    assert_eq!(program.functions[0].types[0], Some(Type::I32));
    assert_eq!(program.functions[0].types[1], Some(Type::I32));
    assert_eq!(program.functions[1].types[0], None);

    for source in [
        "define Value=int; define Value=i64; fun main() {}",
        "define Value=Missing; fun main() {}",
        "define Value=int; enum Value { item } fun main() {}",
        "define Value=int; class Value() { fun __new__() {} } fun main() {}",
        "define Value=int; fun Value() result:None {} fun main() {}",
        "define Value=int; fun main() { var Value=1; }",
    ] {
        assert!(parse(source).is_err(), "{source}");
    }
}

#[test]
fn imports_type_aliases_between_modules() {
    let files = vec![
        ("utils".into(), "define Number=int;".into()),
        (
            "".into(),
            "pack utils; use utils:[Number]; fun main() { var value=7:Number; print.newline(value); }".into(),
        ),
    ];
    parse_modules(&files).unwrap();
}

#[test]
fn expands_generic_functions_and_classes() {
    let program = parse(
        "fun identity<T>(value:T) result:T { result=value; } fun first<A,B>(value:A,other:B) result:A { result=value; } fun list<T>(value:T) result:List[T] { result=List[value]; } class Box<T>(pub value:T) { fun __new__() {} } fun main() { var number=identity<int>(7); var text=identity<string>(\"hello\"); var chosen=first<i64,string>(9:i64,\"x\"); var numbers=list<int>(4); var boxed=Box<i64>(value=chosen); print.newline(number); print.newline(text); print.newline(numbers[0]); print.newline(boxed.value); }",
    )
    .unwrap();
    assert!(
        program
            .functions
            .iter()
            .any(|function| function.name == "identity__generic__int")
    );
    assert!(
        program
            .functions
            .iter()
            .any(|function| function.name == "identity__generic__string")
    );
    assert!(
        program
            .classes
            .iter()
            .any(|class| class.name == "Box__generic__i64")
    );
}

#[test]
fn imports_generic_declarations_between_modules() {
    let files = vec![
        ("utils".into(), "pub fun identity<T>(value:T) result:T { result=value; }".into()),
        ("".into(), "pack utils; use utils:[identity]; fun main() { print.newline(identity<int>(7)); print.newline(utils:identity<string>(\"ok\")); }".into()),
    ];
    parse_modules(&files).unwrap();
}

#[test]
fn validates_generic_arguments_and_constraints() {
    for (source, expected) in [
        (
            "fun id<T>(value:T) result:T { result=value; } fun main() { print.newline(id(1)); }",
            "requires explicit type arguments",
        ),
        (
            "fun id<T>(value:T) result:T { result=value; } fun main() { print.newline(id<int,string>(1)); }",
            "expects 1 type arguments",
        ),
        (
            "fun add<T:numeric>(value:T) result:T { result=value+value; } fun main() { print.newline(add<string>(\"x\")); }",
            "does not satisfy generic constraint",
        ),
        (
            "fun id<T:mystery>(value:T) result:T { result=value; } fun main() { print.newline(id<int>(1)); }",
            "unknown generic constraint",
        ),
        (
            "fun id<T,T>(value:T) result:T { result=value; } fun main() {}",
            "declared twice",
        ),
    ] {
        let error = parse(source).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn reports_imports_without_interpreting_comments_or_strings() {
    for directive in [
        "use utils::add;",
        "use utils::[add,subtract];",
        "pack tools.utils;",
        "use;",
        "pack;",
    ] {
        assert!(
            parse(&format!("{directive}\nfun main() {{}}"))
                .unwrap_err()
                .starts_with("1:1: invalid import:")
        );
        assert!(
            parse(&format!("fun main() {{\n{directive}\n}}"))
                .unwrap_err()
                .starts_with("2:1: invalid import:")
        );
    }
    assert!(
        parse("/* pack missing; */ fun main() { // use missing;\nprint.newline(\"use pack\"); }")
            .is_ok()
    );
    assert!(
        parse("fun main() { var use = 1; }")
            .unwrap_err()
            .contains("reserved words")
    );
}

#[test]
fn block_comments_work_between_tokens_and_preserve_operators() {
    let source = "/* header\nignored @ \" // text */fun/**/main() { var a = 12/* note * / */ / 3 * 2; print.newline(a); }/**/";
    let plain = "fun main() { var a = 12 / 3 * 2; print.newline(a); }";
    let tokens = |text| {
        lex(text)
            .unwrap()
            .into_iter()
            .map(|(token, _)| token)
            .collect::<Vec<_>>()
    };
    assert_eq!(tokens(source), tokens(plain));
    assert!(parse(source).is_ok());
    assert!(parse("fun main() { var ab = 1; print.newline(a/**/b); }").is_err());
}

#[test]
fn comment_delimiters_inside_strings_and_line_comments_are_literal() {
    let statements =
        main_statements("// /* not a block comment\nfun main() { print.newline(\"/* text */\"); }");
    let Statement::Print(Expr::String(bytes), true) = &statements[0] else {
        panic!("string expected");
    };
    assert_eq!(bytes, b"/* text */");
    // Block comments end at the first closing delimiter; nesting is not supported.
    assert!(parse("/* outer /* inner */ fun main() {}").is_ok());
}

#[test]
fn block_comment_diagnostics_preserve_source_locations() {
    for text in ["/*", "/* unfinished", "/* ends with *"] {
        assert_eq!(
            lex(text).unwrap_err(),
            "1:1: unterminated block comment; expected '*/'"
        );
    }
    assert_eq!(
        parse("fun main() {\n  /* unfinished\n}").unwrap_err(),
        "2:3: unterminated block comment; expected '*/'"
    );
    assert!(
        parse("/* 界abc\r\ncomment */\r\nfun main() {\r\n @\r\n}")
            .unwrap_err()
            .starts_with("4:2:")
    );
    assert!(lex("/* 界 */@").unwrap_err().starts_with("1:8:"));
}

#[test]
fn static_aliases_reject_every_mutation() {
    for modifier in ["static", "stc"] {
        for mutation in [
            "a = 20;",
            "a =+ 1;",
            "a =- 1;",
            "a =* 2;",
            "a =/ 2;",
            "a.clamp(0,100);",
        ] {
            let source = format!("fun main() {{\nvar {modifier} a = 10;\n{mutation}\n}}");
            let error = parse(&source).unwrap_err();
            assert_eq!(error, "3:1: cannot modify static variable 'a'", "{source}");
        }
        assert!(parse(&format!("fun main() {{ var {modifier} a = add(2,3); print.newline(a); }} fun add(a:int,b:int) r:int {{ r = a+b; }}")).is_ok());
    }
}

#[test]
fn removes_variable_names_and_allows_fresh_redeclarations() {
    assert!(parse("fun main() { var a=10; a.remove; var a=20; print.newline(a); }").is_ok());
    assert!(
        parse("fun main() { var a=10; var b=a.as_variable; a.remove; b=20; print.newline(b); }")
            .is_ok()
    );

    for source in [
        "fun main() { var a=10; var a=20; }",
        "fun main() { var a=10; a.remove; print.newline(a); }",
        "fun main() { var a=10; a.remove; a=20; }",
        "fun main() { var a=10; a.remove; a.remove; }",
        "fun main() { var a=10; a.missing; }",
    ] {
        assert!(parse(source).is_err(), "{source}");
    }
    let error = parse("fun main() { var a=10; a.remove; print.newline(a); }").unwrap_err();
    assert!(error.contains("variable 'a' was removed"), "{error}");
}

#[test]
fn validates_class_lifecycle_hooks() {
    assert!(parse("class C(pub value:int) { fun __new__() {} fun __change__() { print.newline(\"changed\"); } fun __remove__() { print.newline(\"removed\"); } } fun main() { var object=C(value=1); object.value=2; object.remove; }").is_ok());
    for (source, expected) in [
        (
            "class C(pub value:int) { fun __new__() {} pub fun __change__() {} } fun main() {}",
            "cannot be public",
        ),
        (
            "class C(pub value:int) { fun __new__() {} fun __remove__(value:int) {} } fun main() {}",
            "must have no parameters",
        ),
        (
            "class C(pub value:int) { fun __new__() {} fun __change__() { self.value=2; } } fun main() {}",
            "cannot modify self recursively",
        ),
        (
            "class C(pub value:int) { fun __new__() {} fun __remove__() { self.remove; } } fun main() {}",
            "cannot remove an object recursively",
        ),
    ] {
        let error = parse(source).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn changeable_variables_keep_existing_behavior() {
    for modifier in ["", "ch"] {
        let source = format!(
            "fun main() {{ var {modifier} a = 10; a = 20; a =+ 1; a =- 1; a =* 2; a =/ 2; a.clamp(0,100); }}"
        );
        assert!(parse(&source).is_ok(), "{source}");
    }
    for declaration in [
        "var static ch a = 1;",
        "var ch static a = 1;",
        "var stc static a = 1;",
        "var static = 1;",
    ] {
        assert!(parse(&format!("fun main() {{ {declaration} }}")).is_err());
    }
}

fn main_statements(source: &str) -> Vec<Statement> {
    parse(source)
        .unwrap()
        .functions
        .into_iter()
        .find(|f| f.name == "main")
        .unwrap()
        .statements
}

#[test]
fn precedence_and_left_associativity() {
    let statements =
        main_statements("fun main() { var a = 2+3*4; var b = (2+3)*4; var c = 20/2/5; }");
    let Statement::Assign(_, Expr::Binary(Operator::Add, _, right)) = &statements[0] else {
        panic!("addition expected");
    };
    assert!(matches!(**right, Expr::Binary(Operator::Multiply, _, _)));
    let Statement::Assign(_, Expr::Binary(Operator::Multiply, left, _)) = &statements[1] else {
        panic!("multiplication expected");
    };
    assert!(matches!(**left, Expr::Binary(Operator::Add, _, _)));
    let Statement::Assign(_, Expr::Binary(Operator::Divide, left, _)) = &statements[2] else {
        panic!("division expected");
    };
    assert!(matches!(**left, Expr::Binary(Operator::Divide, _, _)));
}

#[test]
fn assignments_and_negative_values_are_distinct() {
    let statements = main_statements(
        "fun main() { var a = 10; a =+ 2; a =- 3; a =* 4; a =/ 2; a = -5; a = (-6); a = a-1; }",
    );
    for (statement, expected) in statements[1..5].iter().zip([
        Operator::Add,
        Operator::Subtract,
        Operator::Multiply,
        Operator::Divide,
    ]) {
        let Statement::Assign(0, Expr::Binary(operator, left, _)) = statement else {
            panic!("compound assignment expected");
        };
        assert_eq!(
            std::mem::discriminant(operator),
            std::mem::discriminant(&expected)
        );
        assert!(matches!(**left, Expr::Variable(0)));
    }
    assert!(matches!(
        statements[5],
        Statement::Assign(0, Expr::Integer(-5))
    ));
    assert!(matches!(
        statements[6],
        Statement::Assign(0, Expr::Integer(-6))
    ));
}

#[test]
fn functions_forward_calls_and_named_results() {
    let program = parse("fun main() { var result = add(2,add(3,4)); print.newline(result); } fun add(a:int,b:int) r:int { r = a+b; return r; }").unwrap();
    assert_eq!(program.functions[1].parameters, 2);
    assert_eq!(program.functions[1].result, Some(2));
    assert_eq!(program.functions[1].types.len(), 3);
    assert!(parse("fun main() {} fun empty() r:int { r = 0; }").is_ok());
    assert!(parse("fun main() { var a = 1; a.clamp(0,100); }").is_ok());
}

#[test]
fn preserves_strings_comments_and_integer_boundaries() {
    let statements = main_statements(
        "// comment\nfun main() { print.sameline(\"界abc // \\\"\\\\\\t\\0\"); print.newline(\"Hi\\n\"); var low = -9223372036854775808; var high = 9223372036854775807; }",
    );
    let Statement::Print(Expr::String(bytes), false) = &statements[0] else {
        panic!("string expected");
    };
    assert_eq!(bytes, "界abc // \"\\\t\0".as_bytes());
    let Statement::Print(Expr::String(bytes), true) = &statements[1] else {
        panic!("string expected");
    };
    assert_eq!(bytes, b"Hi\n");
    assert!(matches!(
        statements[2],
        Statement::Assign(_, Expr::Integer(-9223372036854775808))
    ));
    assert!(matches!(
        statements[3],
        Statement::Assign(_, Expr::Integer(9223372036854775807))
    ));
}

#[test]
fn rejects_invalid_programs_with_diagnostics() {
    for (source, expected) in [
        ("", "main"),
        ("fun main() {} fun main() {}", "already declared"),
        (
            "class C(value:int) { fun __new__() {} } fun main(value:C) {}",
            "cannot be read from the command line",
        ),
        ("fun main() {", "expected a statement"),
        ("fun main() { var a = a; }", "not declared"),
        ("fun main() { var a = 1; var a = 2; }", "already declared"),
        (
            "fun main() { var a = 1; print.newline(A); }",
            "not declared",
        ),
        ("fun main() { var print = 1; }", "reserved words"),
        ("fun main() { var a = 1.5.5; }", "expected a name"),
        ("fun main() { var a = 1 }", "expected Symbol(';')"),
        ("fun main() { var a = ; }", "expected an expression"),
        (
            "fun main() { var a = 999999999999999999999999999999999999999999; }",
            "integer literal is too large",
        ),
        (
            "fun main() { var a = -999999999999999999999999999999999999999999; }",
            "integer literal is too large",
        ),
        ("fun main() { a = 1; }", "not declared"),
        ("fun main() { a.clamp(0,1); }", "not declared"),
        (
            "fun main() { var a = 1; a.clamp(0); }",
            "expected Symbol(',')",
        ),
        (
            "fun main() { var a = missing(1); }",
            "function 'missing' is not declared",
        ),
        (
            "fun main() { var a = add(1); } fun add(a:int,b:int) r:int { r = a+b; }",
            "expects 2 arguments",
        ),
        ("fun main() { var a = main(); }", "main cannot be called"),
        (
            "fun main() {} fun f(a:int,a:int) r:int { r = a; }",
            "already declared",
        ),
        (
            "fun main() {} fun f(a:int) a:int { a = 1; }",
            "already declared",
        ),
        ("fun main() {} fun f() r:int {}", "not initialized"),
        (
            "fun main() {} fun f() r:int { r = r+1; }",
            "not initialized",
        ),
        (
            "fun main() {} fun f() r:int { return r; r = 1; }",
            "not initialized",
        ),
        (
            "fun main() {} fun f() r:int { r = 1; return 2; }",
            "expected Word(\"r\")",
        ),
        (
            "fun main() {} fun f(a:offset) r:int { r = 1; }",
            "unsupported type 'offset'",
        ),
        (
            "fun main() { print.newline(\"\\q\"); }",
            "unsupported string escape",
        ),
        (
            "fun main() { print.newline(\"oops); }",
            "unterminated string",
        ),
    ] {
        let error = parse(source).unwrap_err();
        assert!(error.contains(expected), "{source}: {error}");
    }
    assert!(
        parse("fun main() {\n @\n}")
            .unwrap_err()
            .starts_with("2:2:")
    );
}

#[test]
fn parses_conditions_and_all_loop_forms() {
    let program = parse(
        r#"fun main() {
        var a = 0;
        if a == 0 { a =+ 1; } else { a =- 1; }
        while a < 3 { a =+ 1; }
        until a >= 5 { a =+ 1; }
        for i in 0..3 { print.newline(i); }
        loop { if a != 0 { break; } continue; }
    }"#,
    )
    .unwrap();
    assert!(matches!(
        program.functions[0].statements[1],
        Statement::If(..)
    ));
    assert!(matches!(
        program.functions[0].statements[2],
        Statement::While(..)
    ));
    assert!(matches!(
        program.functions[0].statements[3],
        Statement::Until(..)
    ));
    assert!(matches!(
        program.functions[0].statements[4],
        Statement::For(..)
    ));
    assert!(matches!(
        program.functions[0].statements[5],
        Statement::Loop(..)
    ));
    assert!(
        parse("fun main() { break; }")
            .unwrap_err()
            .contains("inside a loop")
    );
}

#[test]
fn if_does_not_use_then_and_then_is_available_as_a_name() {
    assert!(parse("fun main() { var then=1; if then == 1 { print.newline(then); } }").is_ok());
    assert!(parse("fun main() { if true then {} }").is_err());
}

#[test]
fn parses_iteration_over_list_expressions() {
    let program = parse(
        "fun main() { var values=List[1,2,3]; for value in values { print.newline(value); } }",
    )
    .unwrap();
    assert!(matches!(
        program.functions[0].statements[1],
        Statement::ForEach(_, Expr::Variable(0), _)
    ));
}

#[test]
fn parses_match_branches_and_fallback() {
    let program = parse(
        r#"enum State { ready, done } fun main() {
        var state = State.ready;
        match state {
            State.ready => { print.newline("ready"); },
            State.done => { print.newline("done"); }
            _ => { print.newline("unknown"); }
        }
    }"#,
    )
    .unwrap();
    assert!(
        matches!(program.functions[0].statements[1], Statement::Match(_, ref arms, Some(_)) if arms.len() == 2)
    );
    assert!(
        parse("fun main() { match 1 {} }")
            .unwrap_err()
            .contains("at least one branch")
    );
    assert!(
        parse("fun main() { match 1 { _ => {} 1 => {} } }")
            .unwrap_err()
            .contains("unreachable match branch")
    );
}

#[test]
fn parses_value_and_symbol_aliases() {
    assert!(
        parse(
            r#"
        enum Choice { first, second }
        class Box(pub value:int) { fun __new__() {} }
        fun main() {
            var value=10;
            var alias=value.as_variable;
            alias=20;
            alias.disconect;
            var operation=add().as_variable;
            operation(1,2);
            operation=nothing().as_variable;
            operation();
            var short=nothing();
            short();
            var E=Choice.as_variable;
            var choice=E.first;
            var B=Box.as_variable;
            var boxed=B(value=choice);
        }
        fun add(a:int,b:int) r:int { r=a+b; }
        fun nothing() r:None {}
    "#
        )
        .is_ok()
    );
    assert!(parse("fun main() { var alias=missing().as_variable; }").is_err());
    assert!(parse("fun main() { var alias=missing(); alias(); }").is_err());
}

#[test]
fn parses_alias_queries_synchronization_and_renaming() {
    assert!(
        parse(
            r#"fun main() {
                var root=10;
                var alias=root.as_variable;
                var child=alias.as_variable;
                print.newline(alias.get_parent());
                print.newline(child.get_root());
                print.newline(alias.alias_of());
                print.newline(root.is_alias());
                print.newline(alias.is_synced());
                print.newline(root.alias_count());
                alias.detach();
                alias.change_only(20);
                alias.sync();
                alias.desync();
                alias.reattach(child);
                alias.disconnect();
                alias.changename(renamed);
                print.newline(renamed);
            }"#,
        )
        .is_ok()
    );
    for source in [
        "fun main() { var value=1; value.sync(); }",
        "fun main() { var value=1; value.detach(); }",
        "fun main() { var value=1; print.newline(value.get_parent()); }",
        "fun main() { var value=1; var alias=value.as_variable; alias.changename(value); }",
    ] {
        assert!(
            parse(source).is_err(),
            "accepted invalid alias program: {source}"
        );
    }
}

#[test]
fn removing_aliased_values_finalizes_only_the_last_reference() {
    let statements = main_statements(
        "fun main() { var value=10; var alias=value.as_variable; value.remove; alias.remove; }",
    );
    assert!(matches!(statements[1], Statement::Noop(None)));
    assert!(matches!(statements[2], Statement::Noop(None)));
    assert!(matches!(statements[3], Statement::Remove(0)));
}

#[test]
fn shorthand_function_alias_detection_stays_inside_its_function() {
    let error = parse(
        "fun main() { var value=result(); print.newline(value); } fun other() r:None { value(); } fun result() r:int { r=7; }",
    )
    .unwrap_err();
    assert!(
        error.contains("function 'value' is not declared"),
        "{error}"
    );
}

#[test]
fn combines_namespaced_modules_and_use_imports() {
    let files = vec![
        ("utils".into(), "pub fun value(a:int) r:int { r=a+1; } priv fun other() r:int { r=2; } pub enum State { ready }".into()),
        ("utils/tools".into(), "pack utils; use utils:[value]; pub fun calculate() r:int { r=value(4); }".into()),
        ("".into(), "pack utils; pack utils/tools; use utils:[value]; fun main() { print.newline(utils:value(1)); print.newline(value(2)); print.newline(utils/tools:calculate()); var state=utils:State.ready; }".into()),
    ];
    let program = parse_modules(&files).unwrap();
    assert!(
        program
            .functions
            .iter()
            .any(|function| function.name == "admod__utils__value")
    );
    assert!(
        program
            .functions
            .iter()
            .any(|function| function.name == "admod__utils__tools__calculate")
    );

    let missing = vec![("".into(), "use utils:[missing]; fun main() {}".into())];
    assert!(
        parse_modules(&missing)
            .unwrap_err()
            .contains("does not export")
    );
}

#[test]
fn enforces_function_and_class_visibility_between_modules() {
    for declaration in [
        "fun hidden() result:None {}",
        "priv fun hidden() result:None {}",
        "class Hidden() { fun __new__() {} }",
        "priv class Hidden() { fun __new__() {} }",
    ] {
        let name = if declaration.contains("class") {
            "Hidden"
        } else {
            "hidden"
        };
        let use_source = if declaration.contains("class") {
            format!("pack utils; fun main() {{ var value=utils:{name}(); }}")
        } else {
            format!("pack utils; fun main() {{ utils:{name}(); }}")
        };
        let error = parse_modules(&[
            ("utils".into(), declaration.into()),
            ("".into(), use_source),
        ])
        .unwrap_err();
        assert!(error.contains("is private"), "{error}");
    }

    parse_modules(&[
        (
            "utils".into(),
            "pub fun visible() result:None {} pub class Visible() { fun __new__() {} }".into(),
        ),
        (
            "".into(),
            "pack utils; use utils:[visible,Visible]; fun main() { visible(); var value=Visible(); }"
                .into(),
        ),
    ])
    .unwrap();

    assert!(parse(
        "class C(priv value:int) { fun __new__() {} priv fun hidden() result:None {} } fun main() { var value=C(value=1); }"
    )
    .is_ok());
}

#[test]
fn enforces_enum_visibility_between_modules() {
    let public_files = vec![
        ("types".into(), "pub enum State { ready }".into()),
        ("".into(), "pack types; use types:[State]; fun main() { var state=State.ready; match state { State.ready => {} } }".into()),
    ];
    parse_modules(&public_files).unwrap();

    for main in [
        "pack types; use types:[State]; fun main() {}",
        "pack types; fun main() { var state=types:State.ready; }",
    ] {
        let files = vec![
            ("types".into(), "enum State { ready }".into()),
            ("".into(), main.into()),
        ];
        let error = parse_modules(&files).unwrap_err();
        assert!(error.contains("enum 'State' is private"), "{error}");
    }
}

#[test]
fn use_imports_accept_only_public_functions_classes_and_enums() {
    for (declaration, name, kind) in [
        ("fun hidden() result:None {}", "hidden", "function"),
        ("class Hidden() { fun __new__() {} }", "Hidden", "class"),
        ("enum Hidden { value }", "Hidden", "enum"),
    ] {
        for declaration in [declaration.to_owned(), format!("priv {declaration}")] {
            let error = parse_modules(&[
                ("library".into(), declaration),
                (
                    "".into(),
                    format!("pack library; use library:[{name}]; fun main() {{}}"),
                ),
            ])
            .unwrap_err();
            assert!(
                error.contains(&format!("{kind} '{name}' is private in module 'library'")),
                "{error}"
            );
        }
    }

    parse_modules(&[
        (
            "library".into(),
            "pub fun visible() result:None {} pub class Visible() { fun __new__() {} } pub enum State { ready }".into(),
        ),
        (
            "".into(),
            "pack library; use library:[visible,Visible,State]; fun main() { visible(); var object=Visible(); var state=State.ready; }".into(),
        ),
    ])
    .unwrap();
}

#[test]
fn validates_traits_implementations_and_generic_constraints() {
    let source = r#"
        trait Printable { fun render(prefix:string) result:string; }
        class Document(pub text:string) implements Printable {
            fun __new__() {}
            pub fun render(prefix:string) result:string { result=self.text; }
        }
        fun render_value<T:Printable>(value:T,prefix:string) result:string { result=value.render(prefix); }
        fun main() {
            var document=Document(text="hello");
            print.newline(render_value<Document>(document,"prefix"));
        }
    "#;
    assert!(parse(source).is_ok());

    for (source, expected) in [
        (
            "trait T { fun work() result:None; } class C() implements T { fun __new__() {} } fun main() {}",
            "missing method 'work'",
        ),
        (
            "trait T { fun work() result:None; } class C() implements T { fun __new__() {} fun work() result:None {} } fun main() {}",
            "must be public",
        ),
        (
            "trait T { fun work(value:int) result:None; } class C() implements T { fun __new__() {} pub fun work(value:string) result:None {} } fun main() {}",
            "does not match the required signature",
        ),
        (
            "trait T { fun work() result:None; } class C() implements Missing { fun __new__() {} } fun main() {}",
            "trait 'Missing' is not declared",
        ),
        (
            "trait T { fun work() result:None; } class C() { fun __new__() {} pub fun work() result:None {} } fun keep<X:T>(value:X) result:X { result=value; } fun main() { var c=C(); var kept=keep<C>(c); }",
            "does not satisfy generic constraint 'T'",
        ),
    ] {
        let error = parse(source).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn parses_list_literals_indexing_and_assignment() {
    let statements = main_statements(
        "fun main() { var values = List[1, 2, 3]; values[1] = 9; print.newline(values[1]); }",
    );
    assert!(matches!(statements[0], Statement::Assign(_, Expr::List(_))));
    assert!(matches!(statements[1], Statement::SetIndex(_, _, _, _)));
    assert!(matches!(
        statements[2],
        Statement::Print(Expr::Index(_, _, _), true)
    ));
}

#[test]
fn parses_nested_list_element_assignment() {
    let statements = main_statements("fun main() { var values=List[List[1,2]]; values[0][1]=9; }");
    let Statement::SetIndex(Expr::Index(_, _, _), _, _, _) = &statements[1] else {
        panic!("nested List assignment expected");
    };
}

#[test]
fn parses_try_blocks_as_expressions() {
    let program = parse("fun main() { var error = try { print.newline(1); }; }").unwrap();
    let Statement::Assign(_, Expr::Try(body)) = &program.functions[0].statements[0] else {
        panic!("try expression expected");
    };
    assert!(matches!(body.as_slice(), [Statement::Print(_, true)]));
}

#[test]
fn parses_assertions_with_optional_messages() {
    assert!(parse("fun main() { assert(true); assert(1==1, \"numbers must match\"); }").is_ok());
    assert!(parse("fun main() { assert(); }").is_err());
    assert!(parse("fun main() { assert(true, \"message\", \"extra\"); }").is_err());
}

#[test]
fn try_blocks_reject_control_flow_that_would_skip_cleanup() {
    for source in [
        "fun value() result:int { result=1; var error=try { return result; }; } fun main() {}",
        "fun main() { loop { var error=try { break; }; } }",
        "fun main() { loop { var error=try { continue; }; } }",
    ] {
        let error = parse(source).unwrap_err();
        assert!(error.contains("cannot leave a try block"), "{error}");
    }
}

#[test]
fn parses_offset_creation_and_reads() {
    let statements = main_statements(
        "fun main() { var source=10; var first=source.offset; var value=first.by_offset; var second=source.get_offset(); var other=second.value_by_offset; }",
    );
    assert!(matches!(
        statements[1],
        Statement::Assign(_, Expr::Offset(0))
    ));
    assert!(matches!(
        statements[2],
        Statement::Assign(_, Expr::Dereference(_, _))
    ));
    assert!(matches!(
        statements[3],
        Statement::Assign(_, Expr::Offset(0))
    ));
    assert!(matches!(
        statements[4],
        Statement::Assign(_, Expr::Dereference(_, _))
    ));
}

#[test]
fn nested_blocks_shadow_variables_and_restore_parent_bindings() {
    let program = parse(
        "fun main() { var value=1; if true { var value=2; print.newline(value); } print.newline(value); }",
    )
    .unwrap();
    let statements = &program.functions[0].statements;
    let Statement::If(_, yes, _) = &statements[1] else {
        panic!("if statement expected");
    };
    assert!(matches!(yes[0], Statement::Assign(1, _)));
    assert!(matches!(yes[1], Statement::Print(Expr::Variable(1), true)));
    assert!(matches!(
        statements[2],
        Statement::Print(Expr::Variable(0), true)
    ));

    assert!(
        parse("fun main() { var parent=1; if true { parent=2; print.newline(parent); } }").is_ok()
    );
    assert!(
        parse("fun main() { var value=1; var value=2; }")
            .unwrap_err()
            .contains("already declared in this scope")
    );
}

#[test]
fn block_variables_and_iterators_expire_at_the_closing_brace() {
    for source in [
        "fun main() { if true { var local=1; } print.newline(local); }",
        "fun main() { while false { var local=1; } print.newline(local); }",
        "fun main() { until true { var local=1; } print.newline(local); }",
        "fun main() { loop { var local=1; break; } print.newline(local); }",
        "fun main() { match 1 { 1 => { var local=1; } } print.newline(local); }",
        "fun main() { var error=try { var local=1; }; print.newline(local); }",
        "fun main() { if true { var local=1; local.remove; } print.newline(local); }",
        "fun main() { for item in 0..1 { print.newline(item); } print.newline(item); }",
        "fun main() { var values=List[1]; for item in values { print.newline(item); } print.newline(item); }",
    ] {
        let error = parse(source).unwrap_err();
        assert!(error.contains("is out of scope"), "{error}");
    }
}

#[test]
fn loop_iterators_may_shadow_parent_variables() {
    let program = parse(
        "fun main() { var item=9; for item in 0..1 { print.newline(item); } print.newline(item); }",
    )
    .unwrap();
    let statements = &program.functions[0].statements;
    let Statement::For(slot, _, _, body, _) = &statements[1] else {
        panic!("for statement expected");
    };
    assert_eq!(*slot, 1);
    assert!(matches!(body[0], Statement::Print(Expr::Variable(1), true)));
    assert!(matches!(
        statements[2],
        Statement::Print(Expr::Variable(0), true)
    ));
}

#[test]
fn lexical_shadowing_respects_other_symbol_namespaces() {
    for source in [
        "enum State { ready } fun main() { if true { var State=1; } }",
        "class Item() { fun __new__() {} } fun main() { if true { var Item=1; } }",
        "define Count=int; fun main() { if true { var Count=1; } }",
        "trait Named { fun name() result:string; } fun main() { if true { var Named=1; } }",
    ] {
        assert!(parse(source).is_err(), "{source}");
    }

    let imported = parse_modules(&[
        ("tools".into(), "pub fun work() result:None {}".into()),
        (
            "".into(),
            "pack tools; use tools:work; fun main() { if true { var work=1; work(); } }".into(),
        ),
    ])
    .unwrap_err();
    assert!(
        imported.contains("conflicts with an imported symbol"),
        "{imported}"
    );

    let function_shadow =
        parse("fun work() result:None {} fun main() { var work=1; work(); }").unwrap_err();
    assert!(function_shadow.contains("variable 'work' is not callable"));
}

#[test]
fn decorators_execute_in_order_and_apply_to_class_methods() {
    let program = parse(
        r#"
        fun log() result:None {}
        fun value() result:int { result=7; }
        fun capture(value:int) result:None {}
        #[log]
        #[capture(value)]
        fun decorated() result:None {}
        #[log]
        class Worker() {
            fun __new__() {}
            pub fun work() result:None {}
            #[!log]
            pub fun quiet() result:None {}
        }
        fun main() {}
        "#,
    )
    .unwrap();

    let decorated = program
        .functions
        .iter()
        .find(|function| function.name == "decorated")
        .unwrap();
    assert!(matches!(
        &decorated.statements[0],
        Statement::Call(Call { name, arguments, .. }) if name == "log" && arguments.is_empty()
    ));
    assert!(matches!(
        &decorated.statements[1],
        Statement::Call(Call { name, arguments, .. })
            if name == "capture"
                && matches!(&arguments[..], [Expr::Call(Call { name, arguments, .. })] if name == "value" && arguments.is_empty())
    ));

    let constructor = program
        .functions
        .iter()
        .find(|function| function.name == "Worker____new__")
        .unwrap();
    assert!(matches!(
        &constructor.statements[0],
        Statement::Call(Call { name, .. }) if name == "log"
    ));
    let quiet = program
        .functions
        .iter()
        .find(|function| function.name == "Worker__quiet")
        .unwrap();
    assert!(
        !quiet.statements.iter().any(
            |statement| matches!(statement, Statement::Call(Call { name, .. }) if name == "log")
        )
    );
}

#[test]
fn decorators_report_invalid_targets_exclusions_and_signatures() {
    for source in [
        "#[missing] fun main() {}",
        "#[!log] fun main() {} fun log() result:None {}",
        "#[log] enum State { ready } fun log() result:None {} fun main() {}",
        "fun log(value:int) result:None {} #[log] fun main() {}",
        "fun log() result:None {} #[log] #[log] fun main() {}",
        "fun log() result:None {} #[log] class Item() { #[log] fun __new__() {} } fun main() {}",
    ] {
        assert!(
            parse(source).is_err(),
            "accepted invalid decorators: {source}"
        );
    }
}

#[test]
fn generic_class_enum_arguments_preserve_enum_declarations_and_reject_decorators() {
    parse(
        r#"
        class Box<T>(pub value:T) { fun __new__() {} }
        enum Color { red, green }
        fun main() { var b=Box<Color>(value=Color.red); print.newline(b.value); }
    "#,
    )
    .unwrap();
    let error = parse(
        r#"
        class Box<T>(pub value:T) { fun __new__() {} }
        fun decorate() result:None {}
        #[decorate]
        enum Color { red, green }
        fun main() { var b=Box<Color>(value=Color.red); }
    "#,
    )
    .unwrap_err();
    assert!(error.contains("enums cannot be decorated"), "{error}");
}

// Existing grammar tests compare expression shape. Location metadata is tested
// independently; remove only that metadata before these shape assertions.
fn parse(source: &str) -> Result<Program, String> {
    super::parse(source).map(without_expression_locations)
}

fn parse_modules(files: &[(String, String)]) -> Result<Program, String> {
    super::parse_modules(files).map(without_expression_locations)
}

fn parse_modules_with_mode(
    files: &[(String, String)],
    professional: bool,
) -> Result<Program, String> {
    super::parse_modules_with_mode(files, professional).map(without_expression_locations)
}

fn without_expression_locations(mut program: Program) -> Program {
    fn expression(value: &mut Expr) {
        if matches!(value, Expr::Spanned(_, _)) {
            *value = std::mem::replace(value, Expr::None).into_unspanned();
        }
        match value {
            Expr::Spanned(_, _) => unreachable!(),
            Expr::Binary(_, a, b)
            | Expr::Logical(_, a, b)
            | Expr::Compare(_, a, b)
            | Expr::Index(a, b, _) => {
                expression(a);
                expression(b);
            }
            Expr::Negate(value)
            | Expr::Positive(value)
            | Expr::Not(value)
            | Expr::Present(value)
            | Expr::Annotated(value, _)
            | Expr::Cast(value, _, _)
            | Expr::Field(value, _, _)
            | Expr::Dereference(value, _) => expression(value),
            Expr::Call(call) => {
                for argument in &mut call.arguments {
                    expression(argument);
                }
            }
            Expr::Construct(_, fields) | Expr::EnumPayload(_, _, fields) => {
                for (_, value) in fields {
                    expression(value);
                }
            }
            Expr::List(values) => {
                for value in values {
                    expression(value);
                }
            }
            Expr::MethodCall(value, _, arguments, _) => {
                expression(value);
                for argument in arguments {
                    expression(argument);
                }
            }
            Expr::Try(body) => statements(body),
            _ => {}
        }
    }
    fn statements(body: &mut [Statement]) {
        for statement in body {
            match statement {
                Statement::Assign(_, value)
                | Statement::Print(value, _)
                | Statement::MethodCall(value)
                | Statement::Message(value, _, _) => expression(value),
                Statement::Assert(value, message, _) => {
                    expression(value);
                    if let Some(message) = message {
                        expression(message);
                    }
                }
                Statement::Call(call) => {
                    for argument in &mut call.arguments {
                        expression(argument);
                    }
                }
                Statement::Clamp(_, a, b) | Statement::SetField(a, _, b) => {
                    expression(a);
                    expression(b);
                }
                Statement::SetIndex(a, b, c, _) => {
                    expression(a);
                    expression(b);
                    expression(c);
                }
                Statement::If(condition, yes, no) => {
                    expression(condition);
                    statements(yes);
                    statements(no);
                }
                Statement::While(condition, body)
                | Statement::Until(condition, body)
                | Statement::ForEach(_, condition, body) => {
                    expression(condition);
                    statements(body);
                }
                Statement::Loop(body) => statements(body),
                Statement::For(_, a, b, body, _) => {
                    expression(a);
                    expression(b);
                    statements(body);
                }
                Statement::Match(value, arms, fallback) => {
                    expression(value);
                    for (value, body) in arms {
                        expression(&mut value.value);
                        for (_, nested) in &mut value.nested_patterns {
                            expression(nested);
                        }
                        for (_, test) in &mut value.payload_tests {
                            expression(test);
                        }
                        if let Some(guard) = &mut value.guard {
                            expression(guard);
                        }
                        statements(body);
                    }
                    if let Some(body) = fallback {
                        statements(body);
                    }
                }
                Statement::Exit(Some(value)) => expression(value),
                _ => {}
            }
        }
    }
    for function in &mut program.functions {
        statements(&mut function.statements);
    }
    program
}

#[test]
fn class_lifecycle_constructor_is_optional() {
    for source in [
        "class Player(pub hp:i32) {} fun main() { var player=Player(hp=100); print.newline(player.hp); }",
        "class C() { fun __change__() {} fun __remove__() {} } fun main() { var c=C(); c.remove; }",
        "trait T { fun value() r:int; } class C(pub n:int) implements T { pub fun value() r:int { r=self.n; } } fun main() { var c=C(n=7); print.newline(c.value()); }",
        "fun log() result:None { print.newline(1); } #[log] class C() { pub fun run() result:None {} } fun main() { var c=C(); c.run(); }",
        "class Box<T>(pub value:T) {} fun main() { var b=Box<int>(value=7); }",
    ] {
        assert!(parse(source).is_ok(), "{source}");
    }
}

#[test]
fn match_guards_have_distinct_pattern_and_condition_nodes() {
    let program = parse("fun main() { match 1 { 1 if true => {} _ => {} } }").unwrap();
    let Statement::Match(_, arms, _) = &program.functions[0].statements[0] else {
        panic!("expected match");
    };
    assert!(arms[0].0.guard.is_some());
}

#[test]
fn trait_defaults_specialize_for_receiver_and_require_conflicts_to_be_resolved() {
    let traits = "trait A { fun value() r:int { r=1; } } trait B { fun value() r:int { r=2; } }";
    let inherited = parse(&format!(
        "{traits} class C() implements A {{}} fun main() {{}}"
    ))
    .unwrap();
    assert!(inherited.functions.iter().any(|f| f.name == "C__value"));
    let conflict = parse(&format!(
        "{traits} class C() implements A,B {{}} fun main() {{}}"
    ))
    .unwrap_err();
    assert!(conflict.contains("ambiguous default"), "{conflict}");
    parse(&format!(
        "{traits} class C() implements A,B {{ pub fun value() r:int {{ r=3; }} }} fun main() {{}}"
    ))
    .unwrap();
}

#[test]
fn parses_record_fields_and_rejects_invalid_destructuring() {
    parse("record Point(x:int,y:int) {} fun main() { let Point(x=left,y=right)=Point(x=1,y=2); print.newline(left+right); }").unwrap();
    for (source, expected) in [
        (
            "record Point(x:int) {} fun main() { let Point(z=value)=Point(x=1); }",
            "has no field",
        ),
        (
            "record Point(x:int) {} fun main() { let Point(x=a,x=b)=Point(x=1); }",
            "bound twice",
        ),
        ("record Point(x:int) {} fun main() { let p=Point(); }", ""),
    ] {
        if !expected.is_empty() {
            assert!(parse(source).unwrap_err().contains(expected));
        }
    }
}
