//! Verify the exact store ABI used by both native emitters without a collector.
use adamantium_runtime::{ad_owned_enter, ad_owned_field_store, ad_owned_leave};
use adamantium_types::{Type, Value, live_storage_allocations, managed_object};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
struct Tracking;
static RETIRED: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOCATOR: Tracking = Tracking;
// SAFETY: requests are forwarded unchanged; tracking uses atomics only.
unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // Consume this allocation identity before the allocator can reuse its
        // address for registry metadata during the same store.
        if RETIRED
            .compare_exchange(pointer as usize, 0, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe {
            System.dealloc(pointer, layout);
        }
    }
}
fn row(n: u64) -> Value {
    Value {
        lo: managed_object(vec![Value { lo: n, hi: 0 }; 1024].into_boxed_slice()) as u64,
        hi: 1024,
    }
}
#[test]
fn repeated_element_replacement_frees_each_old_array_and_keeps_a_bounded_live_set() {
    let baseline = live_storage_allocations();
    let owner = ad_owned_enter();
    let mut previous = row(0);
    let matrix = managed_object(vec![previous].into_boxed_slice());
    for i in 1..=20000 {
        let iteration = ad_owned_enter();
        let incoming = row(i);
        RETIRED.store(previous.lo as usize, Ordering::Relaxed);
        let before = FREES.load(Ordering::Relaxed);
        // SAFETY: matrix is live, index zero exists, its scalar List element has
        // no aliases. The incoming array is transferred before ending iteration.
        unsafe {
            ad_owned_field_store(matrix, 0, &incoming, Type::List(Type::U64.id()).id());
        }
        assert_eq!(FREES.load(Ordering::Relaxed), before + 1);
        RETIRED.store(0, Ordering::Relaxed);
        // SAFETY: the stored array has been promoted into the matrix owner.
        unsafe {
            ad_owned_leave(iteration);
        }
        assert_eq!(live_storage_allocations(), baseline + 2);
        assert_eq!(unsafe { (*matrix).lo }, incoming.lo);
        previous = incoming;
    }
    // SAFETY: every remaining array belongs to this ending owner scope.
    unsafe {
        ad_owned_leave(owner);
    }
    assert_eq!(live_storage_allocations(), baseline);
}
