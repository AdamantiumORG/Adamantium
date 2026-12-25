# Adamantium memory-safety model

This document defines the memory rules implemented by the current compiler and
runtime. The model intentionally excludes raw pointers and manual allocation.

## Ownership

Every local variable owns its value. Assigning ordinary values creates a value
copy. Class assignments copy their outer runtime storage. List assignments
recursively copy nested Lists and copy class elements according to class value
semantics. Immutable
string data can be shared because Adamantium does not permit mutation of string
storage.

Runtime allocations use the nonmoving tracing collector defined in
[Runtime architecture](compiler/runtime.md). Generated code registers live
value frames and invokes collection at safepoints. `remove` invalidates a
source-level name and runs lifecycle behavior; it does not directly free an
allocation that another root may still reference. Unsafe runtime/embedding APIs
require complete roots and no concurrent heap access during collection. These
requirements are not a guarantee of complete memory safety for arbitrary FFI
callers.

## Aliases

`as_variable` creates another name for the same local storage slot. Aliases are
non-owning references and cannot cross a function boundary. Writes through any
name are visible through every alias.

Removing one name leaves the slot alive while another alias exists. The
`__remove__` hook runs only when the last name for that slot is removed. A
removed name cannot be read, written, removed again, or used to create another
reference. Scalar aliases may be disconnected to create an independent copy.

### Alias identity and synchronization

Each local binding has its own name and points to one storage slot. A normal
variable is a root binding. `source.as_variable` creates an alias whose parent
is the storage node used by `source` at that moment and whose root is that
node's root. An alias chain does not create extra runtime copies while it is
synchronized. Detaching or redirecting the source name later does not silently
retarget aliases that were previously created from it.

The alias API has these guarantees:

* `get_parent()` and `alias_of()` read the current value in the direct parent's
  slot. Calling either method on a root is a compile error.
* `get_root()` reads the current value in the root slot. On a root it reads the
  variable itself.
* `is_alias()` is true for synchronized and temporarily detached aliases. It is
  false for roots and permanently disconnected values.
* `is_synced()` is true only while writes use the same slot as the parent.
* `alias_count()` returns the number of other names currently synchronized to
  the same slot.
* `detach()` and `desync()` copy the current value into private storage while
  retaining the parent relationship. Writes then affect only that alias.
* `change_only(value)` detaches a synchronized alias and assigns `value`. On an
  already detached alias it changes the existing private value.
* `sync()` discards the private value and reconnects to the remembered parent.
* `reattach()` is equivalent to `sync()`. `reattach(target)` redirects the alias
  to `target` and adopts the target's root.
* `disconnect()` copies the current value and permanently removes all parent
  and root relationships. The legacy misspelling `disconect` is deprecated,
  emits warning `W004`, and is retained only for source compatibility.
* `changename(new_name)` is a binding rename rather than an alias operation. It
  moves the binding to an unused identifier and preserves
  the slot, value, type, mutability, parent, root, and synchronization state.

Removing one synchronized name does not remove shared storage. A detached alias
keeps its remembered parent slot alive so it can synchronize again. Removing
the last reachable name ends the source-level lifetime. Redirecting or
reattaching an alias does not mutate either the old or new target.

Synchronization management applies to scalar value aliases. Function, enum,
and class symbol aliases can be removed or redirected to another symbol, but
cannot be detached or disconnected as runtime values. `changename` applies to
value bindings.

## Offsets

An offset is a typed, non-owning reference to a local variable's storage slot.
It is created with `.offset` or `.get_offset()` and read with `.by_offset` or
`.value_by_offset`. Reading creates a value copy and preserves the target type.

Offsets cannot appear in function signatures, class fields, Lists, or printed
output. They therefore cannot leave the stack frame containing their target.
The compiler tracks the target slot and rejects dereferencing it after the last
name for that slot has been removed. Raw numeric addresses are never exposed.

## Objects and lifecycle hooks

Class values use runtime-managed storage that remains valid while reachable
with collection enabled, or until shutdown with collection disabled.
`__new__` runs after field initialization, `__change__` runs after a successful
field write, and `__remove__` runs once when the final name is removed.

The compiler rejects direct field mutation from `__change__` and recursive
removal from `__remove__`. This prevents immediate recursive lifecycle calls.
Lifecycle methods cannot manually free storage or access raw addresses.

## Diagnostics

Memory-safety violations are compile errors with source locations. These
include access through removed names, invalid alias disconnection, escaped or
printed offsets, offsets stored in containers, dereferencing removed targets,
recursive lifecycle operations, and invalid field or method access.

