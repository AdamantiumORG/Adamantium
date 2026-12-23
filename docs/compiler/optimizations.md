# Native optimization pipeline

The production pipeline optimizes `adamantium_ir::typed::Program<Type, Value>`
after semantic analysis and before NASM or portable C11 generation. The default
remains **`-O1`**. `check` performs semantic analysis without optimization.

```text
adamantium build ./project -O0
adamantium build ./project -O2
adamantium build ./project -O3
adamantium build ./project -Os
adamantium run ./project -Oz --count 10000
```

Only one optimization level may be supplied. `-Ofast` is rejected: no profile
relaxes overflow, floating-point, error, bounds-checking or ownership semantics.

See [Build configuration](build-configuration.md) for profiles and backend settings.

## Levels and passes

| Pass or behavior | O0 | O1 | O2 | O3 | Os | Oz |
| --- | --- | --- | --- | --- | --- | --- |
| Structural IR verification | yes | yes | yes | yes | yes | yes |
| Checked constant folding and integer identities | — | yes | yes | yes | yes | yes |
| Constant propagation and branch-environment intersection | — | yes | yes | yes | yes | yes |
| Loop-invariant constant propagation | — | yes | yes | yes | yes | yes |
| Constant branch and unreachable statement removal | — | yes | yes | yes | yes | yes |
| Bounded leaf and stateless statement inlining | — | — | yes | larger budget | — | — |
| Bounded scalar range-loop unrolling | — | — | — | yes | — | — |
| Local scalar value numbering / common subexpression reuse | — | — | yes | yes | yes | yes |
| Scalar copy reuse and backward dead-store elimination | — | — | yes | yes | yes | yes |
| Unused local assignments and unreachable functions | — | — | yes | yes | yes | yes |
| NASM integer comparisons and checked i32 add/subtract/multiply | — | — | yes | yes | yes | yes |
| NASM redundant reload, self-move and fallthrough jump cleanup | — | — | yes | yes | yes | yes |

`-Oz` currently aliases `-Os`; it does not promise additional size reduction.
Both avoid inlining and use the same typed-IR and NASM passes. The portable C
backend forwards `-O0`, `-O1`, `-O2`, `-O3`, or `-Os` to the external compiler;
`-Oz` forwards `-Os` for compatibility with older GCC versions. Size profiles
are heuristics, not a guarantee that every input produces a smaller executable.

## Architecture and extension points

`crates/adamantium-codegen/src/optimizer.rs` owns the pass schedule. The ordered
schedule encodes dependencies: inlining precedes constant propagation, value
numbering precedes dead-store elimination, and function reachability runs last.
Each selected pass runs once. `-O0` selects no optional passes.

The optimizer verifies input and the result of every pass. Verification checks
entry and unique function names, parameter layouts, result/local slots, local
and arithmetic operand types, boolean conditions, address pointee types, loop
transfers, and call-target existence/arity. Package signatures remain the semantic
checker's responsibility. Failures return a diagnostic naming the function and
pass; malformed IR is not sent to code generation. This structural verifier does
not replace semantic analysis or prove all memory and ownership properties.

The adjacent `optimizer/` modules contain shared read-only traversal and effect
analysis, local dataflow, bounded scalar inlining, and verification. To add a
pass, add its implementation, enum case and schedule entry, then add unit and
native differential coverage. Output follows function and statement order;
hash tables are used for lookup rather than output ordering.

The existing structured IR contains mutable slots, branches, loops, matches and
try blocks. These changes preserve that representation. They do **not** add
SSA, phi nodes, a separate CFG, dominators, global value numbering or SCCP.
Branch intersection and structured liveness provide useful optimization without
claiming the stronger analyses of an SSA middle end. The small public MIR/core
IR scaffolds are not substitutes for the production typed-language path.

## Safety boundaries

Constant folding calls the same checked type operations as the runtime. An
operation that reports overflow, division by zero or invalid conversion stays
in the executable. Integer identities preserve evaluation of the remaining
operand. Floating-point identities are not applied: signed zero, NaN and
subnormal encodings must not be interpreted as integer zero/one identities.

O3 also unrolls literal integer ranges of at most four iterations when the body
contains only scalar assignments and prints. It preserves induction initialization,
the final slot value, evaluation order and checked errors. Induction writes,
addresses, calls, allocations, branches and loop transfers exclude a loop. A
32-node expansion limit per loop and 128-node budget per function bound growth.
No iteration with heap effects loses its GC safepoint.

Value numbering caches repeatable integer, enum and boolean scalar expressions
inside straight-line assignment sequences. It invalidates values on operand
or result writes, and stops at calls, memory operations and control-flow
boundaries. It never caches heap reads or floating-point computations. A repeated
checked operation can be reused only after the earlier evaluation succeeded.
Operand and result write versions make invalidation independent of cache size;
there is no full-cache scan per assignment. Obsolete keys can remain until the
next boundary or block end, with storage bounded by the expressions in that
source block. Hashing still visits the expression tree, so this does not bound
the cost of arbitrarily deep expressions.

Truthiness and presence are typed boolean IR tests. Constant scalar/tag checks
fold through the existing constant and branch-elimination pass; effectful
operands remain evaluated once. Neither backend needs a runtime helper or
allocation to perform a check. See [conditional semantics](../language/control-flow.md).

