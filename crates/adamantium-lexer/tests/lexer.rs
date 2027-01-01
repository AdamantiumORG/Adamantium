use adamantium_lexer::{
    Keyword, LexError, Lexer, SourceFile, Token, TokenKind, keyword_kind, lex, lex_recovering,
};

fn token_text<'src>(source: &'src str, token: &Token) -> &'src str {
    SourceFile::new(source).text(token.span).unwrap()
}

type ErrorMatcher = fn(&LexError) -> bool;

#[test]
fn scans_long_utf8_string_chunks_around_escapes() {
    let text = "hello 世界 ".repeat(4096);
    let source = format!("\"{text}\\n\\\"{text}\\\\\" tail");
    let tokens = lex(&source).unwrap();
    assert_eq!(
        tokens[0].kind,
        TokenKind::StringLiteral(format!("{text}\n\"{text}\\"))
    );
    assert_eq!(token_text(&source, &tokens[0]), &source[..source.len() - 5]);
    assert_eq!(token_text(&source, &tokens[1]), "tail");
}

#[test]
fn scans_power_operators_and_underscored_type_suffixes() {
    let source = "1_000_u64**2^3 10_f32";
    let tokens = lex(source).unwrap();
    let kinds = tokens.iter().map(|token| &token.kind).collect::<Vec<_>>();
    assert_eq!(kinds[0], &TokenKind::IntLiteral);
    assert_eq!(token_text(source, &tokens[0]), "1_000_u64");
    assert_eq!(kinds[1], &TokenKind::StarStar);
    assert_eq!(kinds[2], &TokenKind::IntLiteral);
    assert_eq!(kinds[3], &TokenKind::Caret);
    assert_eq!(token_text(source, &tokens[5]), "10_f32");
}

#[test]
fn classifies_all_keywords_in_one_contract() {
    let cases = [
        ("true", TokenKind::BoolLiteral(true)),
        ("false", TokenKind::BoolLiteral(false)),
        ("and", TokenKind::Keyword(Keyword::And)),
        ("assert", TokenKind::Keyword(Keyword::Assert)),
        ("break", TokenKind::Keyword(Keyword::Break)),
        ("ch", TokenKind::Keyword(Keyword::Changeable)),
        ("changeable", TokenKind::Keyword(Keyword::Changeable)),
        ("class", TokenKind::Keyword(Keyword::Class)),
        ("record", TokenKind::Keyword(Keyword::Record)),
        ("continue", TokenKind::Keyword(Keyword::Continue)),
        ("define", TokenKind::Keyword(Keyword::Define)),
        ("else", TokenKind::Keyword(Keyword::Else)),
        ("enum", TokenKind::Keyword(Keyword::Enum)),
        ("exit", TokenKind::Keyword(Keyword::Exit)),
        ("for", TokenKind::Keyword(Keyword::For)),
        ("fun", TokenKind::Keyword(Keyword::Fun)),
        ("if", TokenKind::Keyword(Keyword::If)),
        ("implements", TokenKind::Keyword(Keyword::Implements)),
        ("in", TokenKind::Keyword(Keyword::In)),
        ("List", TokenKind::Keyword(Keyword::List)),
        ("loop", TokenKind::Keyword(Keyword::Loop)),
        ("match", TokenKind::Keyword(Keyword::Match)),
        ("None", TokenKind::Keyword(Keyword::None)),
        ("not", TokenKind::Keyword(Keyword::Not)),
        ("offset", TokenKind::Keyword(Keyword::Offset)),
        ("oofset", TokenKind::Keyword(Keyword::Offset)),
        ("or", TokenKind::Keyword(Keyword::Or)),
        ("pack", TokenKind::Keyword(Keyword::Pack)),
        ("panic", TokenKind::Keyword(Keyword::Panic)),
        ("print", TokenKind::Keyword(Keyword::Print)),
        ("priv", TokenKind::Keyword(Keyword::Private)),
        ("pub", TokenKind::Keyword(Keyword::Public)),
        ("return", TokenKind::Keyword(Keyword::Return)),
        ("static", TokenKind::Keyword(Keyword::Static)),
        ("stc", TokenKind::Keyword(Keyword::Static)),
        ("trait", TokenKind::Keyword(Keyword::Trait)),
        ("until", TokenKind::Keyword(Keyword::Until)),
        ("use", TokenKind::Keyword(Keyword::Use)),
        ("var", TokenKind::Keyword(Keyword::Variable)),
        ("variable", TokenKind::Keyword(Keyword::Variable)),
        ("warn", TokenKind::Keyword(Keyword::Warn)),
        ("while", TokenKind::Keyword(Keyword::While)),
    ];

    for (text, expected) in cases {
        assert_eq!(keyword_kind(text), Some(expected), "keyword {text:?}");
    }
    assert_eq!(keyword_kind("custom_name"), None);
}

