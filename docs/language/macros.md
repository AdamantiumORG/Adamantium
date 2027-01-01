# Macros

Macros expand tokens before generic specialization, closure lowering, parsing,
type checking, and code generation. Define a macro at module scope with `$`
parameters and invoke it with `!`:

```adamantium
macro twice($value) { $value+$value }

fun main() {
    print.newline(twice!(21));
}
```

Arguments are positional. They can contain balanced parentheses, brackets,
and braces. A macro can produce an expression, statement, or declaration.
Definitions may appear after their invocations. Introduced local names are
renamed for each invocation, so they cannot capture an argument's variables or
conflict with locals at the call site. Identifiers written in the definition
resolve in the definition's context. A free value name cannot silently bind to
a caller's local; pass that value through a `$` parameter instead. Substituted
argument tokens keep their caller context. Pattern bindings and generated
function and closure parameters remain local to the expansion. Bare function
calls in the definition resolve to functions even if the caller has a local of
the same name. Constructor calls and type annotations retain their type names
when a generated local shares the spelling. An imported function or type does
not replace a macro-local binding with the same spelling. Expansion errors
point to the invocation; recursion and output size have explicit limits.

Closure types written directly in a macro body receive distinct generated
names for each invocation and lexical scope. Type annotations referring to
those closures use the matching generated name.
