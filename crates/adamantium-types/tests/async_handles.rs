//! Opaque async handles are traced through native aggregate roots and freed
//! without retaining raw aliases to the collector's heap on worker threads.
use adamantium_types::{
    Value, collect_optional_storage, managed_object, managed_resource, resource,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
struct Resource(Arc<AtomicUsize>);
impl Drop for Resource {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
#[test]
fn resources_remain_live_through_list_roots_and_are_reclaimed_afterwards() {
    let drops = Arc::new(AtomicUsize::new(0));
    let handles = (0..1000)
        .map(|_| managed_resource(Arc::new(Resource(drops.clone()))))
        .collect::<Vec<_>>();
    let object = Value {
        lo: managed_object(handles.clone().into_boxed_slice()) as u64,
        hi: handles.len() as u64,
    };
    // SAFETY: this test is the sole heap user; every live resource is rooted.
    unsafe {
        collect_optional_storage(&[object]);
    }
    for handle in &handles {
        assert!(resource::<Arc<Resource>>(*handle).is_some());
    }
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    // SAFETY: no native Value pointer is dereferenced after collecting its root.
    unsafe {
        collect_optional_storage(&[]);
    }
    assert_eq!(drops.load(Ordering::SeqCst), 1000);
    for handle in handles {
        assert!(resource::<Arc<Resource>>(handle).is_none());
    }
}

#[test]
fn async_types_have_distinct_recursive_runtime_ids() {
    use adamantium_types::Type;
    for ty in [
        Type::Task(Type::I32.id()),
        Type::Task(Type::List(Type::CHAR_ID).id()),
        Type::Actor(0),
        Type::Actor(15),
        Type::Channel(Type::I32.id()),
        Type::Channel(Type::List(Type::CHAR_ID).id()),
        Type::Channel(Type::List(Type::I32.id()).id()),
        Type::Optional(Type::Task(Type::I32.id()).id()),
    ] {
        assert_eq!(Type::from_id(ty.id()), Some(ty));
        assert!(
            ![
                Type::I32.id(),
                Type::List(Type::CHAR_ID).id(),
                Type::None.id()
            ]
            .contains(&ty.id())
        );
    }
}
