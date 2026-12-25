# Type checker

`adamantium-semantics/src/mature.rs` validates the resolved syntax program and produces `adamantium_ir::typed::Program<Type, Value>` for code generation. It owns type inference, conversions, call signatures, class fields, list element checks, optional values, offsets, operators, and typed control flow.

The type checker receives resolved slot and symbol identifiers. It should not read project files or emit assembly. Errors retain source positions supplied by the syntax layer and are rendered by the diagnostics module.

The complete input and output guarantees are defined in [Compiler phase contracts](phases.md). The future semantics and types crates should preserve those contracts while separating name resolution from type rules.

Forward CFG analysis validates every possible offset origin at normal branch
and loop joins, with a use-site error and target declaration label for possibly
removed targets. Existing signature/container/async escape restrictions remain.
After checking and async validation, `mature::aom` uses fixed-point liveness for
Class/List Move/Release insertion. Results remain live at returns and normal
completion. Offset targets, alias disconnections, optional aggregate captures
and opaque method/collection accesses pin their storage. Functions containing
`try` remain conservative until exceptional CFG edges are implemented.

`SharedCalls` and `ExclusiveCalls` supply final-IR access plans to both native
generators. Mutable parameter reuse requires a dead unpinned source with no
second argument reaching the same slot; conflicts keep independent copies.
User syntax, parameter types, and observable value-copy behavior stay unchanged.

By default, or when the selected profile explicitly uses
`garbage-collector='ownership'`, the CLI runs
`mature::aom::scopes::validate` before optimization. It checks typed slot uses and
definitions across loop boundaries, definite class-result initialization,
unproved heap field writes, unverified native calls, heap offsets and source lifecycle
metadata. `try_promotions` supplies final-IR slot identities to both backends so
successful and exceptional catch cleanup retain outer heap assignments. Native
contracts explicitly permit input, RNG and isolated async snapshot boundaries.
This fail-closed check authorizes deterministic allocation scopes in both native
backends. It rejects escaping cases instead of inserting additional clones.
It is not a general exceptional CFG or escaping-reference proof.

`replaceable_lists` proves independent scalar List trees using typed slots,
parameter boundaries and existing alias/offset/optional/opaque pinning.
`independent_field_owners` accepts freshly constructed local class roots only
when no copied or captured class value can share their field arrays. These
proofs authorize immediate backing replacement, not arbitrary object copying.
Removal hook symbols are stored in typed class metadata and verified after
optimization. Worker lifecycle hooks and escaping offsets remain fail-closed.

General heap field writes are accepted in non-repeated synchronous contexts with
a typed lifetime-transfer barrier. Loop nesting plus a transitive call graph
(including implicit removal hooks) excludes unbounded retained replacements.
Optional captures and alias disconnections defer captured Class removal.
Ordinary calls to a removal-hook function are rejected in ownership mode.

Ownership validation audits removal hooks and transitive helpers for async calls:
cleanup must not suspend or spawn work. Worker callable validation also follows
implicit removal hooks, so hidden input/package/offset operations cannot bypass
worker checks. Only annotated worker bodies receive the snapshot-owner contract
for repeated shared field and List-element updates; native-callable helpers
retain native restrictions. General escaping raw offsets remain rejected.

A separate ownership check rejects class payload graphs with a recursive edge
through an async handle: shared handles can otherwise retain their own queue or
result indefinitely. This is independent of the worker's recursive-class check
and does not reject native class cycles without shared async handles.

Explicit scalar `offset[T]` signatures use a separate interprocedural provenance
fixed point. Ordinary returned offsets may borrow reference parameters, including
through recursive helpers. Local/value-parameter addresses and incompletely
initialized results cannot escape. The caller resolves returned origins back to
its own storage identities and rejects possibly removed targets. These signature
checks run in every memory mode, before backend optimization. `try` reference
contracts, reference containers, heap-stable escaping storage and mutable loans
remain unsupported. Ownership's repeated-context analysis includes recursive
call cycles and downstream helpers, rather than only syntactic loop calls.
