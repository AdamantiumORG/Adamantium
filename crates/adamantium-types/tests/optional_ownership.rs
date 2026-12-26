use adamantium_types::{Type, Value, clear_optional_storage, collect_optional_storage, convert};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct TrackingAllocator;
static POINTERS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static FREED: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        for (index, tracked) in POINTERS.iter().enumerate() {
            if tracked.load(Ordering::Relaxed) == pointer as usize {
                FREED.fetch_or(1 << index, Ordering::Relaxed);
            }
        }
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[test]
fn collection_reclaims_dead_payloads_and_preserves_reachable_aliases() {
    // This integration test has its own process; cleanup cannot invalidate
    // values held by other tests. Payloads borrow no heap storage of their own.
    for (index, ty) in [
        Type::List(Type::CHAR_ID),
        Type::F128,
        Type::Class(0),
        Type::List(Type::I32.id()),
    ]
    .into_iter()
    .enumerate()
    {
        let optional = convert(Value::default(), ty, Type::Optional(ty.id())).unwrap();
        POINTERS[index].store(optional.lo as usize, Ordering::Relaxed);
        assert_eq!(unsafe { *(optional.lo as *const Value) }, Value::default());
    }
    // Keep the first payload alive, reclaim the other three during execution.
    let live = Value {
        lo: POINTERS[0].load(Ordering::Relaxed) as u64,
        hi: 2,
    };
    unsafe { collect_optional_storage(&[live]) };
    assert_eq!(FREED.load(Ordering::Relaxed), 14);
    assert_eq!(unsafe { *(live.lo as *const Value) }, Value::default());
    unsafe { clear_optional_storage() };
    assert_eq!(FREED.load(Ordering::Relaxed), 15);
    for tracked in &POINTERS {
        tracked.store(0, Ordering::Relaxed);
    }
    let nested = std::thread::spawn(|| {
        let inner = adamantium_types::optional_string(b"hello".to_vec().into_boxed_slice());
        let ty = Type::Optional(Type::List(Type::CHAR_ID).id());
        convert(inner, ty, Type::Optional(ty.id())).unwrap()
    })
    .join()
    .unwrap();
    let fields = adamantium_types::managed_object(vec![nested, nested].into_boxed_slice());
    let root = Value {
        lo: fields as u64,
        hi: 2,
    };
    for _ in 0..1000 {
        convert(
            Value::default(),
            Type::F128,
            Type::Optional(Type::F128.id()),
        )
        .unwrap();
    }
    unsafe { collect_optional_storage(&[root]) };
    let outer_ty = Type::Optional(Type::Optional(Type::List(Type::CHAR_ID).id()).id());
    assert_eq!(
        adamantium_types::display(unsafe { *fields }, outer_ty).unwrap(),
        "hello"
    );
    assert_eq!(unsafe { *fields }, unsafe { *fields.add(1) });
    let inner = unsafe { *(nested.lo as *const Value) };
    let string = unsafe { *(inner.lo as *const Value) };
    let alias = string;
    unsafe { collect_optional_storage(&[alias]) };
    assert_eq!(
        adamantium_types::display(alias, Type::List(Type::CHAR_ID)).unwrap(),
        "hello"
    );
    unsafe { clear_optional_storage() };
    // Repeated temporary conversions release their payload on every collection.
    assert!(!adamantium_types::optional_collection_due());
    for _ in 0..255 {
        adamantium_types::managed_string(b"temporary".to_vec().into_boxed_slice());
    }
    assert!(!adamantium_types::optional_collection_due());
    adamantium_types::managed_object(vec![Value::default()].into_boxed_slice());
    assert!(adamantium_types::optional_collection_due());
    // SAFETY: all temporary allocations are dead, with no concurrent access.
    unsafe { collect_optional_storage(&[]) };
    assert!(!adamantium_types::optional_collection_due());
    for _ in 0..256 {
        adamantium_types::managed_resource(42u32);
    }
    assert!(adamantium_types::optional_collection_due());
    // SAFETY: no live managed values or worker threads remain.
    unsafe { clear_optional_storage() };
    assert!(!adamantium_types::optional_collection_due());
    for _ in 0..1000 {
        FREED.store(0, Ordering::Relaxed);
        let value = convert(
            Value::default(),
            Type::F128,
            Type::Optional(Type::F128.id()),
        )
        .unwrap();
        POINTERS[0].store(value.lo as usize, Ordering::Relaxed);
        unsafe { collect_optional_storage(&[]) };
        assert_eq!(FREED.load(Ordering::Relaxed) & 1, 1);
        POINTERS[0].store(0, Ordering::Relaxed);
    }
}
