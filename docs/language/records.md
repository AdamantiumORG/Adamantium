# Records

A named record declares typed fields. Fields are public and immutable by default.

```adamantium
record Point(x:int, y:int) {}
fun main() {
    let point=Point(y=20,x=22);
    let Point(x=left,y=right)=point;
    print.newline(left+right);
}
```

Construction requires every non-optional field exactly once. Field order in a constructor is unrestricted. A record pattern binds selected fields once and evaluates its source once. Records have structural field equality when their field types support equality. Generic record declarations specialize with the same syntax as generic classes, for example `record Pair<T>(first:T,second:T) {}` and `Pair<int>(first=1,second=2)`.

Records currently use the language's managed class storage and nominal type identity. Records may contain other records. A field whose type is a mutable class must use an optional reference. Nested record values participate in generated equality and fully constructed record patterns.

A `match` may compare a record against fully constructed record patterns. Guards run only after equality succeeds. A final `_` arm covers other values. The match subject is evaluated once.

A record can cross an asynchronous worker boundary when its fields satisfy the existing transferability checks. This includes returning a record from an `#[asyncfun]` function. Record fields are immutable after construction.

Records may declare methods and implement traits. Generic trait bounds accept a record implementation, and extension methods use the same receiver rules as classes.
