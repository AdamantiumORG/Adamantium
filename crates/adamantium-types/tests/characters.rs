use adamantium_types::{Type, Value, convert, display, operation, scalar, string_from_utf8};

const TEXT: Type = Type::List(Type::CHAR_ID);

fn text(value: &str) -> Value {
    string_from_utf8(value.as_bytes()).unwrap()
}

fn length(value: Value, op: u32) -> u64 {
    operation(op, TEXT, value, Value::default(), Value::default())
        .unwrap()
        .lo
}

#[test]
fn scalar_validation_and_checked_conversions() {
    assert_eq!(Type::parse("char"), Some(Type::Char));
    assert_eq!(
        adamantium_types::infer_literal("'è'"),
        adamantium_types::PrimitiveType::Char
    );
    assert_eq!(
        adamantium_types::infer_literal("\"Hello\""),
        adamantium_types::PrimitiveType::List(Type::CHAR_ID)
    );
    assert_eq!(Type::from_id(Type::CHAR_ID), Some(Type::Char));
    assert_eq!(Type::from_id(12 << 3), None);
    assert_eq!(Type::parse("String"), None);
    for name in ["String", "string", "List[char]"] {
        assert_eq!(adamantium_types::prelude_type(name), Some(TEXT));
    }
    for c in ['\0', 'A', 'è', '🔥', '\u{10ffff}'] {
        let v = convert(
            Value {
                lo: c as u32 as u64,
                hi: 0,
            },
            Type::U32,
            Type::Char,
        )
        .unwrap();
        assert_eq!(scalar(v).unwrap(), c);
        assert_eq!(display(v, Type::Char).unwrap(), c.to_string());
        assert_eq!(
            convert(v, Type::Char, Type::U32).unwrap().lo,
            c as u32 as u64
        );
    }
    for invalid in [0xd800, 0xdfff, 0x110000, u64::MAX] {
        assert!(scalar(Value { lo: invalid, hi: 0 }).is_err());
        assert!(convert(Value { lo: invalid, hi: 0 }, Type::U64, Type::Char).is_err());
    }
    assert!(scalar(Value { lo: 65, hi: 1 }).is_err());
}

#[test]
fn utf8_boundaries_reject_invalid_sequences() {
    for invalid in [
        &[0xff][..],
        &[0xc0, 0xaf],
        &[0xed, 0xa0, 0x80],
        &[0xf4, 0x90, 0x80, 0x80],
        &[0xe2, 0x82],
        &[0x80],
    ] {
        assert!(string_from_utf8(invalid).is_err());
    }
}

#[test]
fn lengths_equality_and_concatenation_preserve_scalar_content() {
    let scope = adamantium_types::enter_owned_scope();
    for (s, scalars, bytes, graphemes) in [
        ("", 0, 0, 0),
        ("ASCII", 5, 5, 5),
        ("Caffè", 5, 6, 5),
        ("🔥", 1, 4, 1),
        ("é", 1, 2, 1),
        ("e\u{301}", 2, 3, 1),
        ("👨‍👩‍👧‍👦", 7, 25, 1),
        ("🇵🇱", 2, 8, 1),
        ("\r\n", 2, 2, 1),
    ] {
        let value = text(s);
        assert_eq!(length(value, 14), scalars);
        assert_eq!(length(value, 16), bytes);
        assert_eq!(length(value, 17), graphemes);
        assert_eq!(display(value, TEXT).unwrap(), s);
        assert_eq!(
            operation(7, TEXT, value, text(s), Value::default())
                .unwrap()
                .lo,
            1
        );
    }
    assert_eq!(
        operation(7, TEXT, text("é"), text("e\u{301}"), Value::default())
            .unwrap()
            .lo,
        0
    );
    let joined = operation(0, TEXT, text("Caff"), text("è🔥"), Value::default()).unwrap();
    assert_eq!(display(joined, TEXT).unwrap(), "Caffè🔥");
    // SAFETY: all allocations created in this test are dead after these assertions.
    unsafe { adamantium_types::leave_owned_scope(scope) };
}
