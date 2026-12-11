# Compiler enhancement report — 2026-12-06

## Result and scope

This change implements measured value-numbering improvements and conditional
truthiness/presence through the production compiler. It does **not** complete the
entire requested compiler/ecosystem portfolio. Existing functionality is reused;
unsupported work and prerequisites are recorded below rather than represented
by switches, stubs or disconnected implementations.

Baseline: `21e146ea83c65532314f49f313141e755bfbaff8`, initially clean. No commit or
push was performed. The missing why-review skill/shared protocols were replaced
by source review, baseline measurements, semantic oracle tests, native
differential tests, manual mutations and independent static review, with the
user's explicit authorization. The missing skill was not executed.

## Repository architecture discovered

The initial inventory covered 350 visible repository files, including 23 Cargo
workspace crates, language cases, examples, benchmarks, scripts, distributions,
CI, package documentation and fuzz targets. Source review concentrated on the
production paths and changed-code dependencies; this is not an exhaustive audit
of every source line or external dependency.

* Production orchestration is `adamantium-cli/src/main.rs`: project manifests,
  dependency-directed module loading, recovery diagnostics, mature parser,
  semantic checking, optimization, backend emission and tool invocation.
  `project_sources`/`analyze_sources` are at lines 1840/1923.
* `syntax/lexer.rs`, `tokens.rs`, `parser.rs` and `ast.rs` own the mature
  positioned tokens, recursive declaration parser and Pratt expressions.
  The separate lexer/parser crates also supply recovering preflight diagnostics.
* `typed.rs` checks functions/classes, slot types, conversions, optional values,
  aliases/offsets and lifecycle rules. Production locals are numbered slots;
  signatures/classes are resolved into a shared typed program.
* `adamantium-ir/src/lib.rs` owns the production generic typed IR: mutable
  locals, structured branches/loops/matches/try blocks, calls and aggregates.
  Its production expression/function nodes are not uniformly spanned.
* Public AST/HIR/MIR/lowering crates describe another, limited architecture-smoke
  pipeline. They are not a complete replacement for the mature frontend.
* `optimizer.rs:97` selects checked constant propagation/folding, bounded
  inlining/unrolling, local value numbering, liveness/dead stores, unused locals
  and function reachability. IR verification surrounds passes. Architecture
  reporting/extraction already exists in `optimizer/architecture.rs`.
* `codegen/` emits x86-64 NASM. `adamantium-codegen/src/portable.rs` emits C11
  from the same typed IR. Clang/GCC perform portable instruction selection;
  platform drivers link a Rust runtime with a C ABI.
* Runtime `Value` is two 64-bit words. Scalar values are inline. Strings hold
  pointer/length; Lists hold pointer/count; classes refer to field arrays.
  Narrow optionals use a payload plus presence word; wide/nested payloads are
  indirect. This existing ABI is unchanged.
* `adamantium-types/src/lib.rs:416` already traces managed allocations.
  `adamantium-runtime/src/lib.rs:923` registers generated frames; collection at
  line 939 requires complete roots and single-threaded/quiescent heap access.
  Previous runtime and safety documents incorrectly described process-lifetime
  allocation without collection. Those claims are corrected.
* Errors use checked operations and structured thread-local runtime error state;
  source `try` returns an optional formatted error. Diagnostics already have
  codes, source snippets, help, secondary labels and selected warnings.
* Bundled language modules include math, Lists, statistics, IO and hash
  collections. Host stdlib crates also cover files, processes, environment,
  networking, JSON, random, time and asynchronous utilities; a Rust API's
  existence does not imply every service has a language binding.

## Confirmed findings and implemented changes

### Value-numbering invalidation

At baseline `optimizer/dataflow.rs:62`, each eligible assignment scanned the
entire cache with `retain`, recursively checking its keys. N independent unique
assignments perform roughly N(N-1)/2 cache-entry checks. The production trigger
is `optimizer.rs:127`, enabled at O2/O3/Os/Oz. Git blame attributes this pass to
`6321b91`; this is an existing scalability issue, not a newly introduced regression.

