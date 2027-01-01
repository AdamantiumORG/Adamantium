# Functions

## File constants

Declare a compile-time scalar value at file scope with `const NAME: Type = expression;`.
The initializer must be a constant expression and is checked even when the name is
unused. Constants are available in functions and closures; a local binding can
shadow one. Numeric, boolean, character, and payload-free enum values are supported.
Owned strings, records, and payload-bearing enums are not compile-time constants.
Use `pub const` to export a constant from a module; another file can import it
with `use module:NAME;` or refer to it as `module:NAME`.

```adamantium
const ANSWER: i64 = 6 * 7;

fun main() {
    print.newline(ANSWER);
}
```

## Printing

`print(value)` writes without a line ending, like `print.sameline(value)`.
`println(value)` writes a line ending, like `print.newline(value)`.
All four forms also accept an empty argument list to write only the optional
line ending.

Functions start with `fun`. Non-main functions declare a named result:

```adamantium
fun add(a:int,b:int) result:int {
    result=a+b;
}
```

The named result is returned when execution reaches the end. `return result;` returns earlier. Prefix an optional parameter with `$`. Functions are private by default and `pub` exposes them to other modules.

A function can put boolean contracts between its result declaration and its body.

```adamantium
fun increment(n:int) result:int
    requires(n >= 0)
    ensures(result > n)
{
    result=n+1;
}
```

Preconditions run in declaration order on entry. Postconditions run in declaration order on each normal return, including falling through the body. They see the named result and current parameter values. A failed condition raises a runtime panic at the clause line. A panic or process exit from the body does not return a value to the caller.

Function and method calls accept either all positional arguments or all named arguments. Use `name=value` and supply named arguments in any order. Trailing parameters may declare literal defaults.

```adamantium
fun scale(value:int, factor:int=2) result:int { result=value*factor; }
fun main() { print(scale(factor=3,value=7)); print(scale(value=7)); }
```

`comptime(expression)` evaluates a scalar expression during type checking. It accepts deterministic integer, floating-point, boolean, character, and enum calculations. Runtime-dependent expressions produce a compile-time error.
