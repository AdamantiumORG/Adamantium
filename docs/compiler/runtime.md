# Runtime architecture

This document defines the runtime used by generated Adamantium programs. It is
the contract between native code generation and `adamantium-runtime`.

## Responsibilities

The compiler owns parsing, type checking, object layout, stack-slot selection,
and control flow. The runtime provides operations that need host services or
would be unsafe to duplicate in generated assembly:

- process startup and command-line argument conversion;
- printing, warnings, panics, and recoverable errors;
- checked arithmetic and explicit conversions;
- object and List storage allocation and copying;
- Unicode scalar and character-list operations;
- isolated WASI package execution.

Runtime entry points use a stable C ABI. Platform assembly adapters translate
the compiler's internal x86-64 register convention to the Windows or System V
ABI. The Rust runtime does not parse Adamantium source or make language-level
type-inference decisions.

## Values and calls

Every runtime `Value` is 16 bytes and contains two 64-bit words. Scalar values
store their bits directly. `char` stores a validated 32-bit scalar payload. `String` resolves to `List[char]` and uses the generic List pointer and element count.
Objects and general Lists store pointers to contiguous `Value` arrays.
`List[char]` specializes storage to a mutable UTF-8 buffer registered as a managed
resource; its `Value.hi` remains the scalar count. This specialization depends
on the resolved element type, never on an alias name. Optional wide values use
an indirect representation shared by the compiler and runtime.

Scalar arithmetic and character comparisons stay allocation-free. String
literals copy validated UTF-8 directly into one buffer. Generic character-list
literals reserve UTF-8 capacity and encode scalars into that buffer. Indexed
reads decode UTF-8, and writes replace exactly one scalar and reset the cached
decoding position. Sequential indexing and iteration use this hint to avoid
repeatedly decoding the entire prefix. Concatenation allocates one combined
buffer. Fresh aggregate temporaries move without an extra clone.
`byte_length` reports UTF-8 size and `grapheme_length` uses Unicode 16.0 extended
grapheme boundaries, without normalization.

## Allocation and lifetime policy

Runtime-owned objects, Lists and boxed optional payloads are registered
in managed storage. Generated functions register initialized value frames;
safepoints trace those roots and reclaim unreachable registered allocations.
The collector is nonmoving, follows aggregate and optional payloads, and
recognizes interior aggregate pointers. Collection is amortized over new
allocations rather than tracing at every statement.

This is an existing synchronous tracing collector. Build profiles select
`garbage-collector = "normal"` explicitly to enable safepoints. The default
`"ownership"` selects the checked allocation-scope path described below; explicit
`"none"` retains registered backing storage until process exit. Synchronous generated
code accesses this heap on the main thread. Async worker
futures use independently owned Rust values and never access it. Collection's
unsafe API requires every live native alias to be reachable from registered roots
and no concurrent access to this heap from other threads. These requirements matter for
embedding and FFI; the implementation does not prove complete memory safety for
arbitrary callers of its unsafe APIs.

`remove` invalidates a source binding and runs its language lifecycle hook. It
does not directly free the underlying allocation; other live roots may retain
it. Scalar operations allocate no managed storage. No manual `free` or allocator
selection interface is exposed. See [build configuration](build-configuration.md)
for collector selection and static allocation-retention diagnostics.

## Error state

Recoverable errors, explicit panics, and package failures use structured
`RuntimeError` values. The runtime stores active `try` depth and the last error
in thread-local state. Successful scalar operations do not allocate error
objects. An unhandled error is rendered once on standard error. A handled error
is converted to an optional string when the matching `try` scope ends.

## Package isolation

Each package call creates a WASI store with explicit limits. Package memory is
limited to 256 MiB, output to 1 MiB, and execution to a fixed fuel budget.
Filesystem access is opt-in. The runtime validates the module before execution
and converts package failures into structured runtime errors.

## Performance rules

Runtime work follows these rules:

- scalar operations and comparisons remain allocation-free;
- character lists use the same copy and ownership rules as other Lists;
- variable-size outputs allocate once at their final size where possible;
- generated code calls runtime functions directly through the platform ABI;
- WASI engine work is isolated from ordinary arithmetic and printing paths;
- optimization changes must preserve runtime-error source lines and behavior.

Compiler output performance is guarded by the optimization benchmark and CI
regression thresholds. Runtime changes require unit tests for behavior and must
not add allocation to scalar fast paths.

## Shutdown

Returning from `main` uses normal platform shutdown. Explicit `exit()` returns
the requested code immediately. In both cases the operating system reclaims
remaining storage. No Adamantium destructor may depend on a runtime heap
sweep; source-level `__remove__` hooks run according to compiler lifecycle
rules before this boundary.

## Async language runtime

`std/async` calls use operation 1000 of the existing Request ABI. Both native
backends embed an immutable serialized typed-IR image. The runtime decodes each
static image once and executes async bodies with resumable Rust futures on the
standard-library worker pool. Scalar operations retain the existing checked
numeric implementation. Managed native arguments are copied synchronously into
owned worker values before scheduling, and responses are copied back only on
the native caller thread.

Opaque Task/Actor/Channel owners are registered in managed storage and traced
through native frames and aggregate roots. Their payloads contain no native
managed pointers. Reclamation releases owners outside the heap lock. Immutable
explicit handles can share worker-owned representations; mutable
object and List graphs are copied at communication boundaries.

Async metadata and source-level types are checked in the production frontend.
Transitive worker-call validation rejects offsets, actor-state access and
unsupported host operations. See [the language API, runnable examples and
implementation limits](../async-runtime.md).

## AOM integration boundary

`Move` transfers a Class/List slot and clears its source; `Release` clears a dead
root. Native storage remains owned by the configured collector, which preserves
reachable nested allocations. With collection disabled, root clearing does not
free native storage. Catch-boundary cleanup clears failed expression temporaries
before constructing the error result. User lifecycle hooks are not automatic.

Shared/exclusive synchronous arguments remain rooted in caller/callee frames.
The async interpreter moves or drops existing owned values for Move/Release;
task capture and channel snapshots remain unchanged. Rust future unwinding
retains its existing cancellation/frame cleanup. The worker path reuses its
existing Arc owners rather than adding an allocator or reference-counting layer.
Ownership mode adds automatic lifecycle dispatch below; full-language GC-free
safety remains unfinished.

## Nontracing allocation scopes

`garbage-collector = "ownership"` uses the existing storage registry with an
allocation journal per active scope. `ad_owned_enter()` returns the previous
scope depth. `ad_owned_leave(marker)` removes and drops allocation owners down
to that depth in reverse allocation order. Drops run outside the registry lock.
Box destruction returns actual bytes to the allocator; clearing a Value root
alone does not. Child scopes do not reclaim borrowed parent allocations.

The generated entry wrapper, functions, loop iterations and try bodies carry
markers. Return/error labels unwind function markers, loop transfers unwind
iteration markers, and catch labels unwind try markers before creating their
error result. `ad_owned_exit()` unwinds remaining scopes and checks that no
native allocation owners remain. It does not call the collector or sweep the
registry. `ad_exit()` retains compatibility shutdown behavior for other modes.

This path requires successful `mature::aom::scopes::validate`.
`ad_owned_layout` registers immutable class field types before user code.
`ad_owned_return_typed` follows exact typed edges into the marker's parent for
branch/catch cleanup. Address-shaped numeric values are excluded. The older
untyped transfer ABI remains available to trusted host callers; generated
ownership code uses typed traversal for lifecycle accuracy. `ad_owned_finish` handles function exits:
it provisionally transfers a successful heap result, cleans the function scope,
and settles the generation-tagged return transaction after destruction. Fresh
fields attached during callbacks join the transaction. Failed private graphs are
reclaimed; graphs published into surviving owners retain their valid ownership.
Borrowed caller allocations never enter the rollback transaction.