#[test]
fn removed_then_keyword_is_an_identifier() {
    assert_eq!(keyword_kind("then"), None);
    assert_eq!(
        Lexer::new("then").next().unwrap().unwrap().kind,
        TokenKind::Identifier
    );
}

#[test]
fn token_contract_table_covers_core_lexemes() {
    let cases = [
        ("var", TokenKind::Keyword(Keyword::Variable)),
        ("foo", TokenKind::Identifier),
        ("123", TokenKind::IntLiteral),
        ("1.5", TokenKind::FloatLiteral),
        ("\"hello\"", TokenKind::StringLiteral("hello".into())),
        ("true", TokenKind::BoolLiteral(true)),
        ("false", TokenKind::BoolLiteral(false)),
        ("None", TokenKind::Keyword(Keyword::None)),
        ("+", TokenKind::Plus),
        ("+=", TokenKind::PlusEqual),
        ("==", TokenKind::EqualEqual),
        ("!=", TokenKind::NotEqual),
    ];

    for (source, expected) in cases {
        let tokens = lex(source).unwrap();
        assert_eq!(tokens.len(), 2, "unexpected token count for {source:?}");
        assert_eq!(tokens[0].kind, expected, "wrong token for {source:?}");
        assert_eq!(tokens[1].kind, TokenKind::Eof);
    }

    for source in ["// hello", "/* hello */"] {
        let tokens = lex(source).unwrap();
        assert_eq!(tokens.len(), 1, "comment was not skipped for {source:?}");
        assert_eq!(tokens[0].kind, TokenKind::Eof);
    }
}

#[test]
fn lexical_error_contract_table_covers_invalid_input() {
    let cases: [(&str, ErrorMatcher); 6] = [
        ("@", |error| {
            matches!(error, LexError::UnexpectedCharacter { character: '@', .. })
        }),
        ("\"unterminated", |error| {
            matches!(error, LexError::UnterminatedString { .. })
        }),
        ("/*", |error| {
            matches!(error, LexError::UnterminatedComment { .. })
        }),
        ("1.2.3", |error| {
            matches!(error, LexError::InvalidNumber { .. })
        }),
        ("1e", |error| {
            matches!(error, LexError::InvalidNumber { .. })
        }),
        ("123abc", |error| {
            matches!(error, LexError::InvalidNumber { .. })
        }),
    ];

    for (source, matches_expected_variant) in cases {
        let error = lex(source).unwrap_err();
        assert!(
            matches_expected_variant(&error),
            "wrong error for {source:?}: {error:?}"
        );
    }
}