## Automatic ownership management: foundational subset

Ownership decisions require no new source annotations. The semantic AOM pass
builds a control-flow graph and solves backward slot liveness to a fixed point.
It transfers dead-source Class and List values with `Move`, clearing the old
source root. Lists may contain classes or nested Lists. Normal class copies
remain shallow outer-storage copies; List copies retain their existing recursive
copy behavior. The pass does not assume these layouts or copy rules are equal.

Address-taken slots, parameters, alias disconnections, optional-wrapped captures,
method receivers/arguments, and opaque collection operations conservatively pin
storage. Optional wrapping can preserve an aggregate's backing address, so a
dead source name alone does not establish exclusive ownership. Class fields and
returned optional values are included in these escape exclusions. Ordinary
nonoptional class fields remain unsupported by the existing parser; optional
class fields and class elements of Lists retain their existing semantics.

NASM and C11 infer shared access for direct variable arguments to proven
read-only functions. Returning a parameter slot directly, wrapping aggregate
storage in an optional, unknown calls, methods, lifecycle effects and opaque
operations exclude this optimization. Summaries propagate through proven
read-only callees; recursive cycles stay conservative.

Exclusive call access is inferred for direct Class/List arguments of a
whole-statement call when the original value is dead on all successor paths.
The callee may mutate aggregate storage but cannot call unknown operations,
invoke mutation hooks, remove values, take addresses, or retain aggregate
storage through optional wrapping. Argument evaluation must be atomic, the
source must not be pinned or a parameter, and no second argument may use the
same resolved storage slot. Overlapping aliases or shared/mutable uses retain
ordinary independent parameter copies. They remain valid value-copy programs;
inference does not reject them or expose mutable writes to a live caller value.

`Release` clears dead local Class/List roots after their last uses, including
branch, loop and early-return paths modeled by the CFG. NASM/C11 retain the
existing collector, which follows shared nested values and owns reclamation;
worker interpretation drops the existing owned value. In compatibility modes
these releases do not add automatic source-level hooks. Ownership mode extends
last-owner worker release with automatic lifecycle dispatch, described below.
Normal/error function exits unregister their existing root frames; worker frame
unwinding and cancellation drop owned values. Catch boundaries clear temporary
roots skipped by error jumps, including partially constructed temporaries,
without clearing enclosing expression roots or surviving locals.

Forward CFG analysis unions possible offset origins and removals at branches
and loop backedges. Dereferencing a possibly removed target produces a diagnostic
at the use and labels the target declaration. Existing restrictions still reject
offsets in signatures, objects, Lists, and async payloads. There are no general
escaping reference, global variable, or closure lifetime facilities added here.

Full exceptional CFG edges are not implemented: functions containing `try`
retain ordinary copies/roots, and the new offset join analysis defers to the
existing checks there. Cleanup of surviving catch-local values can therefore
wait for overwrite or frame exit. Shared and exclusive native access does not
cross async boundaries. Task arguments and channel messages retain owned
snapshots; task-local Move/Release instructions run in the worker interpreter.

The foundational Move/Release pass alone is not complete AOM. The default
ownership runtime adds synchronous lifecycle destruction and deterministic
allocation scopes below; general escaping-reference analysis and complete async
lifecycle proofs remain unfinished. In compatibility mode `none`, native backing storage is still
retained until shutdown despite root releases. Full-language GC-free cleanup
and memory safety without GC are not established.

## Deterministic allocation scopes (default subset)

Omitting `garbage-collector` selects `"ownership"`, the checked GC-free subset.
An explicit `"ownership"` setting has the same behavior. Traditional tracing GC
requires `garbage-collector = "normal"`; explicit `"none"` still retains backing
storage until shutdown. These settings are never reinterpreted, and unsupported
ownership patterns fail compilation without a GC fallback. Phase 3 remains
unfinished; the default is not a full-language memory-safety guarantee.

The compiler checks typed storage identities before generation. Heap-valued
returns (Classes, Lists, strings, optional payloads and async handles) transfer
reachable backing owners to the caller before function cleanup. A class result
must be initialized on every returning path. Methods and declared `__new__` and
`__change__` hooks use the same checked call rules as ordinary functions.
Allocating loop conditions have their own temporary allocation scope.

Automatic `__remove__` dispatch is implemented for synchronous owned class
allocations. Typed class metadata identifies the hook without source syntax
changes. Registration happens after successful construction, so a partially
initialized parent does not run its hook, while initialized nested values still
receive cleanup. Empty classes receive distinct backing storage in ownership
mode. Existing `normal` and `none` behavior is unchanged.

