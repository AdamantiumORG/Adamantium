# Closures

A named closure stores values captured from its lexical scope. Capture names and
types appear in brackets. The closure type is its name, so it can be returned
from a function. Call a closure value with parentheses.

```adamantium
fun make(base:int) result:Adder {
    result=closure Adder[base:int](value:int) answer:int {
        answer=base+value;
    };
}

fun main() {
    let add=make(20);
    print.newline(add(22));
}
```

Captures are stored in the closure object. A capture type may be omitted when
the name is a function parameter, an annotated local, or a local initialized
directly from a literal, record, enum variant, class constructor, another
known local, or a function with a named result type. Inference also follows
value blocks, switch branches and their nested pattern bindings, basic
arithmetic and boolean expressions,
record and enum fields, list indexing, and method results when their signatures
are available. Returned closure values can be called directly, including
`make(20)(22)`. Both cast spellings and `try` error values retain their inferred types.
Otherwise, write `name:Type`. Capturing a stack offset is rejected by the
ordinary lifetime checks because closure objects cannot store that reference.

A value capture can be changed by
the closure, while the original local keeps its own value. A class capture can
use `&name:Class` to retain the class object and observe later field changes.
Records, enums, and strings can also be captured. A class method may capture
`&self` and return the closure; the captured owner remains live until the
closure is released. Closure types and capture
types can be named explicitly. Names declared inside a closure cannot shadow
a capture. Closures can be nested and called in async workers.
