# Compiler diagnostics

Adamantium uses `adamantium-diagnostics::Diagnostic` across compiler phases.
A diagnostic contains a stable code, severity, stage, primary label, secondary
labels, notes, help, and structured suggestions. Detection belongs to the
lexer, parser or checker. `Renderer` borrows the original source and renders
these values independently of detection. Rendering does not parse source.

## Source locations

`Span` is a half-open **UTF-8 byte** range (`start..end`). An insertion has
`start == end`; a deletion has an empty replacement. Offsets always refer to
the original source, before any edits. Do not count characters to build byte
spans. The shared lexer and mature frontend lexer both retain original byte
spans. The mature frontend's `Position` also retains its module identity.
Expression locations survive parsing through `Expr::Spanned`; the checker
records the innermost failing expression before legacy error propagation.
Aliases retain the declaration of their lexical name separately from their
shared storage slot.

A renderer indexes lines once and can render a batch of diagnostics for that
file. Columns and underline widths use terminal cell widths, including wide
Unicode characters, combining marks, and four-column tab stops. CRLF source
is supported. Multiline labels render each covered line. Primary labels use
`^`, secondary labels use `-`. Invalid externally supplied spans are not sliced.
Source snippets and diffs neutralize terminal control characters.

## Adding diagnostics and suggestions

Create a diagnostic at the point where the compiler knows what is wrong:

```rust,ignore
let diagnostic = Diagnostic::at_stage(
    Stage::NameResolution,
    Severity::Error,
    "E201",
    format!("cannot find value `{name}` in this scope"),
    name_span,
)
.with_secondary(declaration_span, "declared here")
.with_note("names are resolved in the current lexical scope");
```

A suggestion describes **edits**, not a manually constructed replacement
program. All edits in one suggestion form one atomic change:

```rust,ignore
let suggestion = Suggestion {
    message: "add a semicolon".into(),
    applicability: Applicability::MachineApplicable,
    edits: vec![Edit {
        span: Span::empty_at(previous_token.span.end),
        replacement: ";".into(),
    }],
};
let diagnostic = diagnostic.with_suggestion(suggestion);
```

Use the parser's consumed-token location, including closing parentheses.
An AST's inner expression span need not include its parentheses. Never infer
safe repairs from error-message text. For name suggestions, use candidates
from the resolver's current scope; suppress ambiguous equally close matches.

Applicability is one of:

| Value | Meaning |
| --- | --- |
| `MachineApplicable` | Safe to apply automatically |
| `MaybeIncorrect` | A plausible change requiring inspection |
| `HasPlaceholders` | The replacement needs user-supplied content |
| `Unspecified` | Safety is unknown |

`Suggestion::apply` explicitly applies a selected suggestion to an in-memory
copy. `apply_machine_applicable(source, suggestions)` applies only safe edits,
validates all selected edits before producing output, and rejects invalid
ranges, UTF-8 splits, overlaps, and ambiguous edits at the same offset.
Edits are applied against the original offsets in one forward pass. Neither
API writes files. Ordinary compilation never changes a source file.

Diff previews copy only the affected source region. Removed lines are red,
added lines are green, and aligned unchanged lines remain uncolored. A preview
can contain insertions, deletions, replacements, or multiple edits and lines.
Delimiter repairs are deliberately `MaybeIncorrect`: the intended nesting or
insertion point can be ambiguous.

## Diagnostic codes

Existing `E`/`W` prefixes are retained. The codes below are stable identifiers;
add a new code rather than repurposing an existing one. Reference a code in a
UI `.diagnostics` snapshot or an API assertion and document it here.

| Code | Meaning |
| --- | --- |
| `E100` | Lexical failure; legacy syntax fallback |
| `E110` | Recovering parser error: missing expression or invalid delimiter |
| `E111` | Missing statement semicolon |
| `E112` | Unexpected statement semicolon |
| `E113` | Missing variable name before `=` |
| `E114` | Foreign declaration or syntax pattern with an Adamantium learning hint |
| `E200` | Legacy name/access resolution failure |
| `E201` | Undefined variable |
| `E202` | Duplicate variable declaration in the same scope |
| `E300` | Type checking failure |
| `E400` | Project configuration failure |
| `E500` | Native toolchain failure |
| `E900` | Compiler invariant failure |
| `W001` | Unreachable code after termination |
| `W002` | Unused variable or parameter |
| `W003` | Unused function |
| `W004` | Deprecated `disconect` spelling |

Lexical errors include unsupported characters, numeric literals, strings,
escapes, and block comments. Parser recovery checks missing operands and
mismatched/unclosed parentheses, brackets and braces. Missing-semicolon
suggestions use expression parsing in preflight where supported and the
mature parser's actual statement boundary otherwise. Semantic checks retain
existing scope, initialization, access, argument, generic and type rules.
The implementation does not introduce language features to produce diagnostics.

## CLI

```sh
adamantium --color auto check .
adamantium check . --color never
adamantium --color=always build .
```

`auto` uses stderr terminal detection and honors `NO_COLOR` and
`ADAMANTIUM_NO_COLOR`. `always` forces ANSI colors; `never` disables them.
`--no-color` remains supported. Put compiler color options **before `run`**;
arguments after `run` are preserved as program arguments, including `--color`.
Warnings also use the source renderer and color policy.

`adamantium_cli::diagnose_input(source, professional)` exposes the single-source
frontend without I/O: success contains structured warnings; failure contains
structured diagnostics plus preserved legacy failure text. Parser compatibility
entry points retain their previous string-error API. The project CLI retains
module identity when rendering parser and type errors.

## UI tests

