# Build configuration

`adamantium build [PROJECT_DIRECTORY]` reads `settings.toml` (with legacy `Adamantium.toml` support) in the project directory. When the directory is omitted, the command uses the current directory. `build` resolves the selected build profile and CLI overrides. `check`, `run`, the bare-path command, and project tests also honor the resolved memory-management mode; their existing optimization flag behavior is unchanged. These profiles configure compiled Adamantium programs. The Cargo profiles in the compiler workspace control how Rust builds the compiler itself.

## Project settings

Every new project contains `settings.toml`:

```toml
[heading]
name = "HelloWorld"
version = "0.1.0"
description = ""
authors = []
professional = false

[dev]

[release]
```

`adamantium build` selects `[dev]`; `adamantium build --release` selects
`[release]`. Set `garbage-collector = "normal"` in either profile to enable runtime
collection safepoints. The default is `"ownership"` in every profile. In `"none"` mode,
allocated backing storage stays alive until process exit, so long running
allocation heavy programs can use more memory. Both NASM and C respect this
setting. `[heading]` replaces the metadata from legacy `project.toml`, which
remains readable when `settings.toml` is absent. Other build tables and custom
`[profile.NAME]` profiles are also supported in `settings.toml`.

`garbage-collector` is optional, as are `[dev]` and `[release]`. Omitting it
uses `"ownership"`; no setting is needed for ownership. Traditional GC requires
an explicit `"normal"`; `"none"` explicitly selects the legacy no-GC behavior.

You can define a custom profile directly as a table:

```toml
[example_build_setting]
garbage-collector = "normal"
opt-level = 2
```

Select it with `adamantium build --example_build_setting` or
`adamantium build --profile example_build_setting`. Custom profiles also support
`inherits = "release"`. Without inheritance, omitted options use compiler defaults.
Names `heading`, `build`, `profile`, `target`, `linker`, `security`, and `diagnostics`
are reserved configuration tables. Names matching CLI options can be selected
using `--profile NAME`. Selecting more than one profile is an error.

## Profiles and precedence

| Built-in profile | Settings |
| --- | --- |
| `dev` / `default` | `-O1` |
| `debug` | `-O0` and debug information for generated code |
| `release` | `-O2`, with symbol stripping enabled by default on Linux hosts |
| `performance` | Inherits `release`, uses the C backend and requests `-O3` |
| `size` | Inherits `release` and uses `-Os` |
| `fast-build` | `-O1` and NASM object caching |
| `ultra` | Inherits `performance` and tunes the C compiler for the host CPU |
| `native` | C backend at `-O2`, tuned for the host CPU |
| `portable` | C backend at `-O2` with generic CPU settings |
| `benchmark` | `-O2` and build timings |
| `safe` | `-O1`, with RELRO, immediate binding and a non-executable stack on Linux hosts, or debug information on other hosts |

`--profile` selects the profile first, followed by `[build].profile` and then `dev`. The compiler applies its base defaults, the selected profile from parent to child, the top-level configuration tables, and finally CLI overrides. A `[profile.NAME]` table extends a built-in of the same name or defines a new profile with an optional `inherits` parent. Unknown fields, missing parents, and inheritance cycles produce configuration errors, including in unselected profiles.

The built-in defaults depend on the compiler host. When building for a non-Linux target from a Linux host, set `[linker].strip = false` for `release`, `performance`, `size`, or `ultra`. With `safe`, set `relro = false` and `immediate-binding = false` in `[linker]` and `nx = false` in `[security]`. Enabled hardening flags, symbol stripping, and custom linker arguments require a Linux target.

```toml
[build]
profile = "development"
backend = "auto"
timings = true

[profile.development]
inherits = "debug"
opt-level = 1

[target]
target-cpu = "generic"

[diagnostics]
emit = "executable"
```

## Configuration fields

| Table | Supported settings |
| --- | --- |
| `[build]` | `profile`, `target`, `backend` (`auto`, `nasm`, `c`), `timings`, and `incremental` |
| `[profile.NAME]` | `inherits`, `opt-level`, `inlining`, `peephole`, `backend`, `target-cpu`, `debug`, `incremental`, `timings`, `strip`, `relro`, `immediate-binding`, and `nx` |
| `[target]` | `target-cpu` (`generic` or `native`). The fixed target properties are `pointer-width = 64` and `endianness = "little"`. |
| `[linker]` | Linux linking supports `mode` (`auto`, `gnu`, `lld`, `mold`), `static`, `dynamic`, `dead-sections`, `strip`, `relro`, `immediate-binding`, and driver arguments as an array of strings in `args`. Static and dynamic requests are mutually exclusive. |
| `[security]` | Linux supports `nx`. Overflow and bounds checks stay enabled. |
| `[diagnostics]` | `debug` requests debug information for generated code. `emit` selects `assembly`, `c`, `object`, or `executable`. Generated source files are retained. |

