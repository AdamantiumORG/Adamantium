# Performance work — 2026-12-04

Targeted improvements were implemented and verified across the compiler, files
command, and server dependency graphs. These results establish improvements on
the measured workloads; they do not establish that every bottleneck has been
eliminated or that generated Adamantium arithmetic is faster.

## Scope and architecture

The repository contains five independent Rust workspaces/projects, rather than
one root Cargo workspace:

- `compiler`: 23 crates. Project/package loading feeds lexical and grammar
  validation, the mature CLI parser and checker, typed IR optimization, NASM
  generation, assembly, and linking. Focused frontend/HIR/MIR/backend crates
  also provide the transitional compiler architecture. The CLI embeds a
  separately built Rust static runtime, which shares `adamantium-types` and
  hosts isolated WASI packages through Wasmi.
- `adamantium-files` and `adamantium-json`: standalone native/WASI package
  commands and Rust libraries.
- `adamantium-packetlibrary`: Axum/Tokio package registry with SQLite storage,
  password hashing, archive retention, and package downloads.
- `adamantium-website`: Axum documentation/static-file server.
- `adamantium-stdlib` and `adamantium-adam`: Adamantium source projects that
  consume compiler/runtime/package services; they have no Cargo manifests.

Inspection covered source and test layout, workspace manifests, profiles,
feature activation, the CLI runtime build script, production frontend callers,
optimizer/backend structure, runtime package and printing paths, collection and
I/O helpers, package resolution, server routes, and existing benchmark scripts.
No project-local AGENTS.md or CLAUDE.md was present. Fuzz targets were inspected
as a separate test workspace; no fuzz campaign was run.

## Implemented changes and files

| Component/files | Change | Reason |
| --- | --- | --- |
| `compiler/crates/adamantium-cli/src/syntax/tokens.rs`, `parser.rs` | Borrow keyword text through `is_word`/`take_word`; advance directly when consuming an already-matched token; allocate expected-keyword diagnostics only on error | Removed temporary keyword strings and discarded token clones from production parsing and generic/module scans |
| `compiler/crates/adamantium-lexer/src/lib.rs` | Scan ASCII identifiers as bytes; copy ordinary string contents in UTF-8 chunks between ASCII delimiters | Avoid repeated UTF-8 decoding and character-by-character string growth; retain spans, escapes, and recovery |
| `compiler/crates/adamantium-types/src/lib.rs` | Recursively append list elements, including nested lists/optionals, into one output string | Removed per-element strings, the intermediate `Vec<String>`, and joined-string copies; retained specialized standalone numeric conversions |
| `adamantium-files/src/main.rs` | Stream the `read` command with `io::copy` into locked stdout | Removed allocation and retention of the entire input file; library `read` still returns bytes as before |
| Compiler crate manifests for CLI, codegen, compiler, runtime, stdlib; `compiler/Cargo.lock` | Remove seven unused direct dependencies | CLI/runtime: `rustc_apfloat`; codegen: types; compiler: HIR/MIR/IR; stdlib: serde. Required transitive dependencies remain |
| `adamantium-website/Cargo.toml`, `Cargo.lock` | Remove unused Askama; request Tokio `fs`, `macros`, `net`, `rt-multi-thread` | Existing pages use embedded HTML and Markdown, not Askama. Lockfile drops 16 packages |
| `adamantium-packetlibrary/Cargo.toml`, `Cargo.lock` | Request Tokio `fs`, `macros`, `net`, `rt-multi-thread`, `time` | Remove unused process/signal/parking-lot feature paths. Lockfile drops six packages |
| Lexer/type tests and `adamantium-files/tests/files.rs` | Add long UTF-8/escape, nested list/optional, lossy string, invalid-value, binary stream, and missing-file coverage | Verify affected behavior and error handling |
| `compiler/crates/adamantium-compiler/examples/performance.rs`, `compiler/crates/adamantium-cli/examples/frontend-performance.rs` | Add dependency-free release measurement harnesses with warmup and seven sample batches | Reproducible component and production frontend measurements |