`ad_owned_hook` registers a successfully initialized object's compiler thunk.
`ad_owned_clone` transfers temporary obligations or copies independent ones;
`ad_owned_remove` consumes the obligation for explicit removal. Scope cleanup
consumes pending callbacks before invocation, isolates runtime errors, runs the
remaining callbacks, and finally drops backing owners. All ending storage and
scope identities remain live during callbacks. Empty owned classes allocate a
private cell so their obligations cannot collide. Value layout is unchanged.

`ad_owned_list_store` reclaims statically independent scalar List trees, removes
their journal records and transfers replacement arrays into the function scope.
`ad_owned_field_store` applies the same operation at a proven independent local
class field, using the owning object's scope. These are actual allocator frees,
not root clearing. `ad_owned_heap_field_store` handles non-repeated shared or
other heap writes by typed graph transfer; it retains superseded graph owners
for valid aliases. Captured Class binding removal defers the callback. A pending
callback prevents backing reclamation. The dynamic lifecycle queue handles
new fields created by destructors and generation-tagged ordering dependencies;
cycle handling selects cycle members before their downstream children. They add no collector or second ownership registry.

The verifier continues to reject unproved repeated native shared heap writes,
heap offsets and unknown operations. Workers use their existing Arc snapshot
owners for automatic hooks and cancellation-safe synchronous cleanup. See the
[memory model](../MEMORY_SAFETY.md#deterministic-allocation-scopes-default-subset)
for the exact supported contracts and remaining limitations.

Typed containment metadata defers explicit removal of nested class elements.
The native clone ABI receives the declared class field count: zero-field async
snapshots are never read as one-field objects, even though independently owned
empty class identities allocate one private cell. NASM ownership helper calls
use the platform ABI adapters, with regression checks on emitted calls.

Worker lifecycle hooks run in a non-suspending interpreter poll with fairness
checkpoints disabled; async intrinsics are rejected both transitively at compile
time and defensively during cleanup. Callback errors do not skip field release.
A live frame receives cleanup errors; cancellation/final-result teardown reports
unconsumed errors to stderr. Class and List backing owners release children in
reverse order, and overwritten worker values are dropped outside field locks.
Actor failed responses await terminal publication, so cancellation cleanup cannot
still be running when that response reports failure.

`scopes::worker_image` serializes lexical cleanup using existing typed Release
operations. Trailing releases are finally edges in the interpreter and run for
errors, early returns, loop transfers and normal exits. Outside-observed roots
retain their owners using the same scope transfer analysis as native code.
`ad_owned_class_hook` registers native class thunks for worker exports. Both
backends emit this registration and the NASM platform adapters preserve its ABI.
Compatibility images omit automatic hook metadata for explicit normal/none.

When a uniquely owned worker result transfers to another live frame, its cleanup
error destination transfers with it. Root replacement and final-owner release
rebind cleanup errors before dispatch, so a caller's try can catch destructor
failures from values returned by helpers. Aliased objects keep storage alive;
the frame releasing the final owner receives the cleanup error. Without a live
frame (cancelled futures or cached terminal results), the diagnostic sink reports
remaining errors after cleanup.

Scalar offset call results retain the existing raw slot-address ABI; verified
borrowed parameters require no allocation or runtime promotion. A caller's slot
must outlive every reference use. There is no new stable-cell or mutable-borrow
ABI. Mutable scalar List helper parameters use independent backing copies or
proven exclusive argument loans. An exclusive caller root is cleared after
argument staging in NASM and C11, because `ad_owned_list_store` may reclaim that
array when the callee rebinds its parameter. Shared read-only parameter borrows
remain ineligible for eager replacement. General shared native graphs still
need explicit root/alias release relationships; the scope registry and sticky
captures alone cannot establish bounded arbitrary graph replacement.