`opt-level` accepts integers `0` through `3` and strings `"0"`, `"1"`, `"2"`, `"3"`, `"s"`, and `"z"`. Resolved configuration prints the level as a string.

The optimization level sets the defaults for `inlining` and `peephole`. Set `inlining` to a boolean to control Adamantium's inliner for eligible parameterless functions that return no value. `inlining = false` also passes `-fno-inline` to the C compiler. `inlining = true` requires an optimization level above `0`. Set `peephole` to a boolean to control NASM assembly cleanup. `peephole = true` requires the NASM backend.

`auto` linker mode lets the toolchain choose the linker. The named Linux modes require `ld.bfd`, `ld.lld`, or `mold` on `PATH` and a compatible compiler driver. Debug information describes the generated code. Stripping can remove debug information from the executable.

The musl runtime requires static linking. A nonempty `[linker].args` requires `mode = "auto"` and all of `strip`, `static`, `dynamic`, `dead-sections`, `relro`, `immediate-binding`, and `nx` to be disabled, including flags inherited from the active profile.

The compiler accepts fixed compatibility values such as `lto = "off"`, `codegen-units = 1`, `jobs = 1` or `"auto"`, and `panic = "abort"`. It rejects active requests for LTO, multiple code generation units, parallel compilation, explicit SIMD features, vectorization, PIE/PIC, sanitizers, coverage, and IR or LLVM output. Constant folding, constant propagation, and dead-code elimination remain coupled to the optimization level. The compiler rejects individual overrides for those passes.

## Command-line options

| Option | Effect |
| --- | --- |
| `--release` | Select the release profile. |
| `--profile NAME` | Select a built-in or custom profile. |
| `--opt-level LEVEL` | Select `0`, `1`, `2`, `3`, `s`, or `z`. The corresponding shorthand flags are `-O0`, `-O1`, `-O2`, `-O3`, `-Os`, and `-Oz`. |
| `--target TRIPLE` | Select a supported target triple or `native` for the host. |
| `--target-cpu CPU` | Select `generic` or `native`. Native CPU tuning requires C and the host target. |
| `--linker MODE` | Select the linker mode. |
| `--lto off` | Explicitly leave LTO disabled. |
| `--emit FORMAT` | Select `assembly` (NASM), `c` (C backend), `object`, or `executable` (default). |
| `--print-config` | Print resolved settings without compiling. |
| `--explain-optimizations` | Report the selected optimizer passes without compiling. |
| `--timings` | Report elapsed build time and any NASM object cache hits. |

```sh
adamantium build . --profile debug --print-config
adamantium build . --profile portable -Oz --explain-optimizations
adamantium build . --profile fast-build --timings
adamantium build . --target aarch64-unknown-linux-gnu --emit object
```

Adamantium's own passes treat `-O3` like `-O2` and `-Oz` like `-Os`. The C backend forwards the requested level to the C compiler. NASM builds warn when either alias is used. See [Optimization levels](optimizations.md) for the pass behavior.

## Targets and objects

The supported triples use either `x86_64` or `aarch64` with one of `pc-windows-msvc`, `unknown-linux-gnu`, `unknown-linux-musl`, or `apple-darwin`. For native builds, the automatic backend defaults to NASM on x86-64 and C on ARM64. `ADAMANTIUM_BACKEND` can select the backend when the automatic host path applies. NASM is limited to host x86-64. An explicit triple or `--emit c` requires `backend = "c"` or `"auto"`. With `target-cpu = "generic"`, the C compiler receives `-march=x86-64` or `-march=armv8-a` for the selected architecture.

Explicit targets write artifacts under `target/<triple>/`. On the host, CLI requests for `--emit c`, `--emit object`, or `--emit executable` also use the target-specific C path and write to `target/<host-triple>/`, unless the build explicitly selects `backend = "nasm"`. `--emit assembly` requires native NASM and writes to `target/`. Other native builds also write under `target/`.

The explicit target path uses Clang by default. Set `ADAMANTIUM_CC` to select a compatible driver and `ADAMANTIUM_SYSROOT` if the target toolchain needs a sysroot. To link a foreign executable, set `ADAMANTIUM_RUNTIME` to a static runtime library built for that target and `ADAMANTIUM_RUNTIME_LIBS` to its native linker flags (an empty string is allowed). Use `--emit object` to stop before linking.

`incremental = true` can reuse a NASM object under `target/`. Setting either `NASMENV` or `ADAMANTIUM_NASM` disables the cache. A hit requires matching generated assembly, resolved configuration, assembler invocation, compiler and assembler binaries, environment, and cached object contents. Every build still runs the frontend and regenerates backend source. Executable builds always link. C objects and frontend IR are uncached.

