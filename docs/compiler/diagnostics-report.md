# Diagnostics implementation report

## Result and architecture

Extended the existing diagnostic crate instead of replacing the compiler pipeline.
Diagnostics now carry Error/Warning/Note/Help severity, stable codes, stage,
primary/secondary labels, notes, help, suggestions, byte-range replacement edits,
and explicit applicability. The shared renderer borrows source, indexes lines,
handles multiline labels, Unicode terminal widths, tabs and CRLF, and renders
colored source-edit diffs independently of error detection.

The mature lexer retains byte spans and module identity. Parsed expressions
retain their source positions, and type checking captures the innermost failing
expression. Alias declaration locations are tracked independently of shared
storage slots. Module loading preserves structured lexical failures; parser and
type errors retain their owning file. Warnings use the shared renderer and
cached per-module line indexes. CLI color controls support auto/always/never,
retain --no-color and environment settings, and preserve run-program arguments.
Compilation errors include an emitted-error summary.

## Diagnostic coverage

- Lexical: unsupported characters, numeric literals, strings, escapes and comments.
- Parsing: missing operands, unclosed/mismatched delimiters, missing semicolons,
  extra semicolons, missing variable names; existing declaration/token validation.
- Semantics: undefined variables with scope-aware typo candidates, duplicate
  declarations with original labels; existing function, argument, scope,
  initialization, access and generic checks retained.
- Types: actual expected/found types, full failing-expression spans, correct
  imported-module attribution; existing operation, assignment and return checks.
- Warnings: unreachable code, unused bindings/parameters/functions and deprecated
  alias spelling.

## Suggestions and fixes

Contextual suggestions insert semicolons, delete extra semicolons or unexpected
closing delimiters, insert missing closing delimiters, replace similar variable
names, replace deprecated spelling, and supply explicit name placeholders.
General edit APIs support whole-expression replacements, multiple edits and
multiple lines. Applicability distinguishes MachineApplicable, MaybeIncorrect,
HasPlaceholders and Unspecified. Automatic application selects only
MachineApplicable edits, validates the entire selected edit set, and rejects
invalid UTF-8 boundaries, out-of-bounds ranges, overlaps and conflicts.
Ordinary compilation never edits source files; fixes are applied in memory.

## Testing infrastructure and counts

40 new Rust test functions; 25 UI cases, including 5 run-fix cases.
The real CLI runs against temporary projects. Exact stderr/stdout snapshots and
structured metadata snapshots verify messages, severity, code, byte spans,
source columns, carets, labels, suggestions, applicability, ordering and counts.
Annotations support ERROR, WARNING, NOTE, HELP and SUGGESTION with line association.
ADAMANTIUM_BLESS=1 explicitly regenerates snapshots; ordinary tests do not write
snapshots. Run-fix cases compare fixed source, compile it again, and check that
the targeted diagnostic disappeared. Fixtures stay untouched. Input/snapshot line
endings and temporary paths are normalized for portability.

## Verification actually executed

| Check | Result |
| --- | --- |
| `cargo test --workspace --all-features` | PASS: 505 passed, 0 failed, 10 ignored |
| `cargo test -p adamantium-cli --test ui` | PASS; also included in full workspace run |
| Explicit snapshot regeneration followed by ordinary verification | PASS |
| Five automatic-fix cases | PASS; fixed copies compiled and snapshots matched |
| Focused lexer/parser/type/rendering/edit tests | PASS after their failing-test cycles |
| Applicability mutation check | Reversing the filter failed the uncertainty test; restored implementation passed |
| `cargo fmt --all -- --check` | PASS |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | PASS |
| `cargo build --workspace --release` | PASS |
| `git diff --check` | PASS |
| `cargo audit` | UNAVAILABLE: cargo-audit is not installed |

The workspace run covers existing valid-program behavior, native/portable
language conformance, invalid programs, new diagnostics and UI tests. Existing
ignored tests remain ignored; none were newly disabled. Cargo prints an existing
unused workspace license-file manifest warning. No commit or push was created.

## Known limitations

The mature semantic parser and checker still stop at the first semantic failure;
lexical/grammar recovery emits multiple independent errors. Some legacy errors
retain string compatibility adapters and broad codes. A diagnostic's secondary
labels currently share its primary file. No JSON CLI format or on-disk fix command
was added; structured reports and in-memory edit APIs are available. Not every
legacy diagnostic has a suggestion, and uncertain repairs are not automatically
applied. Windows/macOS portability is handled in the harness but was not executed
on those platforms in this Linux session. Dependency auditing could not run.

The architecture, code catalog, examples, CLI usage and UI test instructions are
in [diagnostics.md](diagnostics.md).

## Proposed commit message

`feat(diagnostics): add structured fixes and compiler UI tests`

