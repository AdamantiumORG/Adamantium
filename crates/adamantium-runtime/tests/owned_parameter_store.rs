//! An exclusive argument may be rebound in a shorter native helper scope.
use adamantium_runtime::{ad_owned_enter, ad_owned_leave, ad_owned_list_store};
use adamantium_types::{Type, Value, live_storage_allocations, managed_object};

fn matrix(n: u64) -> Value {
    let row = Value {
        lo: managed_object(vec![Value { lo: n, hi: 0 }; 128].into_boxed_slice()) as u64,
        hi: 128,
    };
    Value {
        lo: managed_object(vec![row].into_boxed_slice()) as u64,
        hi: 1,
    }
}

fn replace_parameter(mut parameter: Value, baseline: usize) {
    let helper = ad_owned_enter();
    for n in 0..20000 {
        let iteration = ad_owned_enter();
        let incoming = matrix(n);
        // SAFETY: the caller retired its exclusive root. Each matrix owns an
        // independent scalar List tree, and the helper marker remains active.
        unsafe {
            ad_owned_list_store(
                helper,
                &mut parameter,
                &incoming,
                Type::List(Type::List(Type::U64.id()).id()).id(),
            );
            ad_owned_leave(iteration);
        }
        assert_eq!(live_storage_allocations(), baseline + 2);
        // SAFETY: both arrays are live under the helper's owner marker.
        unsafe {
            let row = *(parameter.lo as *const Value);
            assert_eq!((*(row.lo as *const Value)).lo, n);
        }
    }
    // SAFETY: no alias observes the helper's final parameter graph afterwards.
    unsafe { ad_owned_leave(helper) };
}

#[test]
fn exclusive_parameter_rebinding_reclaims_ancestor_arrays_and_bounds_live_storage() {
    let baseline = live_storage_allocations();
    let caller = ad_owned_enter();
    let mut source = matrix(42);
    let argument = source;
    // Generated callers clear the dead root after staging the exclusive loan.
    source = Value::default();
    replace_parameter(argument, baseline);
    assert_eq!(live_storage_allocations(), baseline);
    // SAFETY: releasing the retired root is a no-op, even after address reuse.
    unsafe {
        ad_owned_list_store(
            caller,
            &mut source,
            &Value::default(),
            Type::List(Type::List(Type::U64.id()).id()).id(),
        );
        ad_owned_leave(caller);
    }
    assert_eq!(live_storage_allocations(), baseline);
}
