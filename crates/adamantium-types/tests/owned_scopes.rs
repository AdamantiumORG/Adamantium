//! No collector is called in this process. Verify actual Box deallocation and
//! host destructors, not just removal of roots or successful source execution.
use adamantium_types::{
    Value, enter_owned_scope, leave_owned_scope, live_storage_allocations, managed_object,
    managed_resource, managed_string,
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

struct Tracking;
static TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn enum_payload_ownership_follows_active_variant_layout() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    use adamantium_types::{Type, describe_owned_enum, transfer_owned_typed_value};

    let baseline = live_storage_allocations();
    describe_owned_enum(
        901,
        vec![
            vec![Type::I64],
            vec![Type::List(Type::CHAR_ID), Type::Class(902)],
        ],
    );
    describe_owned_enum(903, vec![vec![Type::Enum(901)]]);
    adamantium_types::describe_owned_class(902, vec![Type::List(Type::CHAR_ID)]);
    let caller = enter_owned_scope();
    let callee = enter_owned_scope();
    let text = managed_string(b"nested".to_vec().into_boxed_slice());
    let record = managed_object(vec![text].into_boxed_slice());
    let payload = managed_object(
        vec![
            managed_string(b"direct".to_vec().into_boxed_slice()),
            Value {
                lo: record as u64,
                hi: 0,
            },
        ]
        .into_boxed_slice(),
    );
    let outer = managed_object(
        vec![Value {
            lo: payload as u64,
            hi: 1,
        }]
        .into_boxed_slice(),
    );
    assert_eq!(live_storage_allocations(), baseline + 5);
    // SAFETY: all arrays and their nested values are fully initialized and live.
    unsafe {
        transfer_owned_typed_value(
            Value {
                lo: outer as u64,
                hi: 0,
            },
            Type::Enum(903),
            caller,
        );
        leave_owned_scope(callee);
        assert_eq!(live_storage_allocations(), baseline + 5);
        leave_owned_scope(caller);
    }
    assert_eq!(live_storage_allocations(), baseline);
}
static POINTERS: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
static FREED: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOCATOR: Tracking = Tracking;
// SAFETY: allocation requests are forwarded unchanged to System; tracking is atomic.
unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        for (i, tracked) in POINTERS.iter().enumerate() {
            if tracked.load(Ordering::Relaxed) == pointer as usize {
                FREED.fetch_or(1 << i, Ordering::Relaxed);
            }
        }
        unsafe { System.dealloc(pointer, layout) };
    }
}
struct Probe(usize, Arc<Mutex<Vec<usize>>>);
impl Drop for Probe {
    fn drop(&mut self) {
        self.1.lock().unwrap().push(self.0);
    }
}

struct HookProbe {
    id: usize,
    log: Arc<Mutex<Vec<usize>>>,
}
unsafe extern "C" fn record_hook(context: usize, value: *const Value) {
    // SAFETY: the test keeps probe and object storage live through dispatch.
    let probe = unsafe { &*(context as *const HookProbe) };
    let object = unsafe { *value };
    assert_ne!(object.lo, 0);
    // Reading fields during dispatch exercises the two-phase cleanup contract.
    let first = unsafe { *(object.lo as *const Value) };
    assert_ne!(first.lo, 0);
    probe.log.lock().unwrap().push(probe.id);
}

