# Architecture analysis and predicate extraction

Run `adamantium architecture [PROJECT_DIRECTORY]` to inspect a checked project
without invoking an assembler or linker or writing generated files. It uses the
normal module loader, parser and type checker, including Professional Mode and
package resolution. Findings are advisory and do not reject valid programs.

The report lists each function's statement count, decision complexity, maximum
control-flow nesting, parameter count, direct call dependencies and repeated
eligible predicates. Complexity starts at one, adds branches/loops/match arms,
and counts boolean operators. Statements are IR statements, not source lines.
Functions above 40 statements, complexity 10, nesting 3 or five parameters receive
recommendations. Mixing assignments with presentation receives a responsibility
separation suggestion; this is a heuristic requiring human judgment.

## Generation pipeline

After the existing optimization passes, levels O1/O2/O3/Os/Oz extract qualifying
conditions into shared typed-IR functions. Both NASM and C11 consume those same
functions. O0 remains unchanged for semantic comparison. Every transformed
program passes the existing IR verifier before generation. No extra parsing or
new dependency is required.

A single condition needs at least three comparisons. A structurally identical
condition repeated within a function needs two. The supported expression tree
contains integer/boolean variables and constants, comparisons, logical operators
and negation, with at most three captured slots. Arguments are scalar copies;
locals are remapped into a compact parameter layout and a boolean result slot.
Repeated predicates within the same function share a generated function. Names
are deterministic and checked against existing symbols. Branch polarity, operand
order and loop evaluation locations remain unchanged. No condition is cached.

The pass deliberately avoids trivial one-off comparisons, ownership-bearing
values, floats, arithmetic (including possible overflow/division errors), calls,
allocation, indexing, dereferencing, conversion and exception handling. It never
moves statements across an I/O or mutation boundary. Conditions nested inside
`Try` expressions are analyzed but not rewritten. Duplicate counts are limited
to the supported predicate subset and exact local-slot identities; they do not
claim semantic equivalence between differently written expressions.

## Scope and limitations

This compiler generates NASM and C11 from Adamantium, not Rust or AI-authored
source. Rust borrowing/lifetime rules therefore are not applied to Adamantium.
Heap-bearing predicates remain in place rather than introducing clones or
changing lifetimes. No structs, traits, enums, modules or domain names are
invented automatically. The IR cannot reliably infer business responsibilities,
configuration boundaries, naming quality or error-handling intent. Recommendations
need review in the original source. Direct calls are reported, not a whole-program
alias or coupling analysis. Repeated statement blocks are not deduplicated.

Synthetic names describe compiler predicates; this pass does not rewrite `.ad`
source. It reduces large inline conditions, not necessarily execution time:
function calls add overhead, and the downstream C compiler may inline them again.
Use O0 as an untransformed baseline. Thresholds currently live in the analysis
module rather than adding configuration surface prematurely.

## Extension

The implementation is `adamantium-codegen/src/optimizer/architecture.rs`. It reuses
`optimizer::analysis::Visitor` for metrics and dependencies. Extend the pure
predicate allowlist only with a proof that evaluation cannot fail, allocate,
observe aliases, change lifetime or perform side effects. Keep analysis separate
from backend lowering. New extraction rules need negative cases, slot-remapping
coverage and executable comparisons against O0, including errors and evaluation
order. Richer source refactorings should use resolved source spans and an explicit
ownership/effect model before changing module or function boundaries.