Scopes cover functions, loop iterations, conditional/match bodies and try bodies.
Cleanup has two phases: run pending callbacks with all ending backing storage
still live, then drop backing owners outside the registry lock. Inner scopes run
first; within a scope destruction follows reverse allocation generation subject to
parent-before-field dependencies. Cycles use deterministic generation order
within the actual cycle; descendants still wait for their parents. Ending
scopes remain active during callbacks, so a helper called by a destructor cannot
promote borrowed ancestor storage into a shorter callback frame.

Each allocation has one pending lifecycle obligation. Dispatch consumes it before
calling user code. Explicit removal and permitted direct hook-method calls
consume the same obligation, including reentrant/repeated dispatch. Rvalue copies
transfer it to the materialized object; independent lvalue copies receive their
own obligation. Nested List copies propagate this distinction. Borrowed objects
receive no new obligation. The optimizer retains hook functions and observable
cleanup boundaries, including constant branches. This establishes callback order
at allocation-region boundaries, not arbitrary last-use destruction.

Destructor errors are isolated from an existing error. Remaining callbacks and
backing frees still run. If cleanup also fails during unwinding, the original
error stays primary and cleanup details are appended. A caught cleanup failure
becomes the try error result; an uncaught cleanup failure produces exit status 2.
Rust resource Drop implementations must still obey the non-panicking host contract.

Heap returns provisionally transfer reachable backing owners to the caller.
Fields attached during cleanup join the same provisional graph. If cleanup
fails, a private graph is rolled back and destroyed. A graph published into a
surviving owner retains that ownership instead of invalidating the published
reference. Publishing an already destroyed object into a longer-lived object
is rejected before modifying the destination. A pre-existing
error skips return transfer entirely. Borrowed caller storage is never included
in rollback. Outer heap slots
at try and branch exits transfer before reclamation. The implicit function
result counts as an outside observation. Generation-tagged records prevent stale
records and reused addresses from causing duplicate frees. Compiler-emitted
transfers use exact slot types and registered class field layouts. Numeric values
are never interpreted as addresses, so address-shaped scalars cannot retain
unrelated objects or delay their hooks. Traversal follows the transferred graph
only, including optional boxes and interior string views;
there is no root scan, tracing collection, or added reference-counting system.

Scalar and recursively nested scalar Lists can also survive loop iterations.
`replaceable_lists` excludes parameters, offset targets, optional captures,
alias disconnections and opaque effects. Their arrays are independent under the
existing deep List-copy semantics. Replacement reclaims the old arrays using the
exact element type, removes their journal records, and retains the new tree in
the function scope. This handles nested loops, break/continue, early returns and
caught failures without retaining every historical array.

Scalar List fields can be replaced when their object is a fresh independent local
class root. Copying, passing or capturing that object excludes replacement, since
ordinary class copies may share field arrays. A write reclaims the old independent
List tree and transfers the incoming tree to the object's allocation scope. Failed
RHS evaluation leaves the old field intact. Other Class, string, List and optional fields use a typed write barrier in
non-repeated synchronous code. Incoming graphs transfer into the object's scope;
old graphs retain their owners so existing aliases remain valid. Such old values
are reclaimed at their allocation-scope boundary, rather than speculatively at
replacement. Shared writes in loops or in functions called from loops remain
rejected unless the independence proof permits immediate reclamation. The call
graph includes methods and implicit removal hooks; async graphs remain guarded.
Heap fields can therefore extend Class references beyond a nested try/branch
scope without dangling. Binding removal defers a captured Class's callback until
its owner finishes. Permitted private hook-method calls use the exactly-once
registry; direct named calls to internal hook symbols are rejected. Container-owned
children also defer explicit removal until owner cleanup. Borrowed native results
are excluded from temporary obligation donation.

| Operation | Effect |
| --- | --- |
| `Move` | Transfers a slot value and clears its source. |
| General `Release` | Clears a root; reclamation remains at its allocation-scope boundary. |
| Independent List replacement/release | Returns superseded arrays to the allocator and removes their owner records. |
| Scope destruction | Runs pending language hooks, then drops unique backing owners. |
| Box destruction | Returns backing bytes to the allocator. |

Field writes record generation-tagged parent-before-child ordering. A late field
allocation is destroyed after its parent's callback even if its generation is
newer. Newly created fields during removal join the pending cleanup queue.
Cyclic fields use generation order within an actual cycle, while downstream
children still wait for their parents. All backing storage remains live until
the queue drains, including after errors.

