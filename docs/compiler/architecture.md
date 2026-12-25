# Compiler architecture

Adamantium is organized as a Rust workspace with a CLI and focused compiler crates. The current compilation path is:

This is the starting document for contributors changing compiler behavior. The
[contributor guide](contributor-guide.md) maps common tasks to crates and test
commands, while [phase contracts](phases.md) define the invariants exchanged by
each stage.

```text
CLI and project loading
        |
lexer -> tokens
        |
parser -> AST
        |
name resolution -> SymbolId / DefId / LocalId
        |
type checking -> canonical TypeId
        |
HIR -> MIR -> target-independent IR
        |
NASM (x86-64) or C11 (portable) generation
        |
NASM or C compiler, then platform linker
        |
native executable
```

The pipeline has three ownership zones:

| Zone | Responsibility | Must not do |
| --- | --- | --- |
| Frontend | Turn source into spanned, resolved, typed meaning | Select registers or invoke native tools |
| Middle end | Lower HIR through MIR into target-independent IR and optimize it | Parse source text or depend on an OS ABI |
| Backend and runtime | Select instructions, adapt platform ABIs, assemble, link, and execute runtime services | Reinterpret language syntax or type rules |

The current production implementation is transitional. Focused crates define
and test the intended boundaries, while mature language parsing, checking, and
x86-64 generation still live partly inside `adamantium-cli`. New work should
move data through crate APIs rather than adding another cross-layer dependency.

Parsing uses recursive descent for declarations, functions, classes, traits,
enums, and statements. Every expression is delegated to one Pratt parser with
central prefix, infix, and postfix parselet definitions. Calls, indexing, and
member access are postfix parselets; arithmetic, comparisons, logic, and
assignment are infix parselets. This keeps precedence and associativity in one
place as the operator set grows.

`adamantium-cli` currently owns the mature parser, semantic checker, and NASM generator while their public crate APIs are stabilized. The checker lowers parsed syntax into `adamantium_ir::typed::Program<Type, Value>`. `adamantium-ir` owns the target-independent control-flow, expression, class, package-call, and operator representation. It has no dependency on the parser or a native backend.

The NASM generator and the portable C11 generator consume this shared typed IR.
The latter lives in `adamantium-codegen::portable` and does not depend on parser
syntax, x86 registers or the host ABI. `adamantium-codegen::target` models
architecture and operating system explicitly. The CLI owns tool invocation,
embedded package inputs, runtime selection and linking. See
[compilation targets](../TARGETS.md) for cross-compilation requirements.

NASM was chosen for the first backend because its textual x86-64 output is easy
to inspect, snapshot, and diagnose while language semantics are changing. It
also makes stack layout, register selection, and Windows/System V calling
conventions explicit. The linker remains a separate phase so code generation
can be tested without producing an executable. The portable path delegates instruction selection and platform calling
conventions to Clang/GCC. The limited core-IR LLVM smoke emitter is separate
from full typed-language code generation.

## Crate contracts

| Crate | Accepts | Produces | May depend on |
| --- | --- | --- | --- |
| `adamantium-lexer` | UTF-8 source | tokens or lexical errors | no compiler layer |
| `adamantium-parser` | tokens and source map | AST or parse errors | lexer, AST |
| `adamantium-semantics` | AST | resolved HIR and diagnostics | parser, HIR, canonical types |
| `adamantium-hir` | resolved language concepts | definitions using stable IDs | spans, canonical types |
| `adamantium-mir` | typed HIR | explicit control-flow operations | HIR, canonical types |
| `adamantium-lowering` | HIR or MIR | the next representation | HIR, MIR, IR |
| `adamantium-ir` | lowered operations | target-independent backend IR | spans, canonical types |
| `adamantium-codegen` | IR and optional WASM assets | assembly, C11 or core LLVM smoke IR | IR, canonical types |
| `adamantium-fmt` | source text | deterministic formatted source | no semantic layer |
| `adamantium-lsp` | JSON-RPC/LSP values | protocol capabilities and wire types | shared compiler APIs only |
| `adamantium-stdlib` | typed host-service requests | values or structured errors | no compiler layer |