The `build` command, native builds from `run` and the bare-path command, and `clean` share `.adamantium-build-lock` at the project root. If an interruption leaves the lock behind, remove it only after confirming the interrupted command has stopped.

## Static memory and unsafe-code policies

Every built-in or custom profile accepts independent `on-memory-leak` and
`on-unsafe-code` settings. Both default to `"pass"` to preserve existing builds:

```toml
[dev]
on-memory-leak = "abort"
on-unsafe-code = "abort"

[release]
on-memory-leak = "abort"
on-unsafe-code = "abort"

[example_setting]
on-memory-leak = "warning"
on-unsafe-code = "pass"
```

`"abort"` emits errors and stops before optimization or artifact generation;
`"warning"` emits warnings and continues; `"pass"` skips that analysis completely.
Unknown strings and non-string values are configuration errors, even in an
unselected profile. Normal inheritance and profile selection apply.

The current language exposes no manual allocator, deallocator, raw pointers,
unsafe blocks or unchecked source operations. Its checked aliases and typed
local offsets are not unsafe code. Consequently the unsafe policy currently
produces no diagnostics in any mode; runtime Rust `unsafe` functions are outside
its scope. Existing mandatory language checks remain mandatory in every mode.

The memory analyzer operates on resolved, type-checked source storage slots
before optimization, preserving module and byte locations. It reports `E0401`,
“potential memory leak detected”, for nonempty scalar List literal storage
potentially abandoned by an overwrite or a function return when
`garbage-collector = "none"`. It joins branch states and visits loop bodies,
including nested scopes, `break`, `continue` and early returns. Known literal
false `if`/`while`, true `until` and empty integer ranges are excluded. It reports
at most once per allocation site. Lists retained until `main` returns are
excluded because the native entry wrapper immediately shuts down the runtime.
Assignment diagnostics identify the original
allocation and the replacing expression; return diagnostics identify the
allocation site. It emits no suggestions, edits or fixes.

This detects process-lifetime retention: runtime registration keeps abandoned
storage until shutdown when collection is disabled. `remove` is name
invalidation and lifecycle dispatch, not a deallocator. It cannot provide
conditional manual cleanup. With `garbage-collector = "normal"`, the existing
collector manages these allocations, so the memory pass returns immediately
without traversing source or reporting them.

Coverage is intentionally conservative. Named function results and slots used
by possible escapes (calls, offsets, copies, aggregate writes and other complex
expressions) are excluded for the entire function. Returned Lists and possible
retention by callees therefore do not produce diagnostics. Scalars, static
string literals, empty Lists and async worker storage are not candidates.
Classes, nested Lists, optional boxing, dynamically produced strings,
collections, allocation-producing calls, temporary expressions and `try`
expressions are not tracked. There is no interprocedural lifetime inference,
loop fixed point, match-exhaustiveness inference, correlation of arbitrary
predicates or runtime-error-path analysis. Unknown branch/loop conditions are treated as potentially executable;
logically impossible paths that require evaluating those conditions can still
produce potential-leak diagnostics. No claim of complete detection or memory
safety is made.

Enabled analysis uses one escape scan and one state traversal per ordinary
function, reusing the existing exhaustive expression visitor. Branches copy and
join only tracked allocation-site states; loop bodies are visited once and
newly surviving allocations are checked at the backedge without unrolling. Neither policy changes the collector, language semantics, source
files or existing profile resolver.

## Verified ownership mode

Ownership is the default nontracing mode, including when no build configuration
file exists or when a selected/inherited profile omits the setting. The following
setting is optional:

```toml
[profile.dev]
garbage-collector = "ownership"
```

This enables deterministic allocation scopes after a conservative compiler
eligibility check. Explicit `"none"` retains backing allocations until exit;
explicit `"normal"` enables the tracing collector. Ownership mode does not emit
GC frame registration or safepoints and does not rely on a shutdown sweep.
It supports scope-local Classes/Lists/strings/optional payloads and scalar
function results. Escaping heap assignments/results, lifecycle hooks, offsets,
opaque calls and async are rejected. Static leak-retention diagnostics are
unnecessary in this mode; its stricter eligibility check still runs. See the
[complete scope contract](../MEMORY_SAFETY.md#deterministic-allocation-scopes-default-subset)
for current limits. Unsupported programs fail; the compiler never selects GC
automatically. Phase 3 remains unfinished and full-language GC-free memory
safety is not established.

To opt into tracing GC for a profile:

```toml
[profile.dev]
garbage-collector = "normal"
```

`adamantium build --garbage-collector normal` overrides the selected profile.
The flag also accepts `ownership` and `none`; it has the same validation and
precedence as other build overrides. Parent profiles preserve their explicit
mode, and children inherit it unless they override it.
