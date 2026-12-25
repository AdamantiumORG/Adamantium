//! The generated Move/Release operations clear roots using Value::default().
//! Exercise their collector contract in an isolated test process.
use adamantium_runtime::{ad_gc_collect, ad_gc_enter, ad_gc_leave};
use adamantium_types::{Value, managed_object, managed_resource};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Probe(Arc<AtomicUsize>);
impl Drop for Probe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn collect() {
    for _ in 0..256 {
        managed_resource(0u32);
    }
    // SAFETY: this test is the only native heap user; every live value is in
    // the registered frame, and the collector runs on the same thread.
    unsafe {
        ad_gc_collect();
    }
}

#[test]
fn releasing_nested_roots_destroys_once_after_the_last_reference() {
    let destroyed = Arc::new(AtomicUsize::new(0));
    let resource = managed_resource(Probe(destroyed.clone()));
    let child = Value {
        lo: managed_object(vec![resource].into_boxed_slice()) as u64,
        hi: 1,
    };
    let parent = Value {
        lo: managed_object(vec![child, child].into_boxed_slice()) as u64,
        hi: 2,
    };
    let mut roots = [parent, child];
    // SAFETY: this initialized array remains live and at a stable address until
    // ad_gc_leave. Its cells may be cleared just like generated stack slots.
    unsafe {
        ad_gc_enter(roots.as_ptr(), roots.len());
    }
    collect();
    assert_eq!(destroyed.load(Ordering::SeqCst), 0);
    roots[0] = Value::default();
    std::hint::black_box(&roots);
    collect();
    assert_eq!(destroyed.load(Ordering::SeqCst), 0);
    roots[1] = Value::default();
    std::hint::black_box(&roots);
    collect();
    assert_eq!(destroyed.load(Ordering::SeqCst), 1);
    collect();
    assert_eq!(destroyed.load(Ordering::SeqCst), 1);
    ad_gc_leave();
}