## Files changed

The complete manifest below includes the source changes, documentation and all
25 input/snapshot cases. Existing syntax test expectations were updated for the
specific missing-semicolon code and clean location rendering; semantic AST shape
tests retain their original assertions through a test-local metadata normalizer.

- `.gitattributes`
- `Cargo.lock`
- `crates/adamantium-cli/Cargo.toml`
- `crates/adamantium-cli/src/diagnostics.rs`
- `crates/adamantium-cli/src/lib.rs`
- `crates/adamantium-cli/src/main.rs`
- `crates/adamantium-ast/src/mature.rs`
- `crates/adamantium-parser/src/mature/diagnostics.rs`
- `crates/adamantium-parser/src/mature/lexer.rs`
- `crates/adamantium-parser/src/mature/mod.rs`
- `crates/adamantium-parser/src/mature/parser.rs`
- `crates/adamantium-parser/src/syntax_tests.rs`
- `crates/adamantium-semantics/src/mature.rs`
- `crates/adamantium-codegen/src/typed_tests.rs`
- `crates/adamantium-cli/tests/diagnostics.rs`
- `crates/adamantium-cli/tests/ui.rs`
- `crates/adamantium-cli/tests/ui/alias_typo/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/alias_typo/expected.stderr`
- `crates/adamantium-cli/tests/ui/alias_typo/expected.stdout`
- `crates/adamantium-cli/tests/ui/alias_typo/input.ad`
- `crates/adamantium-cli/tests/ui/deprecated_spelling/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/deprecated_spelling/expected.fixed.ad`
- `crates/adamantium-cli/tests/ui/deprecated_spelling/expected.stderr`
- `crates/adamantium-cli/tests/ui/deprecated_spelling/expected.stdout`
- `crates/adamantium-cli/tests/ui/deprecated_spelling/input.ad`
- `crates/adamantium-cli/tests/ui/duplicate_alias/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/duplicate_alias/expected.stderr`
- `crates/adamantium-cli/tests/ui/duplicate_alias/expected.stdout`
- `crates/adamantium-cli/tests/ui/duplicate_alias/input.ad`
- `crates/adamantium-cli/tests/ui/duplicate_declaration/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/duplicate_declaration/expected.stderr`
- `crates/adamantium-cli/tests/ui/duplicate_declaration/expected.stdout`
- `crates/adamantium-cli/tests/ui/duplicate_declaration/input.ad`
- `crates/adamantium-cli/tests/ui/extra_semicolon/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/extra_semicolon/expected.fixed.ad`
- `crates/adamantium-cli/tests/ui/extra_semicolon/expected.stderr`
- `crates/adamantium-cli/tests/ui/extra_semicolon/expected.stdout`
- `crates/adamantium-cli/tests/ui/extra_semicolon/input.ad`
- `crates/adamantium-cli/tests/ui/invalid_arguments/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/invalid_arguments/expected.stderr`
- `crates/adamantium-cli/tests/ui/invalid_arguments/expected.stdout`
- `crates/adamantium-cli/tests/ui/invalid_arguments/input.ad`
- `crates/adamantium-cli/tests/ui/invalid_cast/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/invalid_cast/expected.stderr`
- `crates/adamantium-cli/tests/ui/invalid_cast/expected.stdout`
- `crates/adamantium-cli/tests/ui/invalid_cast/input.ad`
- `crates/adamantium-cli/tests/ui/invalid_character/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/invalid_character/expected.stderr`
- `crates/adamantium-cli/tests/ui/invalid_character/expected.stdout`
- `crates/adamantium-cli/tests/ui/invalid_character/input.ad`
- `crates/adamantium-cli/tests/ui/invalid_escape/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/invalid_escape/expected.stderr`
- `crates/adamantium-cli/tests/ui/invalid_escape/expected.stdout`
- `crates/adamantium-cli/tests/ui/invalid_escape/input.ad`
- `crates/adamantium-cli/tests/ui/invalid_number/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/invalid_number/expected.stderr`
- `crates/adamantium-cli/tests/ui/invalid_number/expected.stdout`
- `crates/adamantium-cli/tests/ui/invalid_number/input.ad`
- `crates/adamantium-cli/tests/ui/missing_brace/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/missing_brace/expected.stderr`
- `crates/adamantium-cli/tests/ui/missing_brace/expected.stdout`
- `crates/adamantium-cli/tests/ui/missing_brace/input.ad`
- `crates/adamantium-cli/tests/ui/missing_expression/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/missing_expression/expected.stderr`
- `crates/adamantium-cli/tests/ui/missing_expression/expected.stdout`
- `crates/adamantium-cli/tests/ui/missing_expression/input.ad`
- `crates/adamantium-cli/tests/ui/missing_semicolon/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/missing_semicolon/expected.fixed.ad`
- `crates/adamantium-cli/tests/ui/missing_semicolon/expected.stderr`
- `crates/adamantium-cli/tests/ui/missing_semicolon/expected.stdout`
- `crates/adamantium-cli/tests/ui/missing_semicolon/input.ad`
- `crates/adamantium-cli/tests/ui/missing_variable_name/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/missing_variable_name/expected.stderr`
- `crates/adamantium-cli/tests/ui/missing_variable_name/expected.stdout`
- `crates/adamantium-cli/tests/ui/missing_variable_name/input.ad`
- `crates/adamantium-cli/tests/ui/nested_type_mismatch/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/nested_type_mismatch/expected.stderr`
- `crates/adamantium-cli/tests/ui/nested_type_mismatch/expected.stdout`
- `crates/adamantium-cli/tests/ui/nested_type_mismatch/input.ad`
- `crates/adamantium-cli/tests/ui/parenthesized_initializer/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/parenthesized_initializer/expected.fixed.ad`
- `crates/adamantium-cli/tests/ui/parenthesized_initializer/expected.stderr`
- `crates/adamantium-cli/tests/ui/parenthesized_initializer/expected.stdout`
- `crates/adamantium-cli/tests/ui/parenthesized_initializer/input.ad`
- `crates/adamantium-cli/tests/ui/string_initializer/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/string_initializer/expected.fixed.ad`
- `crates/adamantium-cli/tests/ui/string_initializer/expected.stderr`
- `crates/adamantium-cli/tests/ui/string_initializer/expected.stdout`
- `crates/adamantium-cli/tests/ui/string_initializer/input.ad`
- `crates/adamantium-cli/tests/ui/type_mismatch/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/type_mismatch/expected.stderr`
- `crates/adamantium-cli/tests/ui/type_mismatch/expected.stdout`
- `crates/adamantium-cli/tests/ui/type_mismatch/input.ad`
- `crates/adamantium-cli/tests/ui/unclosed_bracket/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/unclosed_bracket/expected.stderr`
- `crates/adamantium-cli/tests/ui/unclosed_bracket/expected.stdout`
- `crates/adamantium-cli/tests/ui/unclosed_bracket/input.ad`
- `crates/adamantium-cli/tests/ui/unclosed_parenthesis/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/unclosed_parenthesis/expected.stderr`
- `crates/adamantium-cli/tests/ui/unclosed_parenthesis/expected.stdout`
- `crates/adamantium-cli/tests/ui/unclosed_parenthesis/input.ad`
- `crates/adamantium-cli/tests/ui/undefined_variable/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/undefined_variable/expected.stderr`
- `crates/adamantium-cli/tests/ui/undefined_variable/expected.stdout`
- `crates/adamantium-cli/tests/ui/undefined_variable/input.ad`
- `crates/adamantium-cli/tests/ui/unterminated_comment/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/unterminated_comment/expected.stderr`
- `crates/adamantium-cli/tests/ui/unterminated_comment/expected.stdout`
- `crates/adamantium-cli/tests/ui/unterminated_comment/input.ad`
- `crates/adamantium-cli/tests/ui/unterminated_string/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/unterminated_string/expected.stderr`
- `crates/adamantium-cli/tests/ui/unterminated_string/expected.stdout`
- `crates/adamantium-cli/tests/ui/unterminated_string/input.ad`
- `crates/adamantium-cli/tests/ui/unused_variable/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/unused_variable/expected.stderr`
- `crates/adamantium-cli/tests/ui/unused_variable/expected.stdout`
- `crates/adamantium-cli/tests/ui/unused_variable/input.ad`
- `crates/adamantium-cli/tests/ui/variable_typo/expected.diagnostics`
- `crates/adamantium-cli/tests/ui/variable_typo/expected.stderr`
- `crates/adamantium-cli/tests/ui/variable_typo/expected.stdout`
- `crates/adamantium-cli/tests/ui/variable_typo/input.ad`
- `crates/adamantium-compiler/src/lib.rs`
- `crates/adamantium-compiler/tests/pipeline.rs`
- `crates/adamantium-diagnostics/Cargo.toml`
- `crates/adamantium-diagnostics/src/lib.rs`
- `crates/adamantium-diagnostics/src/render.rs`
- `crates/adamantium-diagnostics/src/suggestions.rs`
- `crates/adamantium-diagnostics/tests/rendering.rs`
- `crates/adamantium-diagnostics/tests/suggestions.rs`
- `crates/adamantium-parser/src/lib.rs`
- `crates/adamantium-project/src/lib.rs`
- `docs/compiler/architecture.md`
- `docs/compiler/diagnostics-report.md`
- `docs/compiler/diagnostics.md`
- `tests/invalid/syntax/expected.txt`
