use crate::{
    syntax,
    typed::*,
    types::{self, Type, Value},
};

#[test]
fn lists_are_homogeneous_and_indexed_by_integers() {
    assert!(
        checked("fun main() { var values=List[1,2,3]; values[1]=9; print.newline(values[1]); }")
            .is_ok()
    );
    assert!(checked("fun main() { var values=List[]:List[int]; }").is_ok());
    let program =
        checked("fun main() { var values=List[1,2.5]; print.newline(values[0]); }").unwrap();
    assert_eq!(program.functions[0].types[0], Type::List(Type::F64.id()));
    let incompatible = match checked("fun main() { var values=List[1,\"wrong\"]; }") {
        Err(error) => error,
        Ok(_) => panic!("incompatible List element types must be rejected"),
    };
    assert!(incompatible.contains("ambiguous List type"));
    let empty = match checked("fun main() { var values=List[]; }") {
        Err(error) => error,
        Ok(_) => panic!("an empty List without a type must be rejected"),
    };
    assert!(empty.contains("ambiguous List type"));
    assert!(
        checked("fun main() { var nested=List[List[1]]; print.newline(nested[0][0]); }").is_ok()
    );
    assert!(checked("fun consume($values:List[List[int]]) r:None {} fun main() { consume(); consume(List[List[1]]); }").is_ok());
    assert!(
        checked("class C(&values:List[int]) { fun __new__() {} } fun main() { var value=C(); }")
            .is_ok()
    );
}