The release scaling test failed before implementation: 10x input required
98.75x time. The fix at `optimizer/dataflow.rs:56` includes operand write versions
in keys and validates cached result versions at lookup. Writes update after
RHS evaluation. Calls, unsupported/effectful expressions and control-flow
boundaries retain the existing cache barriers. The implementation uses no new
dependency or unsafe Rust.

An independent review identified an intermediate memory regression: caching
self-write expressions retained keys that could never match again. The settled
implementation checks only the current key for a destination read before
insertion. This restores the original exclusion without scanning the cache.
Generated semantic tests and a focused self-write/unrelated-reuse case cover
the refinement. Other obsolete keys can live until the next boundary/block end;
storage remains bounded by source expressions, not execution count. Compiler
peak RSS/allocation counts were not measured, and no memory reduction is claimed.

### Conditional values

`typed.rs:933` normalizes conditions to boolean IR. `ValueTest::{Truthy,Present}`
in `adamantium-ir/src/lib.rs:35` represents the new operation explicitly.
Parser, diagnostics reads/calls, optimizer effects/liveness/reachability,
inliner traversal and verifier all understand its operand.

* `if`, `while` and `until` accept direct values. False/None/absent optionals are
  false; zero, empty strings/Lists and objects are true. Optional payloads are
  tested recursively, including false and nested absence.
* `if expression <- { ... }` tests outer presence. A present false is present.
  Recognition only before `{` preserves existing `a < -b` comparisons.
* Both NASM (`codegen/operators.rs:22`) and C11 (`portable.rs:14,348`) evaluate
  the operand once and lower checks to direct scalar/tag tests. Optional payload
  accesses are guarded by presence. The check adds no heap allocation, boxing,
  dynamic dispatch or runtime helper call. The operand retains its normal costs.
* `optimizer.rs:474` folds constant scalar/tag tests through existing branch DCE.
  It does not dereference nested boxed constants at compilation time or discard
  effects/errors from evaluated operands.
* Boolean operators, explicit conversions and assertions remain strict. One
  old test rejecting `if 1` was updated to reject `assert(1)`; the behavior change
  is intentional and documented, not a weakened arithmetic/ownership check.

See [complete syntax and compatibility limits](../language/control-flow.md).
`None` remains the spelling of absence. Explicit None and a missing optional
share the same tag; nested optionals can express an outer present nullable
payload. There is no new `null` literal or distinct implicit null sentinel.
`remove` continues to invalidate a binding; checks after removal remain errors.
Use an optional binding and assignment of None when presence must change.
List pop and a new invalidation API are not implemented.
Language syntax is additive and the native value/call ABI is unchanged. External
Rust consumers matching the public typed-IR `ExpressionKind` enum exhaustively
must add a `Test` arm; all workspace consumers were updated and compiled.

## Performance measurements

[Machine-readable measurements](../../benchmarks/enhancement-2026-12-06.json)
include host/toolchain information, sizes, build timings, run ranges and RSS
where available. Host: Linux x86-64, Ryzen 5 5600X, Rust 1.100.0, Clang 23.1.5,
GCC 16.2.1. These are local microbenchmarks, not capacity/SLO measurements.

Value-numbering benchmark: straight-line integer assignments with one runtime
input and distinct constants, one warmup, seven samples per size. Construction,
cloning and destruction are outside the timed interval. The local guard allows
less than 35x time growth for 10x input to distinguish quadratic behavior with a
generous noise margin; this is an explicit benchmark invariant, not a general
compiler latency budget.

| Assignments | Baseline median | Settled median | Baseline min–max | Settled min–max |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 | 2.894 ms | 0.412 ms | 2.872–4.251 ms | 0.350–0.513 ms |
| 10,000 | 285.799 ms | 3.162 ms | 277.104–288.944 ms | 3.078–3.849 ms |

At 10,000 assignments the settled pass was about 90x faster in this run; measured
growth was 7.67x for 10x input. An earlier implementation/run measured 3.651 ms
and a separate verification run 3.726 ms. These measurements do not establish
an end-to-end compilation speedup. Expression hashing still scales with tree
size, and HashMap complexity is expected rather than a worst-case guarantee.

