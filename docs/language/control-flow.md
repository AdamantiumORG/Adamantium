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