Backward liveness removes overwritten or unused scalar stores. Effectful and
potentially trapping right-hand sides remain executable expressions. Address-taken
locals remain observable. Loops and early loop exits conservatively retain all
potentially carried values. Loop constant propagation excludes written and
addressed locals; unknown calls and indirect effects invalidate loop facts.
This is invariant propagation, not speculative LICM.

The inliner accepts small parameterless, stateless statement bodies, plus scalar
leaf functions with one result assignment and an optional return. Leaf arguments
must be atomic integer/boolean constants or locals. Checked arithmetic remains
in evaluation order. Calls, heap access, conversions, recursion and callee-local
capture are excluded. Static call-site counts bound code growth; these are not
execution profiles. O2 uses a statement limit of four and a leaf expression limit
of eight nodes; O3 doubles those limits and the total static leaf expansion budget.

NASM emits signed/unsigned integer comparisons directly. Checked i32 arithmetic,
including range-loop increments, uses baseline x86 instructions and branches to
the original runtime evaluation path on overflow. Other arithmetic keeps runtime
dispatch. The fast path uses caller-saved registers and does not change frames,
stack alignment, argument conventions, register preservation or GC root stores.
Peephole cleanup removes only immediate matching stack reload pairs; it crosses
no call, label or write. Jump cleanup removes jumps to the immediately next label.

## CPU, memory, LTO and PGO status

`--target-cpu` supports generic or native CPU selection for the C backend.
There is no automatic SIMD/vectorization in the NASM backend. Binaries retain baseline x86-64 compatibility. Existing `--target TRIPLE`
selects a platform through the portable backend; see [targets](../TARGETS.md).
No AVX/SSE-specific target policy is introduced.

GC scans stack roots, and addressable slots and runtime services remain part of
the ABI. General register allocation, spill coalescing, escape-based heap-to-stack
allocation and memory-layout changes require GC/alias/lifetime integration first.
No heap-allocation or bounds-check elimination is claimed here.

The project loader combines modules into one typed program. Reachability and
eligible leaf inlining therefore apply across those loaded modules. There is no
object-file LTO or optimization through opaque external WASM/package calls.
Independent object files do not carry serialized typed IR for a later optimizer.

PGO is unsupported. There is no instrumentation/profile-use pipeline, and no
profile files are accepted or silently ignored. General tail calls, broader loop
transformations, induction analysis and vectorization remain future work; they require
more precise control-flow, error-edge, alias and GC analyses.

## Benchmarks

Build the release compiler, then measure actual executables:

```text
cargo build --locked --release -p adamantium-cli
python3 scripts/benchmark-native.py --iterations 7 --count 10000 --output results.json
python3 scripts/benchmark-native.py --workload integer --workload calls --count 100000 --perf
python3 -m unittest discover -s scripts/tests -p 'test_benchmark_native.py'
cargo test --locked -p adamantium-cli --test optimization -- --ignored
cargo test --locked --release -p adamantium-cli --bin adamantium value_numbering_scaling -- --ignored --nocapture
python3 scripts/benchmark-native.py --workload presence --workload presence-explicit --iterations 7 --count 100000
```

The native suite covers integer and floating-point arithmetic, arrays, strings,
sorting, recursion, calls, loops, allocations, struct access, branches and a
primality workload. Workloads receive identical runtime counts. Every executable
run must match O0's exit status, stdout and stderr (with CRLF normalized). Available
GCC and Clang builds at O2/O3 must also match. Missing C compilers are skipped.

Compilation and execution are timed separately. The runner performs warmups and
multiple measured runs, reporting median/minimum/maximum wall time and executable
size. Linux peak RSS (`/usr/bin/time`) and optional `perf stat` counters run
separately, outside wall-time samples. Missing tools or denied counters produce
null values, not invented measurements or suite failures. Execution has a
120-second timeout. Counts are limited to 1..1000000 to avoid workload overflow.

Timing includes process startup. Increase counts until computation dominates,
use an idle machine, and compare the same machine and toolchain. C uses native
arrays/structs and explicit allocations; Adamantium uses its managed runtime.
Mature C compilers can eliminate fixed-data computations and allocations. These
microbenchmarks are not proof of general language-performance parity.

The existing platform scripts remain available for the single-project CI guard:

```text
bash scripts/benchmark-optimizations.sh ./benchmarks/optimization 20
./scripts/benchmark-optimizations.ps1 ./benchmarks/optimization 20
```

Those scripts retain their existing average-time CSV contract and size guard.
The new native suite supplies median measurements and broader workloads.

## Empty lifecycle hooks

Semantic lowering omits calls to absent or truly empty `__new__` bodies at every
optimization level. Decorator-expanded bodies remain executable. This does not
remove allocation, field initialization/cloning, safepoints or other lifecycle
hooks. The [class construction benchmark](../../benchmarks/class_construction/README.md)
compares the same explicit-empty-hook workload against HEAD on NASM/C11 at
O0/O2 and checks stdout, stderr and exit status on every execution. Small timing
differences are recorded without a general speedup claim.