#[test]
fn strings_support_length_comparison_concatenation_and_indexing() {
    let program = checked(
        r#"fun main() {
            var text="界abc";
            var joined=text+"!";
            var length=joined.length;
            var same_length=joined.length();
            var character=joined[1];
            var ordered="abc"<"bcd";
            var equal=joined=="界abc!";
        }"#,
    )
    .unwrap();
    assert_eq!(program.functions[0].types[1], Type::List(Type::CHAR_ID));
    assert_eq!(program.functions[0].types[2], Type::U64);
    assert_eq!(program.functions[0].types[3], Type::U64);
    assert_eq!(program.functions[0].types[4], Type::Char);
    assert_eq!(program.functions[0].types[5], Type::Bool);
    assert_eq!(program.functions[0].types[6], Type::Bool);

    assert!(checked(r#"fun main() { var text="a"-"b"; }"#).is_err());
    assert!(checked(r#"fun main() { "a"[0]="b"; }"#).is_err());
}

#[test]
fn string_operations_generate_runtime_evaluation_calls() {
    let program = checked(
        r#"fun main() { var value="a"+"b"; print.newline(value.length); print.newline(value[1]); print.newline(value=="ab"); }"#,
    )
    .unwrap();
    let assembly = crate::codegen::assembly_entry(&program, "main", false);
    for operation in [0, 7, 14, 15] {
        assert!(
            assembly.contains(&format!("mov dword [rbp - 8], {operation}"))
                || assembly.contains(&format!(", {operation}\n")),
            "missing string operation {operation}: {assembly}"
        );
    }
    let evaluate_call = if cfg!(any(target_os = "linux", target_os = "macos")) {
        "call ad_linux_evaluate"
    } else {
        "call ad_evaluate"
    };
    assert!(assembly.contains(evaluate_call), "{assembly}");
}

#[test]
fn list_iteration_infers_the_element_type() {
    let program = checked(
        "fun main() { var values=List[1:i16,2:i16]; for value in values { print.newline(value); } }",
    )
    .unwrap();
    assert_eq!(program.functions[0].types[1], Type::I16);

    let error = match checked("fun main() { for value in 10 { print.newline(value); } }") {
        Ok(_) => panic!("iteration over a scalar must fail"),
        Err(error) => error,
    };
    assert!(error.contains("requires a List"), "{error}");
}

#[test]
fn explicit_as_conversions_are_checked() {
    let program = checked(
        "fun main() { var source=300:i32; var narrow=source.as(i16); var decimal=narrow.as(f64); print.newline(decimal); }",
    )
    .unwrap();
    assert_eq!(program.functions[0].types[1], Type::I16);
    assert_eq!(program.functions[0].types[2], Type::F64);
    assert!(checked("fun main() { var value=\"10\".as(i32); }").is_err());
    assert!(checked("fun main() { var value=1.5.as(i32); }").is_err());
}

#[test]
fn validates_class_operator_overloads() {
    let methods = r#"
        pub fun __add__(other:Number) r:int { r=self.value+other.value; }
        pub fun __sub__(other:Number) r:int { r=self.value-other.value; }
        pub fun __mul__(other:Number) r:int { r=self.value*other.value; }
        pub fun __div__(other:Number) r:int { r=self.value/other.value; }
        pub fun __eq__(other:Number) r:bool { r=self.value==other.value; }
        pub fun __ne__(other:Number) r:bool { r=self.value!=other.value; }
        pub fun __lt__(other:Number) r:bool { r=self.value<other.value; }
        pub fun __le__(other:Number) r:bool { r=self.value<=other.value; }
        pub fun __gt__(other:Number) r:bool { r=self.value>other.value; }
        pub fun __ge__(other:Number) r:bool { r=self.value>=other.value; }
    "#;
    let source = format!(
        "class Number(pub value:int){{fun __new__(){{}} {methods}}} fun main(){{var a=Number(value=8);var b=Number(value=2);print.newline(a+b);print.newline(a-b);print.newline(a*b);print.newline(a/b);print.newline(a==b);print.newline(a!=b);print.newline(a<b);print.newline(a<=b);print.newline(a>b);print.newline(a>=b);}}"
    );
    let result = checked(&source);
    assert!(result.is_ok(), "{:?}", result.err());
    for invalid in [
        "fun __add__(other:Number) r:int { r=1; }",
        "pub fun __add__() r:int { r=1; }",
        "pub fun __add__($other:Number) r:int { r=1; }",
        "pub fun __eq__(other:Number) r:int { r=1; }",
    ] {
        let source =
            format!("class Number(pub value:int){{fun __new__(){{}} {invalid}}} fun main(){{}}");
        assert!(checked(&source).is_err(), "accepted {invalid}");
    }
}

fn checked(source: &str) -> Result<Program, String> {
    check(&syntax::parse(source)?)
}

#[test]
fn exposes_every_type_error_through_the_common_diagnostic_model() {
    let source = "fun main() { var value = 1; value = \"text\"; }";
    let program = syntax::parse(source).unwrap();
    let diagnostic = match crate::typed::check_diagnostic(&program, source) {
        Ok(_) => panic!("invalid assignment passed type checking"),
        Err(diagnostic) => diagnostic,
    };

    assert_eq!(
        diagnostic.stage,
        adamantium_diagnostics::Stage::TypeChecking
    );
    assert_eq!(diagnostic.severity, adamantium_diagnostics::Severity::Error);
    assert_eq!(diagnostic.code, "E300");
    assert!(diagnostic.message.contains("cannot assign or convert"));
    assert!(diagnostic.help.is_some());
}

#[test]
fn complete_example_project_stays_valid() {
    let syntax = syntax::parse_modules(&[
        (
            "utils".into(),
            include_str!("../../../example-project/code/utils.ad").into(),
        ),
        (
            "utils/tools".into(),
            include_str!("../../../example-project/code/utils/tools.ad").into(),
        ),
        (
            "".into(),
            include_str!("../../../example-project/code/main.ad").into(),
        ),
    ])
    .unwrap();
    check(&syntax).unwrap();
}

#[test]
fn class_members_enforce_visibility_across_modules() {
    fn checked_modules(main: &str) -> Result<Program, String> {
        let syntax = syntax::parse_modules(&[
            (
                "library".into(),
                r#"
                    pub class Vault(secret:int,pub visible:int) {
                        fun __new__() {}
                        fun hidden() result:int { result=self.secret; }
                        pub fun expose() result:int { result=self.hidden(); }
                    }
                "#
                .into(),
            ),
            ("".into(), format!("pack library; {main}")),
        ])?;
        check(&syntax)
    }

    checked_modules(
        "fun main() { var vault=library:Vault(secret=1,visible=2); print.newline(vault.visible); print.newline(vault.expose()); }",
    )
    .unwrap();

    for (main, expected) in [
        (
            "fun main() { var vault=library:Vault(secret=1,visible=2); print.newline(vault.secret); }",
            "field 'secret' is private",
        ),
        (
            "fun main() { var vault=library:Vault(secret=1,visible=2); vault.hidden(); }",
            "method 'hidden' is private",
        ),
        (
            "fun main() { var vault=library:Vault(secret=1,visible=2); vault.secret=3; }",
            "field 'secret' is private",
        ),
    ] {
        let error = match checked_modules(main) {
            Ok(_) => panic!("accepted private class member access: {main}"),
            Err(error) => error,
        };
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn infers_default_types_and_accepts_aliases() {
    let program = checked(
        r#"fun main() {
        variable a = 10;
        variable changeable b = 1.5;
        var changeable c = "hello";
        variable static d = true;
        variable stc e = None;
        var f = 10:int;
        var g = 10:float;
        var h = 10:u;
    }"#,
    )
    .unwrap();
    assert_eq!(
        program.functions[0].types,
        [
            Type::I32,
            Type::F64,
            Type::List(Type::CHAR_ID),
            Type::Bool,
            Type::None,
            Type::I32,
            Type::F64,
            Type::U32
        ]
    );
}

#[test]
fn integer_ranges_are_checked_for_every_width() {
    for ty in [
        Type::I8,
        Type::I16,
        Type::I32,
        Type::I64,
        Type::U8,
        Type::U16,
        Type::U32,
        Type::U64,
    ] {
        let (low, high) = ty.bounds();
        let valid = format!("fun main() {{ var a = {low}:{ty}; var b = {high}:{ty}; }}");
        assert!(checked(&valid).is_ok(), "{valid}");
        for value in [low - 1, high + 1] {
            assert!(
                checked(&format!("fun main() {{ var a = {value}:{ty}; }}")).is_err(),
                "{ty}: {value}"
            );
        }
    }
    assert!(checked("fun main() { var a = 2147483648; }").is_err());
    assert!(checked("fun main() { var a = 2147483648:i64; }").is_ok());
}

#[test]
fn rejects_incompatible_types_and_reserved_future_types() {
    for body in [
        "var a = +true;",
        "var a = +None;",
        "var a = 1; a = true;",
        "var a = true:i32;",
        "var a = 1:bool;",
        "var a = \"hello\":i32;",
        "var a = 1.5:int;",
        "var a = true; a.clamp(0,1);",
        "var a = \"a\"-\"b\";",
        "var a = None; a = 1;",
        "var a = 1:u64; print.newline(-a);",
        "var a = 1e100:f32;",
        "var a = 1e400:f64;",
        "var a = 1e5000:f128;",
        "var a = 1:wat;",
    ] {
        assert!(
            checked(&format!("fun main() {{ {body} }}")).is_err(),
            "accepted {body}"
        );
    }
    for ty in ["offset", "oofset", "List", "enum", "class", "fun"] {
        assert!(checked(&format!("fun main() {{ var a = 1:{ty}; }}")).is_err());
    }
}

#[test]
fn typed_functions_preserve_results_and_validate_arguments() {
    let program = checked(
        r#"fun main() {
        var a = greet("hello");
        var b = fraction(1.5);
        var c = flag(true);
        var d = nothing();
    }
    fun greet(a:string) r:string { r = a; }
    fun fraction(a:f32) r:f32 { r = a/2; }
    fun flag(a:bool) r:bool { r = a; return r; }
    fun nothing() r:None {}"#,
    )
    .unwrap();
    assert_eq!(
        program.functions[0].types,
        [Type::List(Type::CHAR_ID), Type::F32, Type::Bool, Type::None]
    );
    assert!(checked("fun main() { var a = f(true); } fun f(a:int) r:int { r = a; }").is_err());
    assert!(checked("fun main() {} fun f() r:bool { r = 10; }").is_err());
}

#[test]
fn enum_types_are_preserved_and_cannot_be_mixed() {
    let program = checked(
        "enum Color { red, green } enum Direction { left, right } fun main() { var color = Color.red; color = choose(Color.green); print.newline(color); } fun choose(value:Color) result:Color { result = value; }",
    )
    .unwrap();
    assert_eq!(program.functions[0].types, [Type::Enum(0)]);
    assert_eq!(program.functions[1].types, [Type::Enum(0), Type::Enum(0)]);

    for source in [
        "enum A { value } enum B { value } fun main() { var a = A.value; a = B.value; }",
        "enum A { value } fun main() { var a = A.value; a = 1; }",
        "enum A { value } fun main() { var a = A.value + A.value; }",
        "enum A { value } fun main() { var a = A.value; a.clamp(A.value,A.value); }",
    ] {
        assert!(checked(source).is_err(), "accepted {source}");
    }
}

#[test]
fn classes_have_typed_fields_constructors_and_methods() {
    let source = r#"
        class MyClass(
            pub value:int,
            pub other:int
        ) {
            fun __new__() { print.newline("new"); }
            pub fun set_value(new_value:int) result:int {
                self.value = new_value;
                result = self.value;
            }
        }
        fun main() {
            var object = MyClass(value=1,other=2);
            object.set_value(10);
            print.newline(object.value);
            var copy = object;
            copy.value = 20;
            print.newline(object.value);
            print.newline(copy.value);
        }
    "#;
    let program = checked(source).unwrap();
    assert_eq!(program.class_sizes, [2]);
    assert_eq!(program.functions.last().unwrap().types[0], Type::Class(0));

    for source in [
        "class C(pub value:int) { fun __new__() {} } fun main() { var c = C(value=1,extra=2); }",
        "class C(pub value:int) { fun __new__() {} } fun main() { var c = C(); }",
        "class C(value:int) { fun __new__() {} } fun main() { var c = C(value=1); print.newline(c.value); }",
        "class C(pub value:int) { fun __new__() {} fun hidden() r:int { r=self.value; } } fun main() { var c=C(value=1); c.hidden(); }",
    ] {
        assert!(checked(source).is_err(), "accepted {source}");
    }
}

#[test]
fn floating_formats_round_and_preserve_quad_precision() {
    let single = types::literal("16777217", Type::F32).unwrap();
    assert_eq!(types::display(single, Type::F32).unwrap(), "16777216");
    let a = types::literal("1267650600228229401496703205377", Type::F128).unwrap();
    let b = types::literal("1267650600228229401496703205376", Type::F128).unwrap();
    assert_eq!(
        types::operation(1, Type::F128, a, b, Value::default()).unwrap(),
        types::literal("1", Type::F128).unwrap()
    );
    let large = types::literal("1e4000", Type::F128).unwrap();
    assert_eq!(
        types::operation(3, Type::F128, large, large, Value::default()).unwrap(),
        types::literal("1", Type::F128).unwrap()
    );
    let single = types::literal("0.1", Type::F32).unwrap();
    let double = types::convert(single, Type::F32, Type::F64).unwrap();
    assert_eq!(double.lo, (0.1_f32 as f64).to_bits());
}

#[test]
fn checks_comparisons_conditions_and_integer_ranges() {
    let program = checked(
        r#"fun main() {
        var a = 0;
        if a < 2 { a =+ 1; } else { a =- 1; }
        while a != 3 { a =+ 1; }
        until a >= 4 { a =+ 1; }
        for i in 0:u8..3:u8 { print.newline(i); }
        loop { break; }
    }"#,
    )
    .unwrap();
    assert_eq!(program.functions[0].types.last(), Some(&Type::U8));
    for source in [
        "fun main() { assert(1); }",
        "fun main() { for i in 0.0..2.0 {} }",
        "fun main() { var a = true < false; }",
    ] {
        assert!(checked(source).is_err(), "accepted {source}");
    }
}

#[test]
fn assertions_require_boolean_values_and_string_messages() {
    assert!(checked("fun main() { assert(true); assert(1==1, \"ok\"); }").is_ok());
    let value = match checked("fun main() { assert(1); }") {
        Err(error) => error,
        Ok(_) => panic!("non-boolean assertion must be rejected"),
    };
    assert!(value.contains("i32 to bool"), "{value}");
    let message = match checked("fun main() { assert(true, 1); }") {
        Err(error) => error,
        Ok(_) => panic!("non-string assertion message must be rejected"),
    };
    assert!(message.contains("i32 to List[char]"), "{message}");
}

#[test]
fn exit_codes_are_typed_and_range_checked() {
    for source in [
        "fun main() { exit(); }",
        "fun main() { exit(code=0); }",
        "fun main() { exit(code=255); }",
        "fun main() { var code=12:u8; exit(code=code); }",
    ] {
        assert!(checked(source).is_ok(), "rejected {source}");
    }

    for source in [
        "fun main() { exit(code=-1); }",
        "fun main() { exit(code=256); }",
        "fun main() { exit(code=true); }",
        "fun main() { exit(code=1.5); }",
        "fun main() { exit(code=\"1\"); }",
        "fun main() { var code=12; exit(code=code); }",
    ] {
        assert!(checked(source).is_err(), "accepted {source}");
    }
}

#[test]
fn explicit_exit_code_is_emitted_for_the_platform_runtime() {
    let program = checked("fun main() { exit(code=23); }").unwrap();
    let assembly = crate::codegen::assembly_entry(&program, "main", false);
    assert!(assembly.contains("mov rax, 23"), "{assembly}");
    let exit_call = if cfg!(any(target_os = "linux", target_os = "macos")) {
        "call ad_linux_exit"
    } else {
        "call ad_exit"
    };
    assert!(
        assembly.contains(&format!("mov ecx, eax\n    {exit_call}")),
        "{assembly}"
    );
}

#[test]
fn match_patterns_must_have_the_matched_type() {
    assert!(checked("fun main() { match 2 { 1 => {} 2 => {} _ => {} } }").is_ok());
    assert!(checked("enum Choice { yes, no } fun main() { var c=Choice.yes; match c { Choice.yes => {} _ => {} } }").is_ok());
    assert!(checked("fun main() { match 1 { true => {} } }").is_err());
    assert!(checked("fun main() { match \"text\" { \"text\" => {} } }").is_err());
    assert!(checked("fun main() { match 1 { 1 => {} 1 => {} } }").is_err());
    assert!(checked("fun main() { var pattern=1; match 1 { pattern => {} } }").is_err());
}

#[test]
fn enum_matches_must_be_exhaustive() {
    assert!(
        checked(
            "enum Choice { first, second } fun main() { var choice=Choice.first; match choice { Choice.first => {} Choice.second => {} } }"
        )
        .is_ok()
    );
    assert!(
        checked(
            "enum Choice { first, second } fun main() { var choice=Choice.first; match choice { Choice.first => {} _ => {} } }"
        )
        .is_ok()
    );

    let missing = checked(
        "enum Choice { first, second, third } fun main() { var choice=Choice.first; match choice { Choice.first => {} } }",
    )
    .err()
    .unwrap();
    assert!(missing.contains("non-exhaustive enum match"), "{missing}");
    assert!(missing.contains("second, third"), "{missing}");

    let unreachable = checked(
        "enum Choice { first, second } fun main() { var choice=Choice.first; match choice { Choice.first => {} Choice.second => {} _ => {} } }",
    )
    .err()
    .unwrap();
    assert!(
        unreachable.contains("unreachable '_' match branch"),
        "{unreachable}"
    );
}

#[test]
fn aliases_share_types_and_disconnect_scalar_values() {
    let program = checked("fun main() { var a=10; var b=a.as_variable; a=20; b=15; b.disconect; a=25; print.newline(b); }").unwrap();
    assert_eq!(program.functions[0].types, [Type::I32, Type::I32]);
    assert!(
        checked("enum E { one } fun main() { var a=E.one; var b=a.as_variable; b.disconect; }")
            .is_err()
    );
    assert!(
        checked(
            r#"
        enum E { one }
        class C(pub value:int) { fun __new__() {} }
        fun main() {
            var symbol=identity().as_variable;
            symbol=E.as_variable;
            var choice=symbol.one;
            var ClassAlias=C.as_variable;
            var object=ClassAlias(value=1);
            print.newline(choice);
            print.newline(object.value);
        }
        fun identity(value:int) r:int { r=value; }
    "#
        )
        .is_ok()
    );
    assert!(
        crate::syntax::parse(
            "fun main() { var f=work().as_variable; f.disconect; } fun work() r:None {}"
        )
        .unwrap_err()
        .contains("cannot be disconnected")
    );
}

#[test]
fn alias_management_queries_and_state_changes_are_typed() {
    checked(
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
            alias.change_only(12);
            alias.sync();
            alias.desync();
            alias.reattach(child);
            alias.disconnect();
            alias.changename(saved);
            print.newline(saved);
        }"#,
    )
    .unwrap();
}

#[test]
fn logical_remainder_and_optional_values_are_typed() {
    assert!(
        checked(
            r#"
        class Options(pub &value:int) { fun __new__() {} }
        fun main() {
            var logic = not false and true || false;
            var remainder = 17 % 5;
            show(); show(0); show(None);
            var empty = Options();
            var full = Options(value=7);
            print.newline(empty.value);
            print.newline(full.value);
            warn("careful");
        }
        fun show($value:int) r:None { print.newline(value); }
    "#
        )
        .is_ok()
    );
    for source in [
        "fun main() { var bad = 1 || true; }",
        "fun main() { var bad = 1.5 % 1.0; }",
        "fun main() { required(); } fun required($a:int,b:int) r:None {}",
        "fun main() { panic(123); }",
        "fun main() { optional(1,2); } fun optional($value:int) r:None {}",
        "fun main() {} fun bad($optional:int,required:int) r:None {}",
        "class Required(value:int) { fun __new__() {} } fun main() { var value=Required(); }",
    ] {
        assert!(checked(source).is_err(), "accepted {source}");
    }

    assert!(
        checked(
            r#"
        class C(pub &value:int) {
            fun __new__() {}
            pub fun report($fallback:int) result:None {
                print.newline(self.value);
                print.newline(fallback);
            }
        }
        fun main() { var c=C(); c.report(); c.report(0); }
    "#
        )
        .is_ok()
    );
}

#[test]
fn wide_optional_values_and_nested_classes_are_typed() {
    let result = checked(
        r#"
        class Child(pub value:int) { fun __new__() {} }
        class Options(pub &text:string,pub &wide:f128,pub &child:Child) { fun __new__() {} }
        fun main() {
            var child=Child(value=7);
            var empty=Options();
            var full=Options(text="hello",wide=1.25:f128,child=child);
            print.newline(empty.text);
            print.newline(full.text);
            print.newline(full.wide);
            print.newline(full.child.value);
            show(); show("world",2.5:f128,child);
        }
        fun show($text:string,$wide:f128,$child:Child) r:None {
            print.newline(text); print.newline(wide); print.newline(child.value);
        }
    "#,
    );
    assert!(result.is_ok(), "{:?}", result.err());
}

#[test]
fn try_expressions_have_optional_string_type() {
    let program = checked(
        "fun main() { var result = try { var value=1; value =/ 0; }; print.newline(result); }",
    )
    .unwrap();
    assert_eq!(
        *program.functions[0].types.last().unwrap(),
        Type::Optional(Type::List(Type::CHAR_ID).id())
    );
}

#[test]
fn offsets_preserve_types_and_reject_unsafe_uses() {
    let program = checked(
        "fun main() { var source=10:i16; var address=source.offset; var value=address.by_offset; print.newline(value); }",
    )
    .unwrap();
    assert_eq!(program.functions[0].types[1], Type::Offset(Type::I16.id()));
    assert_eq!(program.functions[0].types[2], Type::I16);

    for source in [
        "fun main() { var source=10; var address=source.offset; source.remove; var value=address.by_offset; }",
        "fun main() { var source=10; var address=source.offset; print.newline(address); }",
        "fun main() { var source=10; var address=source.offset; var values=List[address]; }",
    ] {
        assert!(
            checked(source).is_err(),
            "unsafe offset use must fail: {source}"
        );
    }
}

#[test]
fn checks_console_input_and_standard_io_bindings() {
    checked(
        r#"fun main() { var a=input(); var b=input("Prompt: "); print.newline(a+b); input(); }"#,
    )
    .unwrap();
    for source in [
        r#"fun main() { var a=input(42); }"#,
        r#"fun main() { var a=input("x", "y"); }"#,
        r#"fun main() { var a=1; a=input(); }"#,
    ] {
        assert!(checked(source).is_err(), "accepted {source}");
    }
    let files = vec![(String::new(), r#"pack std/io; use std/io:[read_line,read,write,writeln]; fun main() { var a=read_line(); var b=read("Name: "); write(a); writeln(b); }"#.into())];
    check(&syntax::parse_modules(&files).unwrap()).unwrap();
    checked(
        "fun input() result:int { result=42; } fun main() { var n=input(); print.newline(n+1); }",
    )
    .unwrap();
}

#[test]
fn checks_hash_map_and_hash_set_types() {
    let source = r#"
pack std/collections;
use std/collections:[HashMap,HashSet];
fun main() {
    var scores=HashMap<string,int>();
    scores.insert("Ada",42);
    print.newline(scores.get("Ada"));
    print.newline(scores.get_or("missing",0));
    print.newline(scores.contains_key("Ada"));
    print.newline(scores.len());
    for key in scores.keys() { print.newline(key); }
    var names=HashSet<string>();
    names.insert("Ada");
    names.remove("Ada");
    print.newline(names.is_empty());
}
"#;
    let parsed = syntax::parse_modules(&[(String::new(), source.into())]).unwrap();
    check(&parsed).unwrap();
    for body in [
        "var m=HashMap<string,int>(); m.insert(1,2);",
        "var m=HashMap<string,int>(); m.insert(\"a\",\"b\");",
        "var s=HashSet<string>(); s.insert(1);",
        "var s=HashSet<f64>();",
        "var m=HashMap<string,int>(storage_size=1);",
        "var s=HashSet<int>(); __collections_clear(s);",
    ] {
        let source = format!(
            "pack std/collections; use std/collections:[HashMap,HashSet]; fun main() {{ {body} }}"
        );
        let parsed = syntax::parse_modules(&[(String::new(), source)]).unwrap();
        assert!(check(&parsed).is_err(), "accepted {body}");
    }
}

#[test]
fn bundled_algorithms_load_dependencies_and_check_argument_types() {
    for source in [
        "pack std/stats; use std/stats:[median,variance]; fun main() { print.newline(median(List[3.0,1.0,2.0])); print.newline(variance(List[1.0])); }",
        "pack std/math; pack std/lists; fun main() { print.newline(std/math:gcd(54,24)); var a=std/lists:sorted<int>(List[2,1]); print.newline(a[0]); }",
    ] {
        let parsed = syntax::parse_modules(&[(String::new(), source.into())]).unwrap();
        check(&parsed).unwrap();
    }
    for source in [
        "pack std/math; use std/math:[gcd]; fun main() { gcd(1.5,2); }",
        "pack std/stats; use std/stats:[mean]; fun main() { mean(List[true,false]); }",
        "pack std/lists; use std/lists:[contains]; fun main() { contains<int>(List[1,2],\"bad\"); }",
    ] {
        let parsed = syntax::parse_modules(&[(String::new(), source.into())]).unwrap();
        assert!(check(&parsed).is_err(), "accepted {source}");
    }
}

#[test]
fn assignment_type_mismatch_labels_the_complete_rhs() {
    let source = "fun main() { var value = 1; value = \"text\"; }";
    let program = syntax::parse(source).unwrap();
    let diagnostic = crate::typed::check_diagnostic(&program, source)
        .err()
        .unwrap();
    assert_eq!(
        &source[diagnostic.span().start as usize..diagnostic.span().end as usize],
        "\"text\""
    );
    assert_eq!(
        diagnostic.primary.message.as_deref(),
        Some("expected `i32`, found `List[char]`")
    );
}

#[test]
fn nested_assignment_mismatch_points_to_the_failing_expression() {
    let source = "fun main() { var x = 1; if true { var _y = 0; x = \"no\"; } }";
    let program = syntax::parse(source).unwrap();
    let diagnostic = crate::typed::check_diagnostic(&program, source)
        .err()
        .unwrap();
    assert_eq!(
        &source[diagnostic.span().start as usize..diagnostic.span().end as usize],
        "\"no\""
    );
}

#[test]
fn negative_decimal_mismatch_retains_expression_location() {
    let source = "fun main() { var x = 1; x = -1.5; }";
    let program = syntax::parse(source).unwrap();
    let diagnostic = crate::typed::check_diagnostic(&program, source)
        .err()
        .unwrap();
    assert_eq!(
        &source[diagnostic.span().start as usize..diagnostic.span().end as usize],
        "-1.5"
    );
}

#[test]
fn statement_type_errors_preserve_module_when_expressions_succeed() {
    let sources = vec![
        ("lib".into(), "pub fun value() r:int { r=1; }".into()),
        (
            String::new(),
            "pack lib;\nfun main() { exit(code=\"s\"); }".into(),
        ),
    ];
    let program = syntax::parse_modules(&sources).unwrap();
    let located = crate::typed::check_module_diagnostic(&program, &sources)
        .err()
        .unwrap();
    assert_eq!(located.module, "");
}

#[test]
fn random_namespace_preserves_number_and_list_types() {
    checked(
        r#"fun main() {
        var unit = rng.random();
        var integer = rng.random(1,100);
        var decimal = rng.random(1.0,100.0);
        var flag = rng.rng_bool();
        var chance = rng.pick(1,100);
        var word = rng.choise(List["a","b"]);
        var words = rng.shuffle(List["a","b"]);
        print.newline(word); print.newline(words[0]);
    }"#,
    )
    .unwrap();
    for body in [
        "rng.random(1);",
        "rng.random(true,false);",
        "rng.choise(1);",
        "rng.shuffle(1);",
        "rng.pick(1.5,100);",
    ] {
        assert!(
            checked(&format!("fun main() {{ {body} }}")).is_err(),
            "accepted {body}"
        );
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn standalone_constant_printing_matches_runtime_bytes() {
    for (body, expected) in [
        (
            r#"print.newline("Hello world!");"#,
            b"Hello world!\r\n".as_slice(),
        ),
        (
            r#"print.sameline("a"); print.newline("b");"#,
            b"ab\r\n".as_slice(),
        ),
        (
            r#"print.sameline(""); print.newline("");"#,
            b"\r\n".as_slice(),
        ),
        ("print.newline(\"界🦀\");", "界🦀\r\n".as_bytes()),
        (r#"print.newline("a\nb");"#, b"a\nb\r\n".as_slice()),
    ] {
        let program = checked(&format!("fun main() {{ {body} }}")).unwrap();
        let assembly = crate::codegen::assembly_entry(&program, "main", true);
        assert!(assembly.contains("global _start"), "{assembly}");
        assert!(!assembly.contains("extern "), "{assembly}");
        let directory = std::env::temp_dir().join(format!("ad-native-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let source = directory.join("main.asm");
        let object = directory.join("main.o");
        let executable = directory.join("main");
        std::fs::write(&source, assembly).unwrap();
        assert!(
            std::process::Command::new("nasm")
                .args(["-f", "elf64"])
                .arg(&source)
                .arg("-o")
                .arg(&object)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            std::process::Command::new("cc")
                .args(["-nostdlib", "-no-pie"])
                .arg(&object)
                .arg("-o")
                .arg(&executable)
                .status()
                .unwrap()
                .success()
        );
        let output = std::process::Command::new(&executable).output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, expected);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn runtime_operations_keep_the_runtime_backend() {
    for source in [
        r#"fun main() { var x="x"; print.newline(x); }"#,
        "fun main() { var x=List[1,2]; print.newline(x[0]); }",
        "fun main() { var x=input(); print.newline(x); }",
        "fun main() { var x=try { panic(\"error\"); }; print.newline(x); }",
        "fun main(name:string) { print.newline(name); }",
    ] {
        let program = checked(source).unwrap();
        let assembly = crate::codegen::assembly_entry(&program, "main", true);
        assert!(!assembly.contains("global _start"), "{source}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn runtime_backend_omits_unused_abi_wrappers() {
    let program = checked("fun main() { print.newline(42); }").unwrap();
    let assembly = crate::codegen::assembly_entry(&program, "main", true);
    assert!(!assembly.contains("ad_linux_input:"));
    assert!(!assembly.contains("extern ad_input\n"));
    assert!(assembly.contains("ad_linux_print:"));
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn standalone_exit_uses_the_requested_status() {
    let program = checked("fun main() { exit(code=23); }").unwrap();
    let assembly = crate::codegen::assembly_entry(&program, "main", true);
    assert!(assembly.contains("global _start"));
    assert!(assembly.contains("mov edi, 23\n    mov eax, 60\n    syscall"));
}

#[cfg(target_os = "linux")]
#[test]
fn optimized_parameterless_entry_skips_cli_parsing() {
    let program = checked("fun main() { print.newline(42); }").unwrap();
    let assembly = crate::codegen::assembly_entry(&program, "main", true);
    assert!(!assembly.contains("ad_parse_arguments"));
    assert!(!assembly.contains("ad_argument_specs"));
}

#[test]
fn extra_function_arguments_are_errors_instead_of_panics() {
    let mut program =
        syntax::parse("fun one(a:int,b:int) result:None {} fun main() { one(1,2); }").unwrap();
    program
        .functions
        .iter_mut()
        .find(|f| f.name == "one")
        .unwrap()
        .parameters = 1;
    assert!(check(&program).is_err());
}

#[test]
fn absent_class_constructor_has_no_ir_call() {
    let program = checked("class Player(pub hp:i32) {} fun main() { var player=Player(hp=100); print.newline(player.hp); }").unwrap();
    assert!(!program.functions.iter().any(|f| f.name.contains("__new__")));
    let main = program.functions.iter().find(|f| f.name == "main").unwrap();
    assert!(matches!(
        &main.instructions[0],
        Instruction::Assign(
            _,
            Expression {
                kind: Kind::Construct(_, _, None),
                ..
            }
        )
    ));
}

#[test]
fn boolean_matches_are_exhaustive_and_detect_unreachable_arms() {
    assert!(checked("fun main() { match true { true => {} false => {} } }").is_ok());
    assert!(checked("fun main() { match false { true => {} _ => {} } }").is_ok());
    assert!(checked("fun main() { match true { _ => {} } }").is_ok());
    for (source, message) in [
        (
            "fun main() { match true { true => {} } }",
            "missing values: false",
        ),
        (
            "fun main() { match false { false => {} } }",
            "missing values: true",
        ),
        (
            "fun main() { match true { true => {} false => {} _ => {} } }",
            "unreachable '_'",
        ),
        (
            "fun main() { match true { true => {} false => {} true => {} } }",
            "unreachable match branch",
        ),
    ] {
        let error = checked(source).err().unwrap();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn empty_constructor_is_elided_but_decorators_are_preserved() {
    for (hook, expected) in [
        ("fun __new__() {}", false),
        ("#[trace] fun __new__() {}", true),
    ] {
        let source = format!(
            "fun trace() result:None {{ print.newline(1); }} class C() {{ {hook} }} fun main() {{ var c=C(); }}"
        );
        let program = checked(&source).unwrap();
        let main = program.functions.iter().find(|f| f.name == "main").unwrap();
        let Instruction::Assign(
            _,
            Expression {
                kind: Kind::Construct(_, _, hook),
                ..
            },
        ) = &main.instructions[0]
        else {
            panic!("expected construction");
        };
        assert_eq!(hook.is_some(), expected);
    }
}

#[test]
fn guarded_patterns_require_boolean_guards_and_unconditional_coverage() {
    assert!(
        checked("fun main() { match true { true if false => {} true => {} false => {} } }").is_ok()
    );
    assert!(
        checked(
            "enum E { a, b } fun main() { match E.a { E.a if true => {} E.a => {} E.b => {} } }"
        )
        .is_ok()
    );
    for (source, message) in [
        (
            "fun main() { match true { true if true => {} false => {} } }",
            "missing values: true",
        ),
        (
            "enum E { a, b } fun main() { match E.a { E.a if true => {} E.b => {} } }",
            "missing variants: a",
        ),
        ("fun main() { match 1 { 1 if 42 => {} _ => {} } }", "bool"),
        (
            "fun main() { match 1 { 1 => {} 1 if true => {} _ => {} } }",
            "duplicate pattern",
        ),
    ] {
        let error = checked(source).err().unwrap();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn aom_elides_only_proven_dead_list_copies_in_both_backends() {
    let dead = checked("fun main() { var x=List[1]; var y=x; y[0]=2; print.newline(y); }").unwrap();
    let live = checked(
        "fun main() { var x=List[1]; var y=x; y[0]=2; print.newline(y); print.newline(x); }",
    )
    .unwrap();
    let native_dead = crate::codegen::assembly_entry(&dead, "main", false);
    let native_live = crate::codegen::assembly_entry(&live, "main", false);
    assert_eq!(
        native_live.matches("object_clone\n").count(),
        native_dead.matches("object_clone\n").count() + 1
    );
    let portable_dead = crate::portable::emit(&dead, "main").unwrap();
    let portable_live = crate::portable::emit(&live, "main").unwrap();
    assert_eq!(
        portable_live.matches("ad_object_clone(fields").count(),
        portable_dead.matches("ad_object_clone(fields").count() + 1
    );
}

#[test]
fn aom_read_only_calls_borrow_but_mutating_calls_keep_parameter_copies() {
    let read = checked("fun access(x:List[int]) r:int { r=x[0]; } fun main() { var x=List[1]; print.newline(access(x)); print.newline(x); }").unwrap();
    let write = checked("fun access(x:List[int]) r:int { x[0]=2; r=x[0]; } fun main() { var x=List[1]; print.newline(access(x)); print.newline(x); }").unwrap();
    let native_read = crate::codegen::assembly_entry(&read, "main", false);
    let native_write = crate::codegen::assembly_entry(&write, "main", false);
    assert_eq!(
        native_write.matches("object_clone\n").count(),
        native_read.matches("object_clone\n").count() + 1
    );
    let portable_read = crate::portable::emit(&read, "main").unwrap();
    let portable_write = crate::portable::emit(&write, "main").unwrap();
    assert_eq!(
        portable_write.matches("ad_object_clone(fields").count(),
        portable_read.matches("ad_object_clone(fields").count() + 1
    );
}

#[test]
fn aom_exclusive_access_elides_only_unobservable_parameter_copies() {
    for (definition, initializer) in [
        (
            "fun modify(x:List[int]) r:int { x[0]=9; r=x[0]; }",
            "List[1]",
        ),
        (
            "class C(pub n:int) {} fun modify(x:C) r:int { x.n=9; r=x.n; }",
            "C(n=1)",
        ),
    ] {
        let dead = checked(&format!(
            "{definition} fun main() {{ var x={initializer}; print.newline(modify(x)); }}"
        ))
        .unwrap();
        let live = checked(&format!("{definition} fun main() {{ var x={initializer}; print.newline(modify(x)); print.newline(x); }}")).unwrap();
        let dead_native = crate::codegen::assembly_entry(&dead, "main", false);
        let live_native = crate::codegen::assembly_entry(&live, "main", false);
        assert_eq!(
            live_native.matches("object_clone\n").count(),
            dead_native.matches("object_clone\n").count() + 1
        );
        let dead_c = crate::portable::emit(&dead, "main").unwrap();
        let live_c = crate::portable::emit(&live, "main").unwrap();
        assert_eq!(
            live_c.matches("ad_object_clone(fields").count(),
            dead_c.matches("ad_object_clone(fields").count() + 1
        );
    }
}