Remaining native unsupported cases include general loop-carried shared heap
graphs, repeated shared heap List-element replacement without an independence
proof, heap/escaping offsets, opaque collections and package calls.
Scalar offsets retain the native stack-slot representation. Ordinary synchronous
functions can accept `offset[int]` (or another scalar type) and return references
borrowed from their reference parameters. A fixed-point interprocedural summary
maps every returned reference to its possible argument origins, including mutual
recursion. CFG joins preserve all possible targets; using a possibly removed
target or returning a callee's local/value-parameter slot is rejected. Result
references must be initialized on every returning path. These signature checks
also apply in `normal` and `none` mode: neither can make a callee stack slot live
after return. Offsets provide read access; this adds no mutable-reference ABI.
Caller writes remain visible through a surviving offset, as for local offsets.
Owned containers, reference contracts across exceptional control flow and async
boundaries remain rejected. No stack slot is heap-promoted by this analysis.
Heap-stable escaping reference cells, globals and closures remain unimplemented.

Mutable scalar List parameters can participate in independent replacement when
indexed mutation excludes shared read-only borrowing. Every native caller then
supplies the existing deep value copy or a proven exclusive dead-argument loan.
Both emitters clear an exclusively loaned caller root after staging the argument,
so helper rebinding cannot leave a later root release pointing to freed storage.
Read-only parameter rebinding alone does not establish independence. Aliases,
offset targets, optional captures and iteration loans still exclude reclamation.
Repeated-context checks include recursive call cycles and their transitive
callees, even in the absence of a syntactic loop. A recursive constructor may
write its own fresh receiver outside loops; it may not use this exception for
shared descendants or a rebound receiver. Named constructor calls cannot bypass
fresh construction. Implicit removal dependencies alone do not constitute
recursive invocation. These rules do not provide
bounded reclamation of arbitrary shared native graphs.

Input, RNG and isolated async boundaries keep explicit audited contracts. Worker
values own Rust snapshots and do not reference the native heap. Native shutdown
stops workers before reclaiming native handles. Worker objects now carry an
exactly-once removal obligation on their existing Arc owner. Last-owner cleanup
runs the typed hook synchronously before releasing nested fields; cancellation
cannot interrupt this poll. Partially initialized parents remain disarmed.
Compiler-emitted region Release suffixes run on normal, error and control-transfer
exits before a try result is constructed. Cleanup failures propagate into a live
language frame; failures after cancellation or final task-result teardown are
reported to stderr after cleanup, without changing an already terminal task.
Removal hooks and their transitive helpers cannot invoke async operations.
Native exports register the compiler's native class thunk, transferring the
exported snapshot's obligation; workers never call native code on worker storage.
Full-language GC-free safety is not established.

Ownership remains the default. Unsupported cases never silently fall back to GC
or add clones to evade verification. Explicit `normal` and `none` retain their
existing compatibility behavior.

The implementation relies on the verifier, generated control-flow cleanup,
unique registry owners and the existing unsafe runtime contracts. Host callers
must not use a scope's native values after it ends, access its heap concurrently,
or let resource destructors panic or leave new native allocations unscoped.
Allocator instrumentation, destructor counters and native integration tests are
regressions for these contracts, not a proof of memory safety for the full
language or arbitrary FFI.

Eager List reclamation excludes active iterator collection roots and bases that
can be replaced while their index or indexed-assignment value is evaluated.
Iteration over an independently copied List remains supported. These restrictions
preserve saved native pointers without adding clones to bypass lifetime checks.

Annotated worker bodies have a distinct verified storage contract: all mutable
aggregates are existing Rust-owned snapshots, and task/message boundaries deeply
copy them. Their field and List-element updates can repeat with old aliases
remaining valid; replacing a value drops its Arc owner immediately. Old graphs
are freed when their last owner disappears. Worker class graphs must remain
nonrecursive, as enforced by worker validation. Ordinary helpers retain the
native restrictions because they can also run outside the interpreter. Native
non-repeated heap List-element stores use the existing typed field-store barrier.
Repeated scalar nested-List element stores use immediate array reclamation when
the entire base tree is proven independent, including iterator/index loans.
This does not establish bounded native reclamation for arbitrary shared graphs.

Ownership mode also rejects type graphs in which a class payload can retain its
own channel queue or task result through a shared async handle. Those handles
are deliberately shared rather than deep-copied, and the current snapshot
contract cannot reclaim a closed ownership cycle through them. Primitive-payload
channels and existing native region-owned class cycles remain supported. Hooks
must terminate, as with synchronous destructors; cancellation does not interrupt
a nonterminating hook.