Backends must not depend on the parser, AST, name resolution, or source text.
Every representation that survives a lowering boundary carries its original
`Span`. Human-readable names are interned once and referenced by `SymbolId`;
definitions and locals use `DefId` and `LocalId`. Types are interned once and
referenced by `TypeId`.

`Span` uses byte offsets into the original UTF-8 source. Tokens, identifiers,
AST expressions, resolved definitions, HIR definitions, MIR instructions and
IR instructions retain that span. Program nodes retain the complete source
span. Synthetic instructions use an empty span at the source location where
they are inserted, rather than the unrelated `0..0` default. Code generation
keeps an instruction-to-span map next to the emitted assembly so backend and
runtime diagnostics can still identify the originating source construct.

The exact input, output, invariants, and responsibilities of every stage are defined in [Compiler phase contracts](phases.md).

The generated program boundary, value ABI, allocation policy, error state, and
WASI isolation model are defined in [Runtime architecture](runtime.md).

## Workspace direction

The workspace contains focused crates including `adamantium-cli`, `adamantium-lexer`, `adamantium-parser`, `adamantium-ast`, `adamantium-semantics`, `adamantium-types`, `adamantium-diagnostics`, `adamantium-ir`, `adamantium-codegen`, `adamantium-nasm`, `adamantium-linker`, `adamantium-runtime`, `adamantium-project`, `adamantium-packages`, `adamantium-wasm`, `adamantium-testing`, `adamantium-stdlib`, `adamantium-fmt`, and `adamantium-lsp`.

Crates should be extracted only after the corresponding in-crate API has a clear input, output, ownership model, and diagnostic boundary. This avoids cyclic dependencies and prevents internal data structures from becoming public APIs accidentally.

Recommended extraction order:

1. AST and shared source locations.
2. Lexer and parser.
3. Diagnostics and type representation.
4. Semantic analysis.
5. Code generation, NASM invocation, and linking.
6. Project, package, WASM, and testing services.
7. Formatter, standard library, and LSP protocol and transport.

Architecture metrics and conservative generated predicate extraction are described
in [Architecture analysis](architecture-analysis.md).

The [diagnostic architecture and UI testing guide](diagnostics.md) describes
source spans, structured edits, rendering, applicability and snapshot testing.

## Optional lifecycle calls

Typed `Construct` stores `Option<String>` for the initialization hook. `None`
means field initialization alone; it never names a synthetic function. Semantic
analysis resolves declared hooks to their actual function names and omits truly
empty bodies after decorator expansion. Backend call graphs and the IR verifier
visit only present hooks. NASM, C11 and the isolated async interpreter initialize
all fields before invoking a present hook. Allocation, field cloning and GC-root
handling are retained when the hook is absent.

## Structured diagnostics

`--message-format=json` selects version 1 newline-delimited diagnostic records on
stderr. The shared renderer preserves primary/secondary byte spans and emits
zero-based UTF-16 ranges, notes, help, and suggestion edits directly from the
compiler diagnostic model. Color escapes and the human abort summary are omitted.
Legacy string-only project/toolchain errors receive a structured fallback;
these may lack precise spans. Status messages and timing output are not a JSON
build-event protocol. See [diagnostic protocol](diagnostic-protocol.md).

## Guarded match lowering

AST match patterns retain a separate optional guard. Unguarded matches keep the
existing typed match representation. Matches containing guards lower to an
initialized temporary and ordered conditional branches using existing
short-circuit boolean IR. Only unconditional patterns establish coverage. This
keeps scrutinee evaluation, guard side effects, and fallthrough identical across
NASM, C11 and async worker interpretation without introducing a second runtime
pattern evaluator. The temporary is an ordinary typed slot seen by GC/liveness
and optimizer visitors.

## Automatic ownership inference

The mature checker validates possible offset origins with forward CFG data flow,
then runs `mature/aom.rs` after async validation. Backward fixed-point liveness
infers Class/List transfers and last-use root releases through `Move` and
`Release` typed IR instructions. Visitors, optimizer effects, slot validation,
NASM/C11 generators and the owned async interpreter understand both operations.
No allocator or source ownership syntax is added.

