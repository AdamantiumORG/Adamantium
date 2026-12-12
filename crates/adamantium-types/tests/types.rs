#[test]
fn infers_default_integer() {
    assert_eq!(
        adamantium_types::infer_literal("10"),
        adamantium_types::PrimitiveType::Int
    );
}

#[test]
fn displays_nested_lists_optionals_and_lossy_strings() {
    use adamantium_types::{Type, Value, display};
    let values = [Value { lo: 0, hi: 1 }, Value { lo: 0, hi: 0 }];
    let inner = Value {
        lo: values.as_ptr() as u64,
        hi: values.len() as u64,
    };
    let lists = [inner, Value::default()];
    let outer = Value {
        lo: lists.as_ptr() as u64,
        hi: lists.len() as u64,
    };
    let optional = Type::Optional(Type::I32.id());
    assert_eq!(
        display(outer, Type::List(Type::List(optional.id()).id())).unwrap(),
        "[[0, None], []]"
    );
    let bytes = b"hello\xffworld";
    let string = Value {
        lo: bytes.as_ptr() as u64,
        hi: bytes.len() as u64,
    };
    let boxed = Value {
        lo: &string as *const Value as u64,
        hi: 2,
    };
    assert_eq!(
        display(boxed, Type::Optional(Type::String.id())).unwrap(),
        "hello\u{fffd}world"
    );
}

#[test]
fn display_preserves_validation_errors() {
    use adamantium_types::{Type, Value, display};
    let invalid = Value { lo: 0, hi: 1 };
    for (ty, message) in [
        (Type::String, "invalid string pointer"),
        (Type::List(Type::I32.id()), "invalid List pointer"),
    ] {
        assert_eq!(display(invalid, ty).unwrap_err(), message);
    }
    let values = [invalid];
    let list = Value {
        lo: values.as_ptr() as u64,
        hi: 1,
    };
    assert_eq!(
        display(list, Type::List(Type::String.id())).unwrap_err(),
        "invalid string pointer"
    );
    assert_eq!(
        display(Value { lo: 0, hi: 2 }, Type::Optional(Type::String.id())).unwrap_err(),
        "invalid boxed optional value"
    );
}

#[test]
fn nested_optionals_preserve_absent_and_zero_inner_values() {
    use adamantium_types::{Type, Value, convert, display};
    let inner = Type::Optional(Type::I32.id());
    let outer = Type::Optional(inner.id());
    let absent = convert(Value::default(), Type::None, outer).unwrap();
    let inner_none = convert(Value::default(), inner, outer).unwrap();
    let inner_zero = convert(
        convert(Value::default(), Type::I32, inner).unwrap(),
        inner,
        outer,
    )
    .unwrap();
    assert_eq!(absent.hi, 0);
    assert_ne!(inner_none.hi, 0);
    assert_ne!(inner_none, inner_zero);
    assert_eq!(display(inner_zero, outer).unwrap(), "0");
    assert_eq!(display(inner_none, outer).unwrap(), "None");
}

#[test]
fn optional_strings_compare_contents_and_presence() {
    use adamantium_types::{Type, Value, operation, optional_string};
    let ty = Type::Optional(Type::String.id());
    let a = optional_string(b"hello".to_vec().into_boxed_slice());
    let b = optional_string(b"hello".to_vec().into_boxed_slice());
    let c = optional_string(b"world".to_vec().into_boxed_slice());
    for (left, right, equal) in [
        (a, b, 1),
        (a, c, 0),
        (a, Value::default(), 0),
        (Value::default(), Value::default(), 1),
    ] {
        assert_eq!(
            operation(7, ty, left, right, Value::default()).unwrap().lo,
            equal
        );
        assert_eq!(
            operation(8, ty, left, right, Value::default()).unwrap().lo,
            1 - equal
        );
    }
}

#[test]
fn optional_string_comparison_does_not_use_lossy_display() {
    use adamantium_types::{Type, Value, operation, optional_string};
    let a = optional_string(vec![0xff].into_boxed_slice());
    let b = optional_string(vec![0xfe].into_boxed_slice());
    assert!(operation(7, Type::Optional(Type::String.id()), a, b, Value::default()).is_err());
}
