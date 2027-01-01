# Adamantium 0.1 language specification

This document freezes the core Adamantium language contract for the `0.1`
language series. The linked language chapters are normative. Compiler behavior
that contradicts these documents is a bug. Features explicitly described as
future work are outside this contract.

The freeze covers source programs, compile-time behavior, runtime-visible
behavior, project modules, packages, and tests. It does not freeze compiler
internals, diagnostics wording, generated assembly, optimizations, the package
download transport, or the experimental [async language extension](async.md).

## Compatibility

Within the `0.1` series, a valid program must keep the same observable behavior
unless a change fixes undefined behavior or a documented compiler bug. New
syntax may be added only when it does not change the meaning of an existing
valid program. Removing syntax, changing a default type, changing value-copy or
alias behavior, or reserving an identifier requires a new language version.

The frozen source extension is `.ad`. Source is UTF-8. Statements end with `;`
unless they end in a block. Blocks use `{` and `}`. Line comments use `//`, and
block comments use `/*` and `*/`. Identifiers are case-sensitive.

## Reserved words

The frozen reserved-word set is:

```text
and assert break ch changeable class continue define else ensures enum exit extension false for fun if
implements in List closure comptime loop macro match not offset oofset or pack panic print priv pub switch
record requires return static stc trait true until use var variable warn while
```

`None`, built-in type names, and their sized forms are also unavailable as
identifiers. `var` and `variable`, `ch` and `changeable`, and `static` and `stc`
are intentional spelling aliases. `oofset` is retained for source
compatibility. Adding another reserved word requires a new language version.

## Types, inference, and conversions

The frozen type families are signed integers, unsigned integers, floating-point
values, Unicode scalar `char` values, booleans, `None`, lists (including the `String = List[char]` alias), enums, classes, optional values,
function values, aliases, and typed offsets. The supported scalar spellings and
runtime string and list rules are defined in [Types](types.md).

An unsuffixed integer literal is `i32`, and an unsuffixed decimal literal is
`f64`. `int`, `float`, and `u` select their documented default widths. A
non-empty list literal infers one common element type. Empty lists and ambiguous
expressions require an explicit type. Function parameters and named results do
not infer their declared types.

Numeric literals may contain underscores between adjacent digits, for example
`1_000_000` or `65_535:u16`. Separators do not affect the value or inferred type.
The `_Type` suffix is another spelling of `:Type`, as in `65_535_u16`; it
works with every numeric type and compatible type alias.
This applies to all supported integer widths and to digit groups in decimal
fractions and exponents. Consecutive or trailing separators, and separators next
to a decimal point, exponent marker, sign or type suffix, are rejected. Names
beginning with an underscore remain identifiers.

Implicit conversions do not silently change numeric families or widths.
Explicit `value.as(Type)` and `value as Type` conversions are checked by the compiler and checked
again at runtime when the value can be outside the target range. `None` is
accepted only where an optional value is allowed. Enum, class, list, function,
alias, and offset values retain their declared identity and cannot be converted
to unrelated types.

## Functions and control flow

[Functions](functions.md) defines declarations, typed parameters, optional `$`
parameters, named results, calls, function values, visibility, and returns.
[Control flow](control-flow.md) defines `if`, loops, `match`, `break`,
`continue`, `return`, and process exit. Arguments are evaluated from left to
right. Ordinary values use value semantics. A function reaches its implicit
return by returning its named result.

## Classes, enums, generics, and traits

- [Classes](classes.md) defines construction, field and method visibility,
  `self`, value copying, and lifecycle hooks.
- [Enums](enums.md) defines variant identity and exhaustive matching.
- [Closures](closures.md) defines named lexical captures and calls.
- [Macros](macros.md) defines token expansion and introduced-local hygiene.
- [Generics](generics.md) defines type parameters, specialization, and trait
  constraints.
- [Traits](traits.md) defines method requirements and `implements` validation.

These declarations are nominal. Separate classes, enums, and traits remain
different types even when their members have the same shape. Generic
specialization must preserve the same type and runtime checks as equivalent
non-generic code.

## Variables, memory, aliases, and offsets

[Variables](variables.md) defines mutability, lexical scope, shadowing, removal,
and normal value-copy assignment. [Memory and aliases](memory.md) and the
[memory-safety specification](../MEMORY_SAFETY.md) define ownership, object and
list copying, alias identity, synchronization, disconnection, detachment,
reattachment, removal, and offset lifetime rules.

Safe programs cannot observe dangling aliases or offsets, double-free storage,
or access removed values. An implementation may change its allocation strategy
only when these guarantees and observable lifecycle ordering remain unchanged.

## Modules and packages

[Modules](modules.md) freezes `pack`, `use`, qualified access, `mod`, and
visibility rules. Project functions, classes, and enums are private unless
declared `pub`; type aliases and traits are exported declarations. Imports from
another module or package may resolve only public symbols.

