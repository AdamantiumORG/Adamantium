# Enums

Enums define a fixed set of variants:

```adamantium
enum State { ready, stopped }
var state=State.ready;
```

Enums may be matched with `match`. Add `pub` when an enum must be available from another module.

## Exhaustive matching

Every enum `match` must handle every variant:

```adamantium
enum State { ready, stopped }

fun show(state:State) result:None {
    match state {
        State.ready => { print.newline("ready"); }
        State.stopped => { print.newline("stopped"); }
    }
}
```

The `_` branch handles every value not matched by an earlier branch, so it can be used instead of listing all remaining variants:

```adamantium
match state {
    State.ready => { print.newline("ready"); }
    _ => { print.newline("not ready"); }
}
```

`_` must be the final branch. A branch after `_`, or an `_` branch after all enum variants have already been handled, is unreachable and produces a compiler error. For a non-exhaustive enum match, the diagnostic lists the missing variants. Boolean matches must likewise cover both `true` and `false`. Integer matches may remain partial.

Enum declarations may be generic. A specialization uses explicit type arguments in type annotations and variant references, for example `enum Choice<T> { first, second }` and `Choice<int>.first`. Each instantiated type is checked independently.

## Associated values

Variants can carry positional or named fields. Construction accepts positional or named arguments; named arguments may appear in any order.

```adamantium
record Point(x:int,y:int) {}
enum Result<T> { empty, value(item:T), pair(int,int) }

let result=Result<Point>.value(item=Point(x=20,y=22));
print.newline(result.value.item.x);

match result {
    Result<Point>.empty => { print.newline(0); }
    Result<Point>.value(item=point) => { print.newline(point.x+point.y); }
    Result<Point>.pair(left,right) => { print.newline(left+right); }
}
```

Access a named field with `value.variant.field`. The runtime checks that the value has the named variant before reading its field. A mismatched variant reports an error. For positional declarations, fields are named `_0`, `_1`, and so on for access.

Patterns can bind payload fields, compare literal fields, or use `_` for an unused field. A guard may use bindings from its pattern. A guarded or literal-constrained branch does not count as covering the whole variant for exhaustiveness checking.
