# Control flow

Adamantium supports `if`, `match`, `for`, `while`, `until`, `loop`, `break`, `continue`, `return`, and `exit`.

## Integer ranges

```adamantium
for i in 0..10 { print.newline(i); }   // 0 through 9
for i in 0..=10 { print.newline(i); }  // 0 through 10
```

Bounds must have the same integer type. They are evaluated once, from left to
right. Ranges count upward; a start greater than the end produces no iterations.
Equal bounds produce no iterations for `..` and one iteration for `..=`.
Inclusive ranges can end at the integer type's maximum without overflowing.
Range iteration uses scalar state and does not allocate a collection.

The loop binding belongs to the body scope, can shadow an outer binding, and is
unavailable after the loop. Loops can nest. `break` exits the innermost loop;
`continue` performs its increment and then tests whether another iteration is
needed. At an inclusive upper bound, `continue` finishes the loop without an
increment. Existing List iteration (`for item in items`) remains supported.

## Truthiness and presence

`if`, `while`, and `until` accept values directly. Only `false`, `None`, and
an absent optional are false. A present optional is checked recursively: a
present `false` is false, while zero, empty strings, empty Lists, enum values
and objects are true. Conditions evaluate their operand exactly once, including
side effects and checked errors. `until` stops when its condition is truthy.
Logical operators and `assert` continue to require booleans; these rules do not
introduce general implicit conversion to `bool`.

```adamantium
fun main() {
    var number=0;
    if number { print.newline("zero is a value"); }
    var flag=false:Optional[bool];
    if flag { print.newline("truthy"); }
    if flag <- { print.newline("present, even though false"); }
    flag=None;
    if flag <- {} else { print.newline("absent"); }
}
```

The complete presence syntax is `if expression <- { ... }`, optionally followed
by `else { ... }`. It checks only the outer optional tag and treats every
non-optional value except `None` as present. A nested present optional containing
an absent optional is present but not truthy. The suffix is recognized only
before the branch's opening brace; `if a < -b { ... }` retains its existing
comparison meaning. The suffix is not a general expression operator.

Adamantium spells absence `None`, not `null`, and uses `List[]`, not `[]`.
An explicitly assigned `None` and a missing result share the same optional
absence representation. Use nested optionals when an application needs a
present nullable payload distinct from an absent outer result.

`value.remove` still invalidates the name and runs lifecycle behavior. Reading
that removed name, including in a condition, is an error. To retain a binding
whose presence can change, declare `Optional[T]` and assign `None` to clear it.
List `pop()` and `.remove()` spelling are not introduced by conditional checks.

Both native backends lower checks to scalar/tag tests without boxing, allocating
or calling runtime helpers for the check itself. Evaluating the operand retains
its ordinary costs. Constant scalar conditions fold before code generation.

## Process exit

`exit()` stops the program immediately and returns code `0` to the operating system:

```adamantium
exit();
```

Pass a named `code` argument to return an explicit status:

```adamantium
exit(code=23);
```

Exit codes use `u8` and must be in the portable range `0..255`. Other value types and integer literals outside this range are compile-time errors. A variable passed as the code must therefore have type `u8`.

## Boolean matching

Boolean matches cover `true` and `false`, either explicitly or through a final
`_` branch. A missing value is a compile-time error. Branches after both values
are covered, including a redundant `_`, are unreachable errors. Enum matches
retain the same finite-domain rules. Integer matches may remain partial.
Enum payload and record patterns can bind fields, test literals, and nest inside
one another. The language currently has no tuple type.

```adamantium
match enabled {
    true => { print.newline("enabled"); }
    false => { print.newline("disabled"); }
}
```

## Match guards

Literal and enum patterns may have a boolean guard:

```adamantium
match value {
    1 if enabled => { print.newline("enabled one"); }
    1 => { print.newline("other one"); }
    _ => {}
}
```

The matched expression runs once. Arms are tried in source order; a guard runs
only when its pattern matches. A false guard continues with the next arm,
including another arm with the same pattern. Guards must have type `bool` and
may contain ordinary calls and checked operations. Their side effects and
errors occur only when evaluated. An earlier unguarded pattern makes later
occurrences of that pattern unreachable. Guarded arms do not prove coverage,
even with a constant `true` guard; boolean and enum matches still need complete
unguarded coverage or a final `_`. Guards on `_` are not supported in this
increment. `break`, `continue` and `return` retain their enclosing meanings.

## Switch expressions and value blocks

`switch` chooses a value. Its branches accept literal, enum, record, and nested
patterns. Guards run after bindings are available. Boolean and enum switches
must cover every value, or end with `_`. A record switch can use an
irrefutable record pattern; other switches require `_`.

```adamantium
record Pair(left:int,right:int) {}
enum Choice { empty, pair(value:Pair) }

fun sum(choice:Choice) result:int {
    result=switch choice {
        Choice.empty => 0,
        Choice.pair(value=Pair(left=a,right=b)) => { let total=a+b; total }
    };
}
```

The final expression in a value block supplies its value without a semicolon.
Names declared in the block have lexical scope. A block can read enclosing
variables, and owned values returned from it remain live in the enclosing scope.