New native workloads compare equivalent optional-integer checks (`if value`
versus `if value != None`). Each loop obtains a dynamically returned optional,
including present zero and absence. Count 100,000, one warmup, seven timed
executions; process startup is included. All 20 Adamantium/GCC/Clang configurations
matched exit status, stdout and stderr. Selected NASM O2 results:

| Condition | Median | Min–max | Executable size | Peak RSS |
| --- | ---: | ---: | ---: | ---: |
| Direct | 7.674 ms | 7.301–7.880 ms | 14,441,760 bytes | See JSON |
| Explicit comparison | 8.446 ms | 7.706–8.738 ms | 14,441,672 bytes | See JSON |

Direct checking was approximately 9% lower elapsed time here, with an 88-byte
larger executable. The sample ranges overlap; no universal speedup or size win
is claimed. No allocator, collector, parallelism or incremental-build improvement
is inferred. Hardware counters were unavailable (`perf` absent).

Reproduce:

```text
cargo test --locked --release -p adamantium-cli --bin adamantium value_numbering_scaling -- --ignored --nocapture
cargo build --locked --release -p adamantium-cli
python3 scripts/benchmark-native.py --workload presence --workload presence-explicit --iterations 7 --count 100000
```

## Feature status and architectural prerequisites

| Requested area | Existing/reused or improved | Remaining work / reason not implemented |
| --- | --- | --- |
| C01/C02 | Existing checked folding, propagation, branch/unreachable/local/function DCE; extended for value tests | No SSA/CFG-wide optimizer is claimed |
| C04 LTO | Loaded modules share one typed program; cross-module leaf inlining/reachability already work | No serialized module IR or runtime bitcode contract for object LTO; exported ABI policy must precede it |
| C08 incremental | NASM object cache in `configured_build.rs:165`, including source/config/tool/environment/object fingerprints | Frontend IR is not serializable/cacheable; C inputs include headers, drivers and sysroots not fully tracked |
| C09 parallel | Language test runner has bounded parallel scheduling | Module checking shares generic instantiation, names and class/slot IDs; independent compilation units are not defined |
| C10 diagnostics | Reused positioned syntax and structured diagnostics; traversed presence operands for warnings | Production typed IR lacks uniform source spans, blocking precise diagnostics in all later passes |
| A01 architecture | Existing complexity/nesting/dependency/repeated-predicate reports and conservative extraction | No destructive restructuring added; no general duplicate-logic detector claimed |
| A03/A10 safety | Existing alias/removal/offset/lifecycle checks and documented unsafe FFI/root requirements | No complete ownership/lifetime/memory-safety proof or new unsafe-language construct |
| A04 static analysis | Existing unused variables/functions, unreachable and related warnings; new operands counted | No general allocation/cost/control-flow analyzer added without a validated model |
| A05 races | Generated runtime executes on one thread; collector explicitly excludes concurrent heap access | No language thread/shared-memory/synchronization model to analyze; no race/deadlock guarantee |
| A06 null | Truthiness and outer presence implemented with existing optionals | No separate null-vs-absence sentinel; removed bindings remain invalid |
| A07 errors | Existing checked arithmetic/error state/try preserved; condition failures tested | No replacement error ABI or new propagation operator |
| A08 dependencies | Existing loader loads reachable modules in dependency order and rejects cycles (`adamantium-project/src/lib.rs:201`) | No incremental module scheduler or general unused package audit added |
| A09 security | Existing bounds, WASI package validation/limits and safe-language checks retained | No injection/deserialization/input-validation security analyzer or application-security guarantee |
| D02 formatter | Existing deterministic comment-preserving formatter; presence formatting/idempotence tested | No formatter redesign or unsupported formatting configuration added |
| R02 GC | Existing nonmoving tracing collector confirmed in source; stale docs corrected | Optional GC switch requires a defined alternative allocation/lifetime policy and roots proof |
| R03 zero-cost abstractions | Existing scalar/inlining passes; new checks lower directly | No general zero-cost claim for managed aggregates or package calls |
| R07/R08 allocators | Existing exact allocations and managed ownership retained | No measured pool benefit; custom deallocation requires allocator provenance/alignment/failure contracts in managed storage |
| R09 WASM | Existing validated, resource-limited WASI package consumption | Not a source-language WASM backend; current runtime requires 64-bit pointers/host services |
| R10 targets | Existing Linux/Windows/macOS x86-64/AArch64 C11 backend; new checks cross-compiled to three foreign formats | Foreign execution/linking needs matching SDKs/runtimes; not tested on foreign machines |
| E01 stdlib | Existing math/Lists/stats/hash collections/host utilities reused | No duplicate APIs added or claim that all host services have language bindings |
| E04 macros | Existing generics/decorators/token aliases are distinct features | Hygienic expansion, scope and source-provenance contracts are missing; no unsafe textual macro substitution |
| E07 builds | Existing profiles, target configuration, optimization levels, locks and limited cache reused | Reproducible frontend caching/parallel compilation require the prerequisites above |
| E09 explorer | Existing assembly/C/object emission, timings, architecture reports | No invented SSA/LLVM production stage; full AST/IR/optimization report interface not added |