The harness is `crates/adamantium-cli/tests/ui.rs`; cases live in
`crates/adamantium-cli/tests/ui/<case>/` and use the `.ad` extension:

```text
input.ad
expected.stderr
expected.stdout
expected.diagnostics
expected.fixed.ad       # required by run-fix cases
```

The harness runs the real CLI against a temporary project and compares complete
stderr/stdout snapshots. A second structured report checks severity, code,
message, byte span, applicability and replacement edits through the compiler
API. Full stderr snapshots also verify source columns, caret placement,
secondary labels, notes, help and diff lines. Paths are normalized to `$DIR`;
fixtures use LF endings for deterministic byte offsets.

Run or explicitly regenerate snapshots:

```sh
cargo test -p adamantium-cli --test ui
ADAMANTIUM_BLESS=1 cargo test -p adamantium-cli --test ui
# Review the snapshot diff, then run again without ADAMANTIUM_BLESS.
```

Ordinary execution never updates snapshots. Missing snapshots fail, including
missing snapshots whose expected contents would be empty. Mismatches show the
changed lines and both expected and actual output.

Annotations are interpreted by the harness, not by the language:

```adamantium
//@ run-fix
fun main() {
    var _value = 10
//~^ ERROR expected `;` after variable declaration
}
```

`//~ ERROR message` associates with its own line; `//~^ ERROR message` associates
with the previous line. Supported kinds are `ERROR`, `WARNING`, `NOTE`, `HELP`,
and `SUGGESTION`; messages must match exactly. Annotated cases also check the
number of emitted errors. Use `//@ check-pass` for successful compilation with
warnings. Snapshot comparison catches unexpected output for every case.

`//@ run-fix` gathers machine-applicable edits, applies them to a temporary
copy, checks `expected.fixed.ad`, recompiles with the real CLI, and verifies
that the repaired diagnostic code disappeared. The input fixture is never
rewritten. Core edit-engine tests additionally reject conflicting, overlapping,
out-of-bounds and non-UTF-8 edits. Use `cargo test -p adamantium-diagnostics`
for rendering and edit-engine unit tests.

The harness follows the Rust compiler guide's
[UI snapshot and fix testing](https://rustc-dev-guide.rust-lang.org/tests/ui.html)
and [test directives](https://rustc-dev-guide.rust-lang.org/tests/directives.html),
using an explicit environment variable as the local `--bless` equivalent.

## Current boundaries

Recovery can emit multiple independent lexical/grammar errors. The mature
semantic parser and type checker still stop at the first semantic failure.
Some legacy parser/type/toolchain errors retain string-based compatibility
adapters and broad codes; not every legacy error has a replacement suggestion.
Labels within a diagnostic currently refer to a single file; cross-file
secondary labels need a file-aware label model. There is no JSON CLI format or
on-disk automatic-fix command; structured diagnostics and in-memory fixes are
available through the APIs above. Type aliases, access checks, and generics
keep their existing validation rules and do not receive speculative fixes.

## Foreign language suggestions

The shared frontend recognizes unambiguous foreign declaration patterns and
reports `E114`, with a source-spanned, review-required suggested edit. Existing
errors at the same location are enriched rather than duplicated. These hints do
not add grammar or compatibility modes. The existing diagnostic renderer handles
carets, source lines, and red/green diff previews (when colors are enabled).

| Origin | Recognized pattern | Adamantium hint |
| --- | --- | --- |
| Rust | `let name = ...`, `let mut name = ...`, `fn name(...)` | `var`, `var` (changeable by default), `fun` |
| Python | `def name(...)` | `fun` (signature and body still require review) |
| Java | `public` / `private` before `class`, `fun`, or `var` | `pub` / `priv` |
| JavaScript, TypeScript | `let name = ...`, `const name = ...`, `function name(...)` | `var`, `var static`, `fun` |
| Go | `func name(...)`, `name := ...` | `fun`, `var name = ...` |
| C++ | `auto name = ...` | `var` |
| Lua | `local name = ...`, `function name(...)`, `local function name(...)` | `var`, `fun` (private by default) |
| Zig | `const name = ...`, `fn name(...)`, `pub fn name(...)` | `var static`, `fun`, `pub fun` |
| Rust | `println!("plain text");` | `print.newline("plain text");` |

Detection uses lexer tokens at declaration boundaries, so strings, comments,
member names, calls, and ordinary identifier uses are not matched. Recognized
foreign words remain legal identifiers wherever the language already permits
them. Rust printing hints exclude formatting, captures, escape sequences, and
multiple arguments. Lexical errors take precedence over these optional hints.

Every edit has `MaybeIncorrect` applicability and is excluded from automatic
machine-applicable fixes. Changing a declaration keyword does not translate its
parameters, body, lifetime, ownership, or collection behavior.

Hints are enabled by default. In `settings.toml` or `Adamantium.toml`, configure:

```toml
[diagnostics]
foreign_language_suggestions = false
```

This controls project builds and `check`. Library callers can use
`frontend_diagnostics_with_options` with `FrontendOptions` to disable hints.
The ordinary parser and semantic checks still reject foreign syntax.

The language inventories and token context checks live in
`crates/adamantium-compiler/src/foreign_languages.rs`. Add rules there, together
with positive and false-positive regression cases. Do not map words already
accepted by Adamantium (`class`, `self`, `static`, `None`, `enum`, `implements`,
`async`, and `await`), or rewrite unresolved values/calls without scope evidence.
List `append`/`push` rewrites are intentionally absent: Adamantium Lists do not
provide either operation. Similarly, foreign collection constructors, interfaces,
inheritance, `void`, optional constructors, concurrency, error handling, and
compile-time constructs have no verified behavior-preserving token substitution.
