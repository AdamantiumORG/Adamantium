//! Isolated process: allocation counts prove actual scope retirement without GC.
use adamantium_types::{
    Type, Value, character_list, convert, display, enter_owned_scope, leave_owned_scope,
    live_storage_allocations, managed_object, release_owned_list, transfer_owned_typed_value,
};

#[test]
fn utf8_lists_transfer_and_release_nested_storage_without_a_collector() {
    let outer = enter_owned_scope();
    let baseline = live_storage_allocations();
    let text_type = Type::List(Type::CHAR_ID);
    let optional_type = Type::Optional(text_type.id());
    let list_type = Type::List(optional_type.id());
    for _ in 0..1000 {
        let caller = enter_owned_scope();
        let callee = enter_owned_scope();
        let text = character_list("Caffè🔥".to_owned());
        let optional = convert(text, text_type, optional_type).unwrap();
        let result = Value {
            lo: managed_object(vec![optional].into_boxed_slice()) as u64,
            hi: 1,
        };
        // SAFETY: the live result graph moves into its caller, then dies at caller exit.
        unsafe {
            transfer_owned_typed_value(result, list_type, caller);
            leave_owned_scope(callee);
        }
        assert_eq!(display(result, list_type).unwrap(), "[Caffè🔥]");
        assert_eq!(live_storage_allocations(), baseline + 3);
        // SAFETY: there are no uses of result or its aliases after this boundary.
        unsafe { leave_owned_scope(caller) };
        assert_eq!(live_storage_allocations(), baseline);
    }
    let texts = [
        character_list("one".to_owned()),
        character_list("🔥".to_owned()),
    ];
    let nested = Value {
        lo: managed_object(Box::new(texts)) as u64,
        hi: 2,
    };
    // SAFETY: this independent List tree has no remaining aliases or outstanding loans.
    unsafe { release_owned_list(nested, Type::List(text_type.id())) };
    assert_eq!(live_storage_allocations(), baseline);
    // SAFETY: the retired List journal entries cannot free storage a second time.
    unsafe { leave_owned_scope(outer) };
    assert_eq!(live_storage_allocations(), baseline);
}