## Review, tests and unavailable checks

Functional tests were written before implementation. The scaling guard failed on
the old pass. The native truthiness/presence test failed on the missing syntax;
a separate constant-fold/DCE test failed before folding was added. Existing
native optimization differential cases retain checked errors, numeric limits,
aliases, Lists, floating-point behavior and side effects.

The generated semantic oracle interprets 256 deterministic, valid assignment
programs independently of cache keys. Focused cases cover overwritten results
and self-writes while retaining unrelated reuse. No property-testing dependency
was introduced. Manual mutation experiments made operand versions ineffective
and presence folding false; both produced genuine test failures and were restored.
This is two targeted mutation checks, not a campaign or mutation-score claim.

Verification performed:

* Settled workspace all-target/all-feature tests: **449 passed, zero failed,
  10 ignored** in the default invocation. Ignored native/benchmark cases were
  selected explicitly where tooling was available, as described below.
* All workspace doctest commands completed; there are zero executable doctests.
* Debug/default workspace build and release CLI build succeeded.
* Clippy all-target/all-feature `-D warnings` succeeded after fixing a new
  unnecessary test cast. Cargo still emits its pre-existing workspace manifest
  `license-file` warning; it is not suppressed or described as a clean manifest.
* Formatting, rustdoc with warnings denied, and diff whitespace checks passed.
* Native optimizer differential suite explicitly run: one ignored test passed,
  covering 9 sources across six optimization levels and multiple input values.
* The eight other ignored native integration cases passed when selected:
  build configuration/cache invalidation/linker hardening (2), Linux execution,
  optional lifetimes under limits and parallel test scheduling (3), and portable
  collections/IO/error handling (3). Together with the release scaling guard and
  optimizer differential case, all ten default-ignored cases were exercised.
* Truthiness integration ran NASM and C11 at all six levels, plus AArch64 Linux,
  x86-64 Windows and AArch64 macOS object generation. Formatting was idempotent
  and the result parsed successfully.
* Clang ASan+UBSan instrumented generated C for the full truthiness fixture and
  ran it successfully at O0. The linked Rust runtime was **not** instrumented;
  leak detection was disabled. This is not a full memory-safety/ASan audit.
* Existing Python benchmark-runner unit tests: three passed.
* The documented conditional example was extracted and successfully checked by
  the CLI; the integration fixture also compiles and executes those constructs.

Unavailable/not run: cargo-audit, cargo-fuzz/libFuzzer campaigns, cargo-llvm-cov
and automated mutation tooling (Cargo subcommands not installed); fuzz corpus
coverage was not measured; hardware counters
(perf absent); foreign native execution/SDK linking. Existing fuzz infrastructure
was inspected, not represented as a new completed campaign. Crypto-specific
Vector Forge and blockchain maturity ratings do not fit this target; no
cryptographic vectors or unsupported maturity score were manufactured. Context7
lookup and model-offload tooling were unnecessary for changes using existing APIs.

