# Code generation

`adamantium-codegen/src/codegen` converts `adamantium_ir::typed::Program<Type, Value>` into x86-64 NASM source. It does not parse source text or resolve names. Typed IR operators and instructions are target-independent; register selection, stack layout, calling conventions, and assembly syntax belong to the backend.

```text
codegen/
|-- mod.rs            shared generator state and public entry export
|-- assembly.rs       labels, slots and basic assembly emission
|-- expressions.rs    expression dispatch
|-- statements.rs     statement dispatch
|-- classes.rs        class construction, fields, methods and copying
|-- lists.rs          recursive List copies and bounds checks
|-- control_flow.rs   branches, loops and match lowering
|-- operators.rs      unary, binary, logical and comparison operators
|-- runtime_calls.rs  runtime requests, printing and function calls
|-- functions.rs      function frames and saved calls
`-- entry.rs          CLI entry point, data section and platform adaptation
```

Every Adamantium value occupies a 16-byte slot. The generator tracks temporary slots and calculates the largest stack frame used by each function. Typed expressions leave their value in `rax` and `rdx`. Runtime failures branch to the active error target.

Windows, Linux, and Intel macOS share generated logic. `entry.rs` maps runtime calls to System V ABI wrappers for Linux and macOS. Platform-specific assembly remains in `adamantium-codegen/src/runtime-windows.asm`, `adamantium-codegen/src/runtime-linux.asm`, and `adamantium-codegen/src/runtime-macos.asm`.

Expression and statement modules dispatch typed IR nodes to focused lowering modules. Runtime request layout remains in `runtime_calls.rs`, while target-specific call-name and ABI adaptation remains in `entry.rs` and the platform runtime assembly files.

## LLVM ARM64 boundary

The LLVM backend should accept the same typed `Program` used by NASM and lower it to LLVM IR. It must not import parser AST types. Target triples, data layouts, ABI lowering, object emission, and linker selection stay outside `adamantium-ir`. This keeps semantic behavior shared while allowing Windows ARM64 and Linux ARM64 to use their platform ABIs.

## Standalone x86-64 output

With NASM assembly optimization enabled (the existing `peephole` setting), the
backend first checks the optimized entry function against a closed subset:
constant string prints, no-ops, return, and constant `exit` codes. The entry must
have no parameters or result. Other operations retain the runtime backend.
Unused functions do not prevent standalone output; frontend optimization still
owns reachability, inlining, and constant propagation.

Eligible programs link without the Adamantium runtime. Platform emission is
separate from subset analysis:

| Target | Entry | Output and termination | Linked libraries |
| --- | --- | --- | --- |
| Linux | `_start` | Linux `write` and `exit` syscalls | None |
| Windows | `main` (explicit PE entry) | `GetStdHandle`, `WriteFile`, `ExitProcess` | `kernel32` |
| macOS | `_main` | `write`, `_exit`, `signal`, `__error` | `libSystem` |

Byte lengths, partial-write handling and the existing runtime's CRLF convention
are preserved. Linux and macOS retry interrupted writes and ignore SIGPIPE, as
Rust startup does. Windows configures UTF-8 console output as the runtime entry
does, honors redirected stdout, and handles a missing stdout handle as an empty
sink. Output failure exits with status 2. Windows messages exceeding the DWORD
write-length limit retain the runtime backend.

There are no language value slots, GC roots or ABI adapters. Linux needs no
stack frame. Windows reserves only ABI shadow space and its write-count output;
macOS aligns the stack for libSystem calls. Neither needs stack probes or value
frame zero-initialization. System libraries on Windows and macOS are OS services,
not the Adamantium runtime.

Optimized parameterless runtime entries also skip CLI parsing. Such entries,
including standalone executables, ignore supplied arguments rather than issuing
the parser's unknown-argument warnings. Parameterized entries keep the parser.
Optimized output retains only referenced ABI adapters and their external
symbols. With collection disabled, NASM output removes GC calls, external
symbols and adapters. Collection-enabled runtime programs retain their roots and
safepoints. The portable C backend, including ARM64 targets, keeps its existing
runtime-based path.

The production x86-64/AMD64 backend is exposed as `adamantium_codegen::x86_64`;
optimization passes are exposed as `adamantium_codegen::optimizer`. Both are
owned by the library and consumed by the CLI.