#[test]
fn separates_tokens_without_whitespace() {
    assert_eq!(
        lex("var x=a+b;")
            .unwrap()
            .into_iter()
            .map(|token| token.kind)
            .collect::<Vec<_>>(),
        [
            TokenKind::Keyword(Keyword::Variable),
            TokenKind::Identifier,
            TokenKind::Equals,
            TokenKind::Identifier,
            TokenKind::Plus,
            TokenKind::Identifier,
            TokenKind::Semicolon,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn separates_calls_and_tracks_positions() {
    let tokens = lex("// call\nfoo(a,b)").unwrap();
    assert_eq!(
        tokens.iter().map(|token| &token.kind).collect::<Vec<_>>(),
        [
            &TokenKind::Identifier,
            &TokenKind::LeftParen,
            &TokenKind::Identifier,
            &TokenKind::Comma,
            &TokenKind::Identifier,
            &TokenKind::RightParen,
            &TokenKind::Eof,
        ]
    );
    assert_eq!(
        SourceFile::new("// call\nfoo(a,b)").span_location(tokens[0].span),
        Some(adamantium_lexer::SourceLocation { line: 2, column: 1 })
    );
}

#[test]
fn exposes_a_streaming_scanner() {
    let mut lexer = Lexer::new("foo+1");
    assert_eq!(lexer.next_token().unwrap().kind, TokenKind::Identifier);
    assert_eq!(lexer.next_token().unwrap().kind, TokenKind::Plus);
    assert_eq!(lexer.next_token().unwrap().kind, TokenKind::IntLiteral);
    assert_eq!(lexer.next_token().unwrap().kind, TokenKind::Eof);
}

#[test]
fn lexer_implements_a_finite_token_iterator() {
    let tokens = Lexer::new("var value=10;")
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(tokens[0].kind, TokenKind::Keyword(Keyword::Variable));
    assert_eq!(tokens.last().unwrap().kind, TokenKind::Eof);
    assert_eq!(
        tokens
            .iter()
            .filter(|token| token.kind == TokenKind::Eof)
            .count(),
        1
    );
}

#[test]
fn spans_slice_the_exact_utf8_source_text() {
    let source = "var text=\"界abc\";";
    let tokens = lex(source).unwrap();
    assert_eq!(token_text(source, &tokens[0]), "var");
    assert_eq!(token_text(source, &tokens[1]), "text");
    assert_eq!(token_text(source, &tokens[3]), "\"界abc\"");
    assert_eq!(tokens[3].span.start, 9);
    assert_eq!(tokens[3].span.end, source.find(';').unwrap() as u32);
    assert_eq!(token_text(source, tokens.last().unwrap()), "");
}

#[test]
fn operators_use_maximal_munch() {
    let source = "= == != < <= > >= -> => || && += -= *= /= %= .. ::";
    let tokens = lex(source).unwrap();
    assert_eq!(
        tokens.iter().map(|token| &token.kind).collect::<Vec<_>>(),
        [
            &TokenKind::Equals,
            &TokenKind::EqualEqual,
            &TokenKind::NotEqual,
            &TokenKind::Less,
            &TokenKind::LessEqual,
            &TokenKind::Greater,
            &TokenKind::GreaterEqual,
            &TokenKind::Arrow,
            &TokenKind::FatArrow,
            &TokenKind::LogicalOr,
            &TokenKind::LogicalAnd,
            &TokenKind::PlusEqual,
            &TokenKind::MinusEqual,
            &TokenKind::StarEqual,
            &TokenKind::SlashEqual,
            &TokenKind::PercentEqual,
            &TokenKind::DotDot,
            &TokenKind::DoubleColon,
            &TokenKind::Eof,
        ]
    );
    for token in &tokens[..tokens.len() - 1] {
        assert_eq!(
            token_text(source, token).len(),
            (token.span.end - token.span.start) as usize
        );
    }
}

#[test]
fn compound_operators_win_without_surrounding_whitespace() {
    let source = "a==b a!=b a<=b a>=b a&&b a||b a+=b a-=b a*=b a/=b x=>y x->y a::b 0..10";
    let tokens = lex(source).unwrap();
    let compounds = tokens
        .iter()
        .filter(|token| {
            matches!(
                token.kind,
                TokenKind::EqualEqual
                    | TokenKind::NotEqual
                    | TokenKind::LessEqual
                    | TokenKind::GreaterEqual
                    | TokenKind::LogicalAnd
                    | TokenKind::LogicalOr
                    | TokenKind::PlusEqual
                    | TokenKind::MinusEqual
                    | TokenKind::StarEqual
                    | TokenKind::SlashEqual
                    | TokenKind::FatArrow
                    | TokenKind::Arrow
                    | TokenKind::DoubleColon
                    | TokenKind::DotDot
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(compounds.len(), 14);
    assert!(
        compounds
            .iter()
            .all(|token| token_text(source, token).len() == 2)
    );
}

#[test]
fn minus_is_always_separate_from_numeric_literals() {
    let source = "-123 -a a-123 a--b";
    let tokens = lex(source).unwrap();
    assert_eq!(
        tokens.iter().map(|token| &token.kind).collect::<Vec<_>>(),
        [
            &TokenKind::Minus,
            &TokenKind::IntLiteral,
            &TokenKind::Minus,
            &TokenKind::Identifier,
            &TokenKind::Identifier,
            &TokenKind::Minus,
            &TokenKind::IntLiteral,
            &TokenKind::Identifier,
            &TokenKind::Minus,
            &TokenKind::Minus,
            &TokenKind::Identifier,
            &TokenKind::Eof,
        ]
    );
    assert_eq!(token_text(source, &tokens[1]), "123");
}

#[test]
fn distinguishes_decimal_points_member_dots_and_ranges() {
    let source = "foo.bar 123.45 123. .123 1..10 0..10";
    let tokens = lex(source).unwrap();
    assert_eq!(
        tokens.iter().map(|token| &token.kind).collect::<Vec<_>>(),
        [
            &TokenKind::Identifier,
            &TokenKind::Dot,
            &TokenKind::Identifier,
            &TokenKind::FloatLiteral,
            &TokenKind::IntLiteral,
            &TokenKind::Dot,
            &TokenKind::Dot,
            &TokenKind::IntLiteral,
            &TokenKind::IntLiteral,
            &TokenKind::DotDot,
            &TokenKind::IntLiteral,
            &TokenKind::IntLiteral,
            &TokenKind::DotDot,
            &TokenKind::IntLiteral,
            &TokenKind::Eof,
        ]
    );
    assert_eq!(token_text(source, &tokens[3]), "123.45");
    assert_eq!(token_text(source, &tokens[4]), "123");
    assert_eq!(token_text(source, &tokens[9]), "..");
}

#[test]
fn literal_kinds_are_complete_and_unambiguous() {
    let source = "10 1.5 1e3 true false \"text\"";
    let tokens = lex(source).unwrap();
    assert_eq!(
        tokens.iter().map(|token| &token.kind).collect::<Vec<_>>(),
        [
            &TokenKind::IntLiteral,
            &TokenKind::FloatLiteral,
            &TokenKind::FloatLiteral,
            &TokenKind::BoolLiteral(true),
            &TokenKind::BoolLiteral(false),
            &TokenKind::StringLiteral("text".into()),
            &TokenKind::Eof,
        ]
    );
    assert_eq!(token_text(source, &tokens[0]), "10");
    assert_eq!(token_text(source, &tokens[2]), "1e3");
}

#[test]
fn recognizes_numeric_suffixes_without_allocating_literal_values() {
    let source = "123 123.0 123.45 123:i32 123:u64 1.5:f64 1e3:f128 7:Number";
    let tokens = lex(source).unwrap();
    assert_eq!(
        tokens.iter().map(|token| &token.kind).collect::<Vec<_>>(),
        [
            &TokenKind::IntLiteral,
            &TokenKind::FloatLiteral,
            &TokenKind::FloatLiteral,
            &TokenKind::IntLiteral,
            &TokenKind::IntLiteral,
            &TokenKind::FloatLiteral,
            &TokenKind::FloatLiteral,
            &TokenKind::IntLiteral,
            &TokenKind::Eof,
        ]
    );
    assert_eq!(token_text(source, &tokens[3]), "123:i32");
    assert_eq!(token_text(source, &tokens[5]), "1.5:f64");
    assert_eq!(token_text(source, &tokens[6]), "1e3:f128");
    assert_eq!(token_text(source, &tokens[7]), "7:Number");
}

#[test]
fn rejects_malformed_numeric_literals_with_their_complete_span() {
    for (source, expected_message) in [
        ("123abc", "must be separated"),
        ("1.2.3", "only one decimal point"),
        ("123:", "expected a type"),
        ("1e", "expected exponent digits"),
        ("1e+", "expected exponent digits"),
    ] {
        let error = lex(source).unwrap_err();
        assert!(
            error.message().contains(expected_message),
            "unexpected error for {source:?}: {error}"
        );
        assert_eq!(error.span().start, 0);
        assert_eq!(error.span().end, source.len() as u32);
    }
}

#[test]
fn skips_comments_by_default_and_preserves_them_on_request() {
    let source = "var x=10; // explanation\n/* block */ x=x+1;";
    let ordinary = lex(source).unwrap();
    assert!(
        ordinary
            .iter()
            .all(|token| !matches!(token.kind, TokenKind::LineComment | TokenKind::BlockComment))
    );

    let mut lexer = Lexer::with_comments(source);
    let mut preserved = Vec::new();
    loop {
        let token = lexer.next_token().unwrap();
        let finished = token.kind == TokenKind::Eof;
        preserved.push(token);
        if finished {
            break;
        }
    }
    let comments = preserved
        .iter()
        .filter(|token| matches!(token.kind, TokenKind::LineComment | TokenKind::BlockComment))
        .collect::<Vec<_>>();
    assert_eq!(comments.len(), 2);
    let source_file = SourceFile::new(source);
    assert_eq!(source_file.text(comments[0].span), Some("// explanation"));
    assert_eq!(source_file.text(comments[1].span), Some("/* block */"));
    assert_eq!(
        source_file.span_location(comments[0].span),
        Some(adamantium_lexer::SourceLocation {
            line: 1,
            column: 11,
        })
    );
    assert_eq!(
        source_file.span_location(comments[1].span),
        Some(adamantium_lexer::SourceLocation { line: 2, column: 1 })
    );
}

#[test]
fn comments_never_reach_the_default_parser_token_stream() {
    let source = "var x = 10; // hello\n/* first\n   second */\nprint.newline(x);";
    let tokens = lex(source).unwrap();
    assert_eq!(
        tokens.iter().map(|token| &token.kind).collect::<Vec<_>>(),
        [
            &TokenKind::Keyword(Keyword::Variable),
            &TokenKind::Identifier,
            &TokenKind::Equals,
            &TokenKind::IntLiteral,
            &TokenKind::Semicolon,
            &TokenKind::Keyword(Keyword::Print),
            &TokenKind::Dot,
            &TokenKind::Identifier,
            &TokenKind::LeftParen,
            &TokenKind::Identifier,
            &TokenKind::RightParen,
            &TokenKind::Semicolon,
            &TokenKind::Eof,
        ]
    );
    assert_eq!(token_text(source, &tokens[5]), "print");
    assert_eq!(
        SourceFile::new(source).span_location(tokens[5].span),
        Some(adamantium_lexer::SourceLocation { line: 4, column: 1 })
    );
}

#[test]
fn reports_an_unterminated_multiline_comment_with_its_full_span() {
    let source = "/* first\nsecond";
    assert_eq!(
        lex(source).unwrap_err(),
        LexError::UnterminatedComment {
            span: adamantium_lexer::Span {
                start: 0,
                end: source.len() as u32,
            }
        }
    );
}

#[test]
fn recovering_lexer_reports_multiple_errors_and_keeps_valid_tokens() {
    let source = "@ var first=1; ~ \"bad\\q\" var second=2; 123abc";
    let output = lex_recovering(source);

    assert_eq!(output.errors.len(), 4);
    assert!(matches!(
        output.errors[0],
        LexError::UnexpectedCharacter { character: '@', .. }
    ));
    assert!(matches!(
        output.errors[1],
        LexError::UnexpectedCharacter { character: '~', .. }
    ));
    assert!(matches!(
        output.errors[2],
        LexError::InvalidEscape { escape: 'q', .. }
    ));
    assert!(matches!(output.errors[3], LexError::InvalidNumber { .. }));
    assert_eq!(
        output
            .tokens
            .iter()
            .filter(|token| token.kind == TokenKind::Keyword(Keyword::Variable))
            .count(),
        2
    );
    assert_eq!(output.tokens.last().unwrap().kind, TokenKind::Eof);
}

#[test]
fn lexer_diagnostics_never_panic_on_invalid_user_input() {
    for source in ["@", "\"unterminated", "\"bad\\q\"", "/* open", "1e+"] {
        let result = std::panic::catch_unwind(|| lex_recovering(source));
        assert!(result.is_ok(), "lexer panicked for {source:?}");
        assert!(!result.unwrap().errors.is_empty());
    }
}

#[test]
fn randomized_utf8_input_never_panics_the_lexer() {
    let alphabet = [
        'a', 'Z', '0', '_', '{', '}', '(', ')', '[', ']', ';', ':', '=', ',', '+', '-', '*', '/',
        '%', '!', '<', '>', '|', '&', '$', '"', '\n', '\0', 'λ', '界', '🦀',
    ];
    let mut state = 0x517c_c1b7_2722_0a95_u64;
    for case in 0..10_000 {
        state ^= state << 7;
        state ^= state >> 9;
        state ^= state << 8;
        let length = state as usize % 128;
        let mut source = String::with_capacity(length);
        for _ in 0..length {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            source.push(alphabet[state as usize % alphabet.len()]);
        }
        let result = std::panic::catch_unwind(|| lex_recovering(&source));
        assert!(result.is_ok(), "lexer panicked for corpus case {case}");
    }
}

#[test]
fn comment_markers_inside_strings_remain_string_contents() {
    let source = "\"// text\" \"/* text */\"";
    let tokens = lex(source).unwrap();
    assert_eq!(
        tokens.iter().map(|token| &token.kind).collect::<Vec<_>>(),
        [
            &TokenKind::StringLiteral("// text".into()),
            &TokenKind::StringLiteral("/* text */".into()),
            &TokenKind::Eof,
        ]
    );
}

#[test]
fn decodes_string_escapes_and_unicode() {
    let source = "\"hello\" \"hello\\nworld\" \"quote: \\\"\" \"unicode: 界abc\"";
    let tokens = lex(source).unwrap();
    assert_eq!(tokens[0].kind, TokenKind::StringLiteral("hello".into()));
    assert_eq!(
        tokens[1].kind,
        TokenKind::StringLiteral("hello\nworld".into())
    );
    assert_eq!(tokens[2].kind, TokenKind::StringLiteral("quote: \"".into()));
    assert_eq!(
        tokens[3].kind,
        TokenKind::StringLiteral("unicode: 界abc".into())
    );
    assert_eq!(token_text(source, &tokens[3]), "\"unicode: 界abc\"");
}

#[test]
fn returns_structured_string_errors_with_precise_spans() {
    let unterminated = lex("\"unterminated").unwrap_err();
    assert_eq!(
        unterminated,
        LexError::UnterminatedString {
            span: adamantium_lexer::Span { start: 0, end: 13 }
        }
    );

    let invalid_escape = lex("\"bad escape \\q\"").unwrap_err();
    assert_eq!(
        invalid_escape,
        LexError::InvalidEscape {
            span: adamantium_lexer::Span { start: 12, end: 14 },
            escape: 'q',
        }
    );
    assert!(
        invalid_escape
            .to_string()
            .contains("unsupported string escape")
    );
}

#[test]
fn lexes_literals_comments_and_reports_errors() {
    let tokens = lex("/* x */ 12.5e-2 \"line\\ntext\"").unwrap();
    assert_eq!(tokens[0].kind, TokenKind::FloatLiteral);
    assert_eq!(
        token_text("/* x */ 12.5e-2 \"line\\ntext\"", &tokens[0]),
        "12.5e-2"
    );
    assert_eq!(
        tokens[1].kind,
        TokenKind::StringLiteral("line\ntext".into())
    );
    assert!(
        lex("/* missing")
            .unwrap_err()
            .message()
            .contains("unterminated")
    );
    assert!(
        lex("\"bad\\q\"")
            .unwrap_err()
            .message()
            .contains("unsupported")
    );
}

#[test]
fn lexes_decorator_markers_as_punctuation() {
    let tokens = lex("#[log] #[!trace]").unwrap();
    assert_eq!(tokens[0].kind, TokenKind::Hash);
    assert_eq!(tokens[1].kind, TokenKind::LeftBracket);
    assert_eq!(tokens[2].kind, TokenKind::Identifier);
    assert_eq!(tokens[3].kind, TokenKind::RightBracket);
    assert_eq!(tokens[4].kind, TokenKind::Hash);
    assert_eq!(tokens[6].kind, TokenKind::Bang);
}

#[test]
fn unexpected_unicode_characters_are_consumed_without_skipping_valid_input() {
    let output = lex_recovering("@🦀~123");
    assert_eq!(output.errors.len(), 3);
    assert_eq!(output.tokens.len(), 2);
    assert_eq!(output.tokens[0].span.start, 6);
    assert_eq!(output.tokens[0].span.end, 9);
    assert_eq!(output.tokens[1].kind, TokenKind::Eof);
    for (error, character) in output.errors.iter().zip(['@', '🦀', '~']) {
        assert!(
            matches!(error, LexError::UnexpectedCharacter { character: actual, .. } if *actual == character)
        );
    }
}

#[test]
fn numeric_separators_stay_in_one_numeric_token() {
    for source in ["1_000", "1_000_000", "1_000_000_000", "65_535:u16"] {
        let tokens = lex(source).unwrap();
        assert_eq!(tokens[0].kind, TokenKind::IntLiteral);
        assert_eq!(token_text(source, &tokens[0]), source);
        assert_eq!(tokens.len(), 2);
    }
    for source in ["1_", "1__0", "1_e3", "1_.0", "1e_3"] {
        assert!(lex(source).is_err(), "{source}");
    }
}