#[test]
fn scopes_free_nested_storage_in_reverse_order_without_tracing() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let outer = enter_owned_scope();
    let borrowed = managed_string(b"borrowed".to_vec().into_boxed_slice());
    let baseline = live_storage_allocations();
    let log = Arc::new(Mutex::new(Vec::new()));
    for i in 0..2000 {
        let iteration = enter_owned_scope();
        let bytes = managed_string(b"temporary owned string".to_vec().into_boxed_slice());
        let child = managed_object(vec![bytes, borrowed].into_boxed_slice());
        let parent = managed_object(
            vec![
                Value {
                    lo: child as u64,
                    hi: 2
                };
                4096
            ]
            .into_boxed_slice(),
        );
        for (slot, pointer) in [
            adamantium_types::with_characters(bytes, |text| text.as_ptr() as usize).unwrap(),
            child as usize,
            parent as usize,
        ]
        .into_iter()
        .enumerate()
        {
            POINTERS[slot].store(pointer, Ordering::Relaxed);
        }
        FREED.store(0, Ordering::Relaxed);
        managed_resource(Probe(i * 2, log.clone()));
        let nested = enter_owned_scope();
        managed_resource(Probe(i * 2 + 1, log.clone()));
        // A single exit also unwinds nested/failed-expression allocation scopes.
        assert!(nested > iteration);
        // SAFETY: all iteration allocations are dead; the borrowed string was
        // allocated in the enclosing scope and is never reclaimed here.
        unsafe {
            leave_owned_scope(iteration);
        }
        assert_eq!(FREED.load(Ordering::Relaxed), 7);
        for pointer in &POINTERS {
            pointer.store(0, Ordering::Relaxed);
        }
        assert_eq!(live_storage_allocations(), baseline);
        assert_eq!(
            adamantium_types::display(
                borrowed,
                adamantium_types::Type::List(adamantium_types::Type::CHAR_ID)
            )
            .unwrap(),
            "borrowed"
        );
    }
    let log = log.lock().unwrap();
    assert_eq!(log.len(), 4000);
    for i in 0..2000 {
        assert_eq!(&log[i * 2..i * 2 + 2], &[i * 2 + 1, i * 2]);
    }
    drop(log);
    let hooks = Arc::new(Mutex::new(Vec::new()));
    let child_probe = Box::new(HookProbe {
        id: 1,
        log: hooks.clone(),
    });
    let parent_probe = Box::new(HookProbe {
        id: 2,
        log: hooks.clone(),
    });
    let scope = enter_owned_scope();
    let child = managed_object(vec![Value { lo: 1, hi: 0 }].into_boxed_slice());
    let parent = managed_object(
        vec![Value {
            lo: child as u64,
            hi: 0,
        }]
        .into_boxed_slice(),
    );
    let copy = managed_object(
        vec![Value {
            lo: child as u64,
            hi: 0,
        }]
        .into_boxed_slice(),
    );
    // SAFETY: these callbacks and their probe contexts remain live and cannot
    // escape the test scope. The copy consumes the temporary parent's hook.
    unsafe {
        adamantium_types::register_owned_destructor(
            child as u64,
            record_hook,
            (&*child_probe as *const HookProbe) as usize,
        );
        adamantium_types::register_owned_destructor(
            parent as u64,
            record_hook,
            (&*parent_probe as *const HookProbe) as usize,
        );
        adamantium_types::clone_owned_destructor(parent as u64, copy as u64, true);
        adamantium_types::run_owned_destructor(copy as u64);
        adamantium_types::run_owned_destructor(copy as u64);
        leave_owned_scope(scope);
    }
    assert_eq!(*hooks.lock().unwrap(), vec![2, 1]);
    assert_eq!(live_storage_allocations(), baseline);
    // Replacing a loop-carried scalar List returns backing arrays immediately
    // and removes dead journal entries instead of retaining one per iteration.
    let replacement = enter_owned_scope();
    let ty = adamantium_types::Type::List(adamantium_types::Type::Bool.id());
    for _ in 0..4000 {
        let values = managed_object(vec![Value { lo: 1, hi: 0 }; 1024].into_boxed_slice());
        POINTERS[0].store(values as usize, Ordering::Relaxed);
        FREED.store(0, Ordering::Relaxed);
        // SAFETY: no other value observes this independent scalar array.
        unsafe {
            adamantium_types::release_owned_list(
                Value {
                    lo: values as u64,
                    hi: 1024,
                },
                ty,
            );
        }
        assert_eq!(FREED.load(Ordering::Relaxed), 1);
        POINTERS[0].store(0, Ordering::Relaxed);
        assert_eq!(live_storage_allocations(), baseline);
    }
    // SAFETY: every replacement array was already reclaimed exactly once.
    unsafe {
        leave_owned_scope(replacement);
    }
    // Numeric payloads that equal live heap addresses must not retain those
    // unrelated allocations or postpone their lifecycle callbacks.
    let typed_caller = enter_owned_scope();
    let typed_callee = enter_owned_scope();
    let unrelated = managed_object(vec![Value { lo: 1, hi: 0 }].into_boxed_slice());
    let numbers = Value {
        lo: managed_object(
            vec![Value {
                lo: unrelated as u64,
                hi: 0,
            }]
            .into_boxed_slice(),
        ) as u64,
        hi: 1,
    };
    POINTERS[0].store(unrelated as usize, Ordering::Relaxed);
    POINTERS[1].store(numbers.lo as usize, Ordering::Relaxed);
    FREED.store(0, Ordering::Relaxed);
    let before = hooks.lock().unwrap().len();
    // SAFETY: numbers contains an integer, not a reference; only its own array
    // transfers. The unrelated object remains owned by the callee.
    unsafe {
        adamantium_types::register_owned_destructor(
            unrelated as u64,
            record_hook,
            (&*child_probe as *const HookProbe) as usize,
        );
        adamantium_types::transfer_owned_typed_value(
            numbers,
            adamantium_types::Type::List(adamantium_types::Type::U64.id()),
            typed_caller,
        );
        leave_owned_scope(typed_callee);
        assert_eq!(FREED.load(Ordering::Relaxed), 1);
        assert_eq!(hooks.lock().unwrap().len(), before + 1);
        leave_owned_scope(typed_caller);
    }
    assert_eq!(FREED.load(Ordering::Relaxed), 3);
    for pointer in &POINTERS {
        pointer.store(0, Ordering::Relaxed);
    }
    assert_eq!(live_storage_allocations(), baseline);
    // Typed traversal must also terminate for a cyclic graph supplied by a
    // trusted host, without requiring reference counts or a tracing collector.
    let cycle_caller = enter_owned_scope();
    let cycle_callee = enter_owned_scope();
    let cycle = managed_object(vec![Value::default()].into_boxed_slice());
    adamantium_types::describe_owned_class(
        77,
        vec![adamantium_types::Type::Optional(
            adamantium_types::Type::Class(77).id(),
        )],
    );
    // SAFETY: the unique live array is initialized before publishing the root.
    unsafe {
        *cycle = Value {
            lo: cycle as u64,
            hi: 1,
        };
        adamantium_types::transfer_owned_typed_value(
            Value {
                lo: cycle as u64,
                hi: 0,
            },
            adamantium_types::Type::Class(77),
            cycle_caller,
        );
        leave_owned_scope(cycle_callee);
        assert_eq!(live_storage_allocations(), baseline + 1);
        leave_owned_scope(cycle_caller);
    }
    assert_eq!(live_storage_allocations(), baseline);
    // Repeated caller/callee transfers must free actual backing allocations at
    // the caller boundary, even when the allocator reuses addresses and stale
    // callee journal entries still exist.
    for _ in 0..2000 {
        let caller = enter_owned_scope();
        let rollback_caller = enter_owned_scope();
        let failed_callee = enter_owned_scope();
        let failed_text = managed_string(b"not delivered".to_vec().into_boxed_slice());
        let failed_result = Value {
            lo: managed_object(vec![failed_text, borrowed].into_boxed_slice()) as u64,
            hi: 2,
        };
        POINTERS[0].store(
            adamantium_types::with_characters(failed_text, |text| text.as_ptr() as usize).unwrap(),
            Ordering::Relaxed,
        );
        POINTERS[1].store(failed_result.lo as usize, Ordering::Relaxed);
        FREED.store(0, Ordering::Relaxed);
        // SAFETY: cleanup failed before the caller observed the result; rollback
        // must reclaim only the newly transferred graph, preserving borrowed bytes.
        unsafe {
            let transfer = adamantium_types::transfer_owned_value(failed_result, rollback_caller);
            leave_owned_scope(failed_callee);
            adamantium_types::reclaim_failed_transfer(transfer);
            leave_owned_scope(rollback_caller);
        }
        assert_eq!(FREED.load(Ordering::Relaxed), 3);
        assert_eq!(live_storage_allocations(), baseline);
        for pointer in &POINTERS {
            pointer.store(0, Ordering::Relaxed);
        }
        let callee = enter_owned_scope();
        let text = managed_string(b"transferred payload".to_vec().into_boxed_slice());
        let result = Value {
            lo: managed_object(vec![text, borrowed].into_boxed_slice()) as u64,
            hi: 2,
        };
        POINTERS[0].store(
            adamantium_types::with_characters(text, |text| text.as_ptr() as usize).unwrap(),
            Ordering::Relaxed,
        );
        POINTERS[1].store(result.lo as usize, Ordering::Relaxed);
        FREED.store(0, Ordering::Relaxed);
        // SAFETY: caller outlives the returned graph; no values are accessed
        // after their final owner exits.
        unsafe {
            adamantium_types::promote_owned_value(result, caller);
            leave_owned_scope(callee);
            assert_eq!(FREED.load(Ordering::Relaxed), 0);
            assert_eq!(live_storage_allocations(), baseline + 2);
            leave_owned_scope(caller);
        }
        assert_eq!(FREED.load(Ordering::Relaxed), 3);
        assert_eq!(live_storage_allocations(), baseline);
        for pointer in &POINTERS {
            pointer.store(0, Ordering::Relaxed);
        }
    }
    let callee = enter_owned_scope();
    let text = managed_string(b"returned string".to_vec().into_boxed_slice());
    let optional = adamantium_types::convert(
        text,
        adamantium_types::Type::List(adamantium_types::Type::CHAR_ID),
        adamantium_types::Type::Optional(
            adamantium_types::Type::List(adamantium_types::Type::CHAR_ID).id(),
        ),
    )
    .unwrap();
    let returned = Value {
        lo: managed_object(vec![optional, optional, text, borrowed].into_boxed_slice()) as u64,
        hi: 4,
    };
    POINTERS[0].store(
        adamantium_types::with_characters(text, |text| text.as_ptr() as usize).unwrap(),
        Ordering::Relaxed,
    );
    FREED.store(0, Ordering::Relaxed);
    // SAFETY: the returned graph is live; outer remains active after callee exits.
    unsafe {
        adamantium_types::promote_owned_value(returned, callee - 1);
        adamantium_types::promote_owned_value(returned, callee - 1);
        leave_owned_scope(callee);
    }
    assert_eq!(FREED.load(Ordering::Relaxed), 0);
    assert_eq!(live_storage_allocations(), baseline + 3);
    assert_eq!(
        adamantium_types::display(
            optional,
            adamantium_types::Type::Optional(
                adamantium_types::Type::List(adamantium_types::Type::CHAR_ID).id()
            )
        )
        .unwrap(),
        "returned string"
    );
    // SAFETY: no native value from the outer scope is accessed after this point.
    unsafe {
        leave_owned_scope(outer);
    }
    assert_eq!(live_storage_allocations(), 0);
    assert_eq!(FREED.load(Ordering::Relaxed), 1);
    POINTERS[0].store(0, Ordering::Relaxed);
    assert!(!adamantium_types::optional_collection_due());
}
