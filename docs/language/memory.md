# Memory and aliases

Normal assignments copy values. Scalar aliases created with `.as_variable` share changes until disconnected.

Use `alias.detach()` or `alias.desync()` for a temporary private copy,
`alias.sync()` to reconnect to its remembered parent, and
`alias.reattach(other)` to redirect it. `alias.change_only(value)` changes only
the alias. `alias.disconnect()` makes the copy permanently independent.

Aliases expose `get_parent()`, `get_root()`, `alias_of()`, `is_alias()`,
`is_synced()`, and `alias_count()`. A binding can be renamed without moving its
storage with `old_name.changename(new_name)`. The complete guarantees are in
[Memory safety](../MEMORY_SAFETY.md#alias-identity-and-synchronization).

Ownership mode supports verified scalar offsets, including synchronous borrowed
parameters and results. Heap offsets and returning a local stack slot remain
unsupported. An offset stores the address of another variable:

```adamantium
var source=10;
var address=source.offset;
var current=address.by_offset;
```

An ordinary helper may return its caller's reference without copying storage:

```adamantium
fun identity(pointer:offset[int]) result:offset[int] {
    result=pointer;
}
fun main() {
    var source=10;
    var address=identity(source.offset);
    source=11;
    assert(address.by_offset==11);
}
```

Every possible target must survive its uses. Returning a reference to a local,
storing offsets in containers, or passing offsets across async boundaries is
rejected. Reference-call contracts involving `try` remain unsupported. This
support retains caller stack storage; it does not introduce heap-stable cells or
mutable-reference syntax.

The compiler tracks the offset's source type and rejects known dangling offsets, removed origins, and offsets that escape their valid lifetime. See [Memory safety](../MEMORY_SAFETY.md) for the current model.

Class construction without `__new__` retains the ordinary allocation, field
copying and GC-root rules. Omitting the hook does not enable stack allocation
or change aliases, `__change__`, or `__remove__`. Guarded matches evaluate the
matched value once into an ordinary typed slot; that slot follows the same
root/liveness rules as other temporaries.

The compiler automatically elides Class/List copies when control-flow and
escape analysis prove the original storage cannot be observed. It infers shared
access to proven read-only functions and exclusive access to selected mutating
calls whose source value is dead. Live caller values and conflicting argument
aliases keep ordinary value-copy semantics. No borrow or lifetime syntax is added.

General root releases let the selected mode reclaim storage according to its
allocation contract. Class removal hooks belong to allocation cleanup, rather
than an arbitrary root clear. Proven independent scalar List releases can return
their arrays immediately. See
[implemented scope and limitations](../MEMORY_SAFETY.md#automatic-ownership-management-foundational-subset).

The default `ownership` memory mode supports deterministic
reclamation for verified scope-local Classes, Lists, strings and optional
payloads. Function, loop-iteration and try exits destroy their backing allocations
in reverse allocation order subject to parent-before-field dependencies,
including failed expressions and early returns. Heap results transfer to the caller, and outer heap assignments in try
bodies transfer before catch cleanup. Borrowed ancestor storage remains alive. Synchronous class `__remove__` runs automatically at allocation-scope cleanup;
explicit removal consumes the same exactly-once obligation. Independent scalar
List trees support loop-carried replacement and writes to fresh unshared local
class fields. Non-repeated synchronous writes of other heap fields transfer their graphs
into the destination object's lifetime and preserve valid aliases. Unproved
native repeated/shared writes without an independence proof, other native
loop-carried graphs, heap offsets and unverified native calls remain rejected.
Non-repeated heap List-element writes and repeated independent nested scalar
List-element replacement are supported. Async boundaries preserve
existing isolated snapshots. Existing `none` and `normal` modes remain.
See [allocation scopes](../MEMORY_SAFETY.md#deterministic-allocation-scopes-default-subset)
for the exact guarantees and exclusions; full GC-free AOM is not established.

Omitting the setting selects ownership in every profile. Explicit
`garbage-collector="normal"` opts into tracing GC; explicit `"none"` retains its
existing no-GC retention semantics. Unsupported ownership patterns are errors,
not requests to fall back to GC or silently clone more values.

Destruction runs in reverse allocation order within ending scopes, subject to
parent-before-field dependencies, with nested scope cleanup first. Callbacks run before backing storage is freed. Failed
construction skips the parent's removal hook while cleaning initialized nested
values. Destructor errors do not skip remaining cleanup. Worker lifecycle hooks run synchronously during completion, errors and
cancellation. Hooks cannot invoke async operations, including through helpers.

Class references stored in optional heap fields can survive nested scopes when
the containing owner outlives them. Removing a captured binding defers its
callback until the owning allocation can be reclaimed. Permitted private removal-hook method calls use the same exactly-once registry;
direct calls to internal hook function symbols are rejected. Late-created fields and destructor-created values
participate in parent-before-field cleanup; circular references use deterministic
ordering inside the cycle while keeping storage live throughout callbacks.

List iteration retains a collection pointer. Ownership mode rejects replacement
of that collection during iteration unless an independent value is used for the
iteration. Indexed reads and writes can evaluate expressions that replace their
base List; those bases retain their old storage until region cleanup, rather
than using eager reclamation.

Return transfer is transactional during cleanup. Fresh fields attached by a
removal hook join the returned graph. If cleanup fails, a private return graph is
reclaimed; graphs published into a surviving owner retain that owner's lifetime.
Publishing an already destroyed object into a longer-lived object is rejected.
Container-owned and captured class values defer explicit removal until owner
cleanup, keeping their aliases valid. Native calls that return borrowed elements
(such as random selection) cannot donate the source's removal obligation.

Worker snapshots support repeated shared field and List-element updates. Existing
aliases retain the replaced values until their last owner disappears. This
contract applies to annotated worker bodies; ordinary helpers keep native checks.
Native general repeated shared updates still need an alias-aware reclamation
proof. Workers reject recursive class graphs and offsets; general escaping raw
stack references remain unsupported. Cancellation cleanup errors are reported
after cleanup without replacing the terminal Cancelled state.