Package declarations, versions, locking, caching, checksums, and publishing are
defined by [Creating packages](../CREATING_PACKAGES.md). Executable package
behavior uses the frozen [Adamantium WASM package ABI](../packages/WASM_ABI.md).
Transport and cache layout may evolve without changing source or ABI behavior.

## Errors and tests

[Errors and diagnostics](errors.md) freezes the distinction between compile-time
errors, recoverable runtime errors, warnings, and panics. Stable error codes and
runtime error kinds are part of the contract. Diagnostic prose and highlighting
may improve without a language-version change.

[Testing Adamantium](../TESTING.md) freezes `tests.ad`, `#[test]`, test discovery,
filtering, result status, and the `adamantium test` command family. Tests execute
with the same language and runtime semantics as ordinary project functions.

[Decorators](decorators.md) define function entry hooks, their top-to-bottom
execution order, callback arguments, class inheritance, and method exclusions.
Decorator calls use the same name, arity, and type checks as ordinary calls.

## Change process

Every proposed language change must include parser, semantic, code-generation,
runtime, invalid-program, and documentation coverage where applicable. A change
that modifies this contract must update the language version and include a
migration note. Compiler refactoring alone does not change the language version.

### Class construction and finite matches

Class construction initializes fields in declaration order and then invokes
`__new__` only when a nonempty hook is declared. Empty hooks with decorators
still execute their decorators. Declaring a class does not require `__new__`.
The independent `__change__` and `__remove__` lifecycle rules are unchanged.
Field access, indexing, and method calls may alternate in a postfix chain,
including `object.values[0][0]`.

Boolean and enum matches require exhaustive coverage and reject unreachable
branches after their finite domains are covered. Integer matches may be partial.

Literal and enum match arms accept `pattern if boolean_expression => { ... }`.
The matched expression is evaluated once; guards run only after pattern equality
and false guards fall through. Guarded arms never establish exhaustiveness.
Wildcard guards and binding/structural patterns remain unsupported.

## Inferred ownership implementation

The compiler may replace unobservable Class/List copies with inferred transfers,
shared access to proven read-only functions, or exclusive access to mutating
functions when the original caller value is dead and unaliased. No ownership, borrow, or lifetime
annotations are required. Mutating function arguments retain ordinary value
semantics. The current [AOM subset](../MEMORY_SAFETY.md#automatic-ownership-management-foundational-subset)
does not establish deterministic destruction or GC-free memory safety.

Omitting `garbage-collector` selects the checked `ownership` nontracing
allocation-scope subset; explicitly selecting `"ownership"` is equivalent.
Traditional GC requires explicit `"normal"`, and explicit `"none"` preserves
its existing retention behavior. It preserves value semantics and requires
no ownership syntax. Scope exits destroy actual backing allocations; local
root release alone is not destruction. Heap function results transfer to their caller without additional copying.
Outer heap variables assigned inside try bodies survive successful and failed
catch cleanup. Async operations retain isolated snapshot semantics. Synchronous `__remove__` runs automatically at allocation-region cleanup, once
per initialized owned object. Independent scalar List trees support loop-carried
replacement and fresh unshared local-class fields. Non-repeated synchronous stores of other heap fields extend incoming ownership
and retain old storage for aliases. Unproved repeated/shared heap writes,
repeated shared native List-element replacement, other escaping native loop
graphs, heap offsets, and
unverified native operations remain compile errors in that mode, while
compatibility modes retain their existing behavior. See the
[scope contract](../MEMORY_SAFETY.md#deterministic-allocation-scopes-default-subset).

The explicit type spelling `offset[T]` supports scalar reference parameters and
results in ordinary synchronous functions. Return provenance must resolve to
reference parameters on every returning path; local stack addresses cannot
escape. Function summaries propagate possible parameter origins through calls
and recursion. Removed targets, reference-containing fields/containers, async
transfer and exceptional reference-call contracts are rejected. This introduces
neither heap-stable reference storage nor mutable-reference loans. Scalar List
parameters with indexed mutation may reclaim replacements under the existing
copy-or-exclusive call contract; an exclusive caller root is retired before the
callee can reclaim its array. Recursive helpers require the same bounded
replacement proof as helpers called from loops.

Ownership mode preserves a List base throughout index and indexed-value
evaluation, including caught expressions that replace its binding. Replacing the
collection of an active iteration requires a proven independent iteration value.
Permitted private removal-hook method calls share the automatic exactly-once
obligation; internal hook function symbols cannot bypass dispatch.

Worker hooks run automatically for initialized snapshot objects when their last
owner is released. Cleanup cannot await, yield, create tasks or otherwise call
async intrinsics. Caught failures include region-local destruction; cancellation
finishes synchronous cleanup before terminal publication. Non-repeated native
heap List-element stores preserve old aliases, while repeated nested scalar List
stores require an independent base tree. Annotated workers may repeatedly replace
shared fields and elements under their existing Arc snapshot ownership contract.
There is no general escaping stack-reference or native shared-graph reclamation
guarantee.