The modified implementation adds no new unsafe blocks or dependencies. Existing
runtime value pointer operations remain in place. Unrelated issue-template
changes that appeared during the session were left untouched.

## Measurements

Environment: Linux x86-64, AMD Ryzen 5 5600X, Rust/Cargo 1.100.0. Release builds
use the existing profiles. Before binaries were saved before implementation
changes. Compiler baseline: `ac96ad970478c6997f26ac0044c24bf26842c060`;
files baseline: `4d1d095a76018430aa6dd93012c42526c24461d7`.

Frontend/component figures are median microseconds per operation from seven
batches after five warmups. Component and generated-source batches contain 300
operations; existing-example batches contain 3,000. Timings include output
construction and destruction; setup inputs are outside the timed loop.
Measurements were sequential, without concurrent builds. There was no CPU
pinning, frequency control, or statistical significance test. Full sample
ranges are in [the recorded results](performance-2026-12-04.json).

| Workload | Before µs | After µs | Time reduction |
| --- | ---: | ---: | ---: |
| Production frontend, generated 500-variable function | 935.072 | 864.464 | 7.6% |
| Production frontend, optimization benchmark source | 9.899 | 8.526 | 13.9% |
| Production frontend, traits example | 11.380 | 10.273 | 9.7% |
| Production frontend, lists example | 5.645 | 5.097 | 9.7% |
| Lexer, repeated mixed source | 198.727 | 181.355 | 8.7% |
| Lexer, long UTF-8 string | 70.620 | 37.902 | 46.3% |
| Lexer, malformed input recovery | 75.757 | 75.696 | Essentially unchanged |
| Recovery-capable frontend diagnostics | 269.082 | 259.468 | 3.6% |
| Runtime formatting, list of 4,096 integers | 128.691 | 67.790 | 47.3% |

These frontend results measure parsing through `check_frontend_input`, not
whole-project compilation, linking, or program execution. The mixed-source
component workload repeats a function to exercise token/grammar processing;
the production frontend workloads are valid complete sources.

For files, a cached 64 MiB sparse file was read 15 times after three warmups
using Hyperfine 2.0.0, with shell execution disabled. A pipe sink also exercises
moving the output bytes rather than only discarding them at `/dev/null`.

| File-read sink | Before mean ± SD | After mean ± SD | Improvement |
| --- | ---: | ---: | ---: |
| Pipe | 53.0 ± 4.4 ms | 17.7 ± 1.5 ms | About 3.0× faster |
| `/dev/null` | 29.8 ± 2.0 ms | 1.9 ± 0.2 ms | About 15.6× faster |

Independent `/usr/bin/time` measurements over seven runs gave median peak RSS
of **67,664 KiB before and 2,516 KiB after**, a 96.3% reduction. This is process
RSS, not a heap allocation count. Streaming uses bounded buffering rather than
memory proportional to file size. Cold storage, terminal output, and concurrent
file mutation were not performance-tested. A read failure after streaming has
started can leave partial stdout output, as with other streaming commands.

List formatting's allocation improvement follows directly from removing the
element strings and vector: 4,096 `String` headers alone occupy 98,304 bytes on
this platform, before payloads and growth. This is a structural estimate, not
measured peak-memory or allocator telemetry. Output-buffer growth and scalar
formatting still have costs.

An initial formatting approach made standalone integers slower (roughly
18–19 ns to 24–26 ns). Specialized scalar conversion was restored; a separate
paired check then measured approximately 16–18 ns on both versions. Standalone
scalar speedup is not claimed. Long-string timings varied across runs; an
earlier after measurement was 25 µs, while the final conservative table reports
38 µs.

## Reproduce

From `compiler`:

```sh
cargo run --offline --release -p adamantium-compiler --example performance -- 300
cargo run --offline --release -p adamantium-cli --example frontend-performance -- benchmarks/optimization/code/main.ad 3000
cargo run --offline --release -p adamantium-cli --example frontend-performance -- examples/traits/code/main.ad 3000
cargo run --offline --release -p adamantium-cli --example frontend-performance -- examples/lists/code/main.ad 3000
```

