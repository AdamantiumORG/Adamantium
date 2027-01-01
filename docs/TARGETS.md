# Adamantium compilation targets

## Architecture-independent language backend

The complete checked, typed IR can be lowered to C11 with the existing Rust
runtime. Clang/GCC select machine instructions and implement the platform C ABI.
This path does not generate or translate x86 assembly. It covers functions,
classes and lifecycle hooks, lists and copies, arithmetic, control flow, errors,
optional values, offsets, command-line arguments and package calls.

Native ARM64 builds use this backend by default. Existing x86-64 builds keep
NASM by default; select the portable backend with `ADAMANTIUM_BACKEND=c`.
`ADAMANTIUM_BACKEND=nasm` is accepted only on x86-64.
The current runtime requires 64-bit pointers: 32-bit x86 and ARM are not supported.

| Target | Object format | Portable backend |
| --- | --- | --- |
| `x86_64-pc-windows-msvc` | COFF | C ABI, Clang + MSVC/LLVM linker |
| `aarch64-pc-windows-msvc` | COFF | C ABI, Clang + MSVC/LLVM linker |
| `x86_64-unknown-linux-gnu` | ELF64 | C ABI, Clang/GCC + platform linker |
| `aarch64-unknown-linux-gnu` | ELF64 | C ABI, Clang/GCC + platform linker |
| `x86_64-unknown-linux-musl` | ELF64 | C ABI, musl toolchain |
| `aarch64-unknown-linux-musl` | ELF64 | C ABI, musl toolchain |
| `x86_64-apple-darwin` | Mach-O 64 | C ABI, Apple toolchain |
| `aarch64-apple-darwin` | Mach-O 64 | C ABI, Apple toolchain |

Use a compiler and linker matching the native CLI's target. `ADAMANTIUM_CC`
selects the C compiler (`cc` on Unix, `clang` on Windows), and
`ADAMANTIUM_LINKER` selects the native platform linker. Windows C compilation
explicitly selects the CLI's build target, including when Clang itself runs
under x64 emulation on an ARM64 host. Native builds embed a runtime built for
the CLI's target. NASM is unnecessary for the portable backend.

## Explicit targets and cross-compilation

`--target` selects a target explicitly and always uses the portable backend.
This mode uses Clang (or a Clang-compatible `ADAMANTIUM_CC`), passing the full
target triple. `--emit` accepts `c`, `object`, or `executable` (the default).
Artifacts go into `target/<triple>/`, independently of the host platform.
For example:

```sh
adamantium build . --target aarch64-unknown-linux-gnu --emit object
adamantium build . --target aarch64-pc-windows-msvc --emit object
adamantium build . --target aarch64-apple-darwin --emit c
```

Object generation requires no target runtime or system headers: Clang's
freestanding headers provide the fixed-width types. Executable generation for
a foreign target requires a matching runtime static library, target system
libraries, and a cross-linker/sysroot. The compiler deliberately never links
foreign objects against its embedded host runtime. Set:

* `ADAMANTIUM_RUNTIME`: path to `libadamantium_runtime.a` or
  `adamantium_runtime.lib`, built from the same compiler source/version for the selected triple.
* `ADAMANTIUM_RUNTIME_LIBS`: the target runtime's `native-static-libs` flags
  reported by `cargo rustc --manifest-path crates/adamantium-runtime/Cargo.toml
  --release --target <triple> -- --print native-static-libs` (may be empty).
  This variable is split on whitespace. Resolve bare auxiliary archives such as
  `windows.*.lib` to accessible full paths without spaces; a sysroot alone does
  not resolve those Clang input files. Target SDK libraries must also be
  accessible to the selected linker.
* `ADAMANTIUM_SYSROOT`: optional target SDK/sysroot for compilation and linking.

Cross-linking uses the selected Clang driver, with LLD for Windows. The required
SDK and runtime are not downloaded automatically. `--emit c` also permits
integration with other C toolchains without a built-in target driver.

## ABI and verification

Each runtime value occupies 16 bytes, represented by two 64-bit words. Generated
C statically checks the sizes of Value, evaluation requests, argument specs and
package requests. All calls to the Rust runtime use its exported C ABI; the C
compiler owns register assignment, stack alignment and symbol decoration.
Runtime roots are registered for each function; temporary storage is reused and
cleared at statement boundaries, including after caught errors.
Portable CLI builds embed package WASM bytes in the generated object, so package
calls do not retain build-machine filesystem paths. Legacy NASM builds keep the
path-based package ABI. Cross-link runtimes must support the embedded-package
source flag introduced with this backend.

Integration tests run the full language conformance suite with NASM deliberately
unavailable, test runtime arguments and caught errors at all optimization levels,
and inspect machine identifiers in real ARM64 ELF, COFF and Mach-O objects.
The ARM64 workflow runs language programs on native Linux ARM64, Windows ARM64
and Apple Silicon runners. CI results are required before treating those native
platforms as release-validated. The older `emit_llvm_arm64` core-IR smoke emitter
remains a separate limited test path; it is not the full language backend.

Portable ARM64 toolchain archives are not yet shipped. Existing packaging smoke
archives check layout and executability, but do not bundle Clang, SDKs or linkers.

## Portable Linux distribution

### Linux musl source builds

Build the musl CLI with NASM and a musl C toolchain installed:

```sh
rustup target add x86_64-unknown-linux-musl
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=musl-gcc \
  cargo build --locked --release -p adamantium-cli --target x86_64-unknown-linux-musl
ADAMANTIUM_LINKER=musl-gcc target/x86_64-unknown-linux-musl/release/adamantium run
```

On a native musl system (for example Alpine), the default `cc` can be used.
The musl CLI embeds a musl runtime and links generated programs statically.
The GNU CLI continues to use glibc; libc selection follows the CLI build target
and cannot be changed through `ADAMANTIUM_LINKER` alone.

`linux_portable_x86_64.zip` contains the Adamantium CLI, NASM, and Zig's linker
toolchain. The CLI discovers both tools relative to its own executable. The
packaging smoke test removes system compiler tools from `PATH`, creates a new
project, compiles it, and runs the resulting ELF executable before publication.

A build profile in `settings.toml` can select several targets and an artifact directory.

```toml
[dev]
compileto = ["linux-x86-64-gnu", "win11-x86-64"]
compiled_assets_dir = "artifacts"
```

Use `["auto"]` for the host. Each target gets a directory named for its canonical triple under the artifact directory (default `target`). Explicit CLI target selection takes precedence. The compiler shares semantic analysis and optimized IR between targets. Use `--emit object` to cross-compile without a foreign runtime. Linking executables still requires a compatible runtime and linker for each target.
