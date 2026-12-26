#[test]
fn public_formatter_is_deterministic_and_idempotent() {
    let source = "fun main(){var value=1+2;print.newline(value);}";
    let formatted = adamantium_fmt::format_source(source).unwrap();
    assert_eq!(
        adamantium_fmt::format_source(&formatted).unwrap(),
        formatted
    );
    assert!(formatted.contains("var value = 1 + 2;"));
}

#[test]
fn formatting_preserves_numeric_separator_tokens() {
    let source =
        "fun main(){var n=1_000+1_000_000;var f=1_2.3_4e1_0;for i in 0..=1_000{print.newline(i);}}";
    let formatted = adamantium_fmt::format_source(source).unwrap();
    assert!(formatted.contains("1_000 + 1_000_000"), "{formatted}");
    assert!(formatted.contains("1_2.3_4e1_0"), "{formatted}");
    assert!(adamantium_lexer::lex(&formatted).is_ok(), "{formatted}");
    assert_eq!(
        adamantium_fmt::format_source(&formatted).unwrap(),
        formatted
    );
    for number in ["1_", "1__0", "1_.0", "1.0_e1", "1e1_"] {
        assert!(adamantium_fmt::format_source(number).is_err(), "{number}");
    }
}

#[test]
fn character_and_unicode_escape_literals_survive_formatting() {
    let source =
        r#"fun main(){let a:char='🔥';let b:char='\u{e8}';let text:String="e\u{301}";print(a);}"#;
    let formatted = adamantium_fmt::format_source(source).unwrap();
    assert!(formatted.contains("'🔥'"));
    assert!(formatted.contains(r"'\u{e8}'"));
    assert!(formatted.contains(r#""e\u{301}""#));
    assert_eq!(
        adamantium_fmt::format_source(&formatted).unwrap(),
        formatted
    );
}