The generated frontend input was `fun main() {`, followed by 500 pairs of
`var value_N = N;` and `print.newline(value_N);` for N = 0..499, then `}`.
The harness accepts that source file as its first argument. Run the same
harnesses against the baseline source to repeat before/after comparisons.

From the files project, after building both versions:

```sh
truncate -s 67108864 /tmp/adamantium-perf-file
hyperfine --shell=none --output=pipe --warmup 3 --runs 15 'PATH_TO_BEFORE read /tmp/adamantium-perf-file' 'PATH_TO_AFTER read /tmp/adamantium-perf-file'
/usr/bin/time -f '%M' PATH_TO_AFTER read /tmp/adamantium-perf-file > /dev/null
```

## Verification and build impact

All five Rust projects passed formatting, Clippy on workspace/all targets,
workspace check, workspace release build, and workspace release tests.
`typos --config compiler/_typos.toml` passed across the repository. The explicit
configuration is necessary when starting from the parent directory because it
allows the intentional legacy `disconect` keyword. The compiler retains its
pre-existing unused workspace `license-file` warning.

- Compiler: 364 enabled tests passed; the two ignored Linux NASM/linker tests
  were then explicitly run and passed.
- Files: nine native tests passed; `wasm32-wasip1` release build and the Node
  WASI filesystem suite passed. Node subprocesses required a sandbox escalation.
- JSON: one test passed.
- Package registry: eight tests passed.
- Website: two tests passed.

Total: **386 Rust tests passed**, plus the WASI script. Windows, macOS, ARM64
native execution, fuzz campaigns, and generated-program performance across
all optimization levels were not measured in this session. NASM/Linux native
correctness was exercised. No flamegraph or heap-profiler capture was made.

Observed release builds took 9.63 s for the compiler, 1.81 s for files, 3.24 s
for JSON, 40.55 s for the registry, and 10.95 s for the website. These had mixed
cache states and are **not comparable clean-build deltas**. A compiler rebuild
after restoring the scalar path took 6.45 s. Dependency removals reduce graph
size, but no build-time percentage improvement is claimed. Development profiles
and release optimization settings were preserved; no new compile-heavy generic
library or runtime dependency was introduced.

## Considered and remaining work

- Whole-output streaming formatting for standalone numbers was rejected after
  the measured regression. Only composite output uses the shared buffer.
- SIMD, unsafe scanners, alternate hashers, SmallVec, and blanket inline hints
  were not introduced: the measured changes work with standard safe operations.
- Thin/fat LTO, codegen-units=1, native CPU flags, and global stripping were not
  imposed without workload/build-time evidence. Compiler release already uses
  panic-abort; package commands already use size optimization, LTO, and stripping.
- Duplicate hashbrown, rustix, syn, and wast versions belong to different
  transitive API generations. They were not forcibly unified. Wasmi/WASI and
  password hashing were retained; cheaper substitutes could change compatibility
  or security behavior.
- Production input is still lexed in dependency discovery, validation, and
  mature parsing. Token reuse and borrowed token text merit a dedicated profile
  and ownership/API design on larger real module graphs.
- Module export collection filters/clones exports per module, and the inliner
  clones candidate bodies before rejecting large functions. Profile these on
  large projects before changing data ownership or pass structure.
- Runtime WASI calls read, validate, and compile modules per call. Reuse could
  be valuable, but requires bounded caching, correct invalidation, and preserved
  fuel/memory/filesystem isolation. No cache with changed freshness semantics
  was added.
- Registry downloads still buffer complete packages. Streaming is a candidate
  for concurrent large-download load tests, with response/error compatibility
  and path validation retained.
- Website documentation is canonicalized, read, and rendered per request.
  Caching needs explicit freshness semantics; synchronous Markdown rendering
  deserves latency profiling under load before task-pool changes.
- Runtime printing flushes stdout per call. Batching may improve print-heavy
  programs but changes observable output latency; that behavior was preserved.
