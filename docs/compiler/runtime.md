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
- UTF-8 string operations;
- isolated WASI package execution.

Runtime entry points use a stable C ABI. Platform assembly adapters translate
the compiler's internal x86-64 register convention to the Windows or System V
ABI. The Rust runtime does not parse Adamantium source or make language-level
type-inference decisions.

## Values and calls

Every runtime `Value` is 16 bytes and contains two 64-bit words. Scalar values
store their bits directly. Strings store a UTF-8 pointer and byte length.
Objects and Lists store pointers to contiguous `Value` arrays. Optional wide
values use an indirect representation defined by the compiler and runtime
together.

Scalar arithmetic stays allocation-free. String literals borrow immutable data
from the executable. Concatenation allocates one exact-size byte buffer. Object
and List copies allocate one exact-size `Value` buffer and copy it directly.

## Allocation and lifetime policy

Runtime-owned strings, objects, Lists and boxed optional payloads are registered
in managed storage. Generated functions register initialized value frames;
safepoints trace those roots and reclaim unreachable registered allocations.
The collector is nonmoving, follows aggregate and optional payloads, and
recognizes interior object/string pointers. Collection is amortized over new
allocations rather than tracing at every statement.

This is an existing synchronous tracing collector. Build profiles select
`garbage-collector = "normal"` to enable safepoints; the default `"none"`
retains registered backing storage until process exit. Synchronous generated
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
- immutable string inputs are borrowed instead of copied;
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
strings and explicit handles can share worker-owned representations; mutable
object and List graphs are copied at communication boundaries.

Async metadata and source-level types are checked in the production frontend.
Transitive worker-call validation rejects offsets, actor-state access and
unsupported host operations. See [the language API, runnable examples and
implementation limits](../async-runtime.md).