Independent review covered the changed source paths and immediate consumers,
not all dependencies. The initial self-write retention finding was fixed;
a fresh static review found no remaining source issues after also correcting
NASM test selection on native ARM64. That review did not execute tests. Security-sensitive boundaries
reviewed include guarded nested optional reads, single evaluation of effectful
operands, removed-binding rejection and cache barriers. One production pass
scheduler calls value numbering; the two backend dispatchers consume ValueTest.
No authentication, package permissions, external calls or unsafe Rust APIs changed.

The twelve performance dimensions were considered in order: database query
shape/access paths (1–2) are absent; module loading fan-out (3) is already
dependency-directed; aggregation/query pipelines (4) are absent; materialization
(5) includes source-bounded cache retention; writes/transactions (6) are not a
database surface; caching (7) includes version correctness and existing object
cache constraints; web payload/rendering (8) is absent; compute complexity (9)
is measured above; network round trips (10) are outside changed paths; runtime
allocation/GC (11) has no changed collector but corrected documentation; service
queues/retries/resilience (12) are outside changed paths. No service SLO,
database index or production load claim is invented for this compiler.

## Goal satisfaction

| Criterion | Status | Evidence / limit |
| --- | --- | --- |
| Inspect actual production architecture before changes | PASS | Source paths, representations and existing-feature inventory above |
| Validate and measure the selected optimizer improvement | PASS | Failing baseline scaling guard, before/after distributions, semantic oracle and native differential runs |
| Conditional truthiness and presence in both backends | PASS | Six optimization levels, nested/mutable/empty/error cases, formatter and foreign object generation |
| Entire null/optional/removal request | BLOCKED | No distinct null sentinel or post-remove read model; existing lifetime/name rules retained |
| Verification of the settled changed code | PASS | Commands and limits above; independent findings resolved and reviewed again |
| Entire original compiler/ecosystem portfolio | FAIL — incomplete | Feature/prerequisite matrix records unsupported work; no overall completion claim |

The measured optimization sacrifices some cache-entry lifetime and a second
lookup table to avoid repeated scans; storage stays source-bounded and unusable
self-write keys are excluded. The conditional feature adds an IR enum case and
small generated checks; it preserves the value ABI and changes only previously
invalid non-boolean conditions. These measured/scoped changes are worthwhile;
broader allocator/cache/concurrency rewrites without workload and ownership
evidence were rejected for this implementation.

## Exact files changed

```text
benchmarks/enhancement-2026-12-06.json
benchmarks/native/README.md
benchmarks/native/workloads.json
crates/adamantium-codegen/src/codegen/expressions.rs
crates/adamantium-codegen/src/codegen/operators.rs
crates/adamantium-cli/src/diagnostics.rs
crates/adamantium-codegen/src/optimizer.rs
crates/adamantium-codegen/src/optimizer/analysis.rs
crates/adamantium-codegen/src/optimizer/dataflow.rs
crates/adamantium-codegen/src/optimizer/dataflow/tests.rs
crates/adamantium-codegen/src/optimizer/inline.rs
crates/adamantium-codegen/src/optimizer/verify.rs
crates/adamantium-ast/src/mature.rs
crates/adamantium-parser/src/mature/parser.rs
crates/adamantium-semantics/src/mature.rs
crates/adamantium-codegen/src/typed_tests.rs
crates/adamantium-cli/tests/truthiness.rs
crates/adamantium-codegen/src/portable.rs
crates/adamantium-ir/src/lib.rs
docs/MEMORY_SAFETY.md
docs/compiler/enhancement-report.md
docs/compiler/optimizations.md
docs/compiler/runtime.md
docs/language/control-flow.md
docs/language/types.md
```

## Suggested next steps

First propagate real module/source spans through the production typed IR and
define serializable module artifacts. Then measure frontend stage costs and
module workloads before designing incremental invalidation and bounded parallel
scheduling. Establish export/ABI contracts before expanding LTO. Profile
allocation-heavy generated programs before choosing pooling/custom allocators or
an optional collection policy. Define null/removal/nullable-result distinctions
in the language specification before extending them beyond existing optionals.

Suggested commit message:

```text
perf(compiler): scale value numbering and add conditional presence checks
```
