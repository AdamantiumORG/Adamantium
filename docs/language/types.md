# Types

Adamantium supports signed integers, unsigned integers, floating-point values, strings, booleans, `None`, enums, classes, lists, optional values, and offsets.

```adamantium
var count = 10:int;
var small = 10:i16;
var ratio = 1.5:f64;
var text = "hello":string;
```

Defaults are `i32` for integer literals and `f64` for decimal literals. Explicit conversions use `value.as(Type)` and are checked by the compiler.

Integer types use byte-addressable widths: `i8`, `i16`, `i32`, `i64`, `u8`,
`u16`, `u32`, and `u64`. The earlier experimental `u4` spelling was removed.
It is not a supported type and its former internal type identifier remains
reserved so old compiled metadata cannot be misinterpreted as another type.

A decimal literal requires at least one digit on both sides of `.`. Therefore
`123.45` is one floating-point literal, while `123.` is an integer followed by
`.` and `.123` is `.` followed by an integer. Two consecutive dots always form
the `..` range token, so `0..10` is two integer literals separated by a range
operator.

## Strings

Strings are immutable UTF-8 values. Assignment may share their backing bytes because string contents cannot be changed. Concatenation with `+` creates a new runtime-owned string. Comparisons use string contents and support `==`, `!=`, `<`, `<=`, `>` and `>=`.

```adamantium
var greeting = "Hello, " + "Adamantium";
var count = greeting.length;
var same_count = greeting.length();
var first = greeting[0];
```

`length` counts Unicode scalar values rather than UTF-8 bytes. Indexing uses the same character positions and returns one character as a string. Strings cannot be changed through an index. An out-of-bounds index produces a recoverable runtime error and can be handled by `try`.

## Optional values

`Optional[T]` explicitly names a possibly absent value. A present value of `T`
or `None` can be assigned to it. `HashMap<K,V>.get(key)` returns `Optional[V]`.
Compare the result with `None`, print it directly, or use `get_or(key, fallback)`
when a concrete `V` is needed.
Conditions also accept optional values directly; `if value <- { ... }` checks
presence independently of a boolean payload. See [control flow](control-flow.md)
for the distinction between an absent value and a present `false`.

```adamantium
fun maybe_number() result:Optional[int] {
    result = None;
}
```

## Hash collections

`std/collections` provides `HashMap<K,V>` and `HashSet<T>` with explicit generic
type arguments. See the [standard-library API](../standard-library.md#hash-collections)
for supported keys, operations, copy semantics, and iteration.

## Lists

`List` stores homogeneous values. The compiler can infer the element type from
a non-empty literal, or the type can be written explicitly.

```adamantium
var values = List[1, 2, 3];
var empty = List[]:List[int];
var nested = List[List[1, 2], List[3, 4]];

values[1] = 9;
nested[0][1] = 8;
```

At runtime, a List value is represented by two machine words: a pointer to a
contiguous allocation and its element count. Every element occupies the common
16-byte runtime `Value` representation. List assignment creates an independent
copy, including recursive copies of nested Lists. Iteration visits elements in
index order. Reading or writing an index outside `0..length` stops normal
execution with a runtime error that reports the index and length.