Native emitters derive read-only function summaries and exclusive argument plans
from the final emitted IR. Exclusive plans require a dead unpinned source and
no overlapping argument slot. Optional aggregate captures and opaque effects
exclude unsafe elision. Catch boundaries clear temporary roots on both success
and failure; full exceptional CFG edges remain outstanding. See the
[memory model](../MEMORY_SAFETY.md#automatic-ownership-management-foundational-subset)
for current coverage and limitations.

## Verified deterministic allocation scopes

`mature/aom/scopes.rs` verifies the default nontracing subset over the existing typed
IR and slot identities. Loop-carried scalar List trees use a static independence
proof and immediate typed replacement; other escaping loop values remain rejected. Try regions instead compute the heap slots
observable outside the region and promote their current graphs on both exits.
Heap-valued function results similarly promote before function cleanup.
Fresh independent local classes permit scalar List field replacement. Other
heap field writes and unknown opaque operations remain rejected. Typed class
metadata now carries removal hook symbols; both backends emit ABI thunks and
register lifecycle obligations with the existing allocation owners. This conservative region
check does not replace the existing CFG liveness or general reference analysis.

Both native generators carry allocation markers through their existing loop and
error target stacks. Normal/error function exits, break/continue and caught
failure paths unwind the appropriate markers. The runtime journals allocations
in the existing registry and destroys actual backing owners at region exits.
No second allocator, tracing algorithm, source ownership syntax or GC root frame
is introduced. Compatibility modes and async interpretation remain available.

Configuration resolution defaults to `ownership` before profile inheritance and
CLI overrides are applied. Build and legacy analysis/emission entry points use
the resolved memory mode, so no-file projects, `check`, project tests and `run`
reach the same verifier/backend choice. Explicit `normal` and `none` select
compatibility paths. Low-level IR emission APIs still require callers to select
an emitter appropriate to their already-validated input; they do not resolve
project configuration or bypass source ownership verification in the CLI.

Lifecycle cleanup keeps ending scopes active while callbacks run, then releases
backing owners. The optimizer treats hook metadata as a reachability root and
preserves resource-bearing constant branch boundaries. `branch_promotions` and
`try_promotions` account for implicit results as well as explicit slot uses.
General escaping references still need heap-stable reference cells and complete
interprocedural lifetime contracts; no source ownership annotations are added.

Non-repeated synchronous heap field stores use a typed ownership write barrier.
A transitive call graph marks repeated contexts, including method calls and
implicit lifecycle dispatch; unproved repeated/shared writes stay rejected.
`borrowed_class_roots` defers explicit binding-removal callbacks for optional
captures and disconnected aliases. The registry tracks generation-tagged
parent-before-field dependencies and drains callback-created obligations before
freeing backing storage. No new tracing collector is introduced.

Eager List replacement additionally proves independence from for-each collection
pointers and from writes nested inside index/value evaluation. These temporary
loan constraints pin reclamation eligibility, rather than changing general move
inference or introducing copies. Lifecycle return transactions track callback
mutations and publications using generation-tagged owner records.

Async images use `scopes::worker_image` to lower the existing region observation
plans into Release suffixes, interpreted as finally cleanup on every block exit.
Worker snapshot objects keep their lifecycle obligation with their existing Arc
owner; cancellation drops futures synchronously and cannot interrupt removal.
Native class thunk registration transfers exported obligations back to the same
native ownership registry. No native addresses enter worker values.

Reference call contracts are inferred in
`adamantium-semantics/src/mature/aom/lifetimes.rs`. Summaries carry possible
reference-parameter origins across ordinary calls and recursive components;
forward CFG states preserve branch/loop origins and removed targets. This uses
existing typed IR storage identities and the scalar offset ABI. It does not
make stack storage heap-stable. Unknown provenance and unsupported exceptional
contracts fail validation. Native replacement plans also recognize mutable
scalar List parameters supplied by independent copies or exclusive loans. Both
backends retire dead exclusive caller roots after staging their values.
