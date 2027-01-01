# Classes

Classes declare typed fields and methods. Construction initializes fields in declaration
order. The optional `__new__` lifecycle hook runs afterward when declared:

```adamantium
class Counter(pub value:int) {
    pub fun current() result:int { result=self.value; }
}

fun main() {
    var counter=Counter(value=1);
    print.newline(counter.current());
}
```

Fields and methods are private unless marked `pub`. Lifecycle hooks include `__new__`, `__change__`, and `__remove__`.
Class fields can hold immutable records by value. Mutable class fields still
require the supported reference form with `&`.

## Copying nested class values

Assignment copies ordinary class values, but complete recursive deep-copy
semantics for fields that themselves contain class values are not yet part of
the stable language contract. Code must not rely on nested class graphs being
recursively duplicated. This restriction avoids silently choosing identity,
cycle, alias, and lifecycle-hook behavior before those rules are specified.
Use scalar fields or construct an explicit independent nested object when copy
isolation matters. The compiler will gain deep copying only together with
defined cycle handling and `__new__`, `__change__`, and `__remove__` ordering.

Classes without `__new__` construct normally and emit no lifecycle call for
construction. Truly empty explicit hooks also omit the call unless decorators
add executable behavior. Explicit hooks retain their decorators and run after all fields
are initialized. Class decorators apply to declared methods and hooks; they do
not synthesize a missing hook. `__change__` and `__remove__` remain independent
optional hooks. Generic classes and classes implementing traits follow the same
construction rules.

An `extension ClassName { ... }` declaration adds methods to a class declared earlier in the module. Extension methods have the same `self` receiver and call semantics as class methods. Duplicate names on the same receiver are ambiguous. Extensions cannot define lifecycle methods.
