# Types

Adamantium supports signed integers, unsigned integers, floating-point values, strings, booleans, `None`, enums, classes, lists, optional values, and offsets.

```adamantium
var count = 10:int;
var small = 10:i16;
var ratio = 1.5:f64;
var text = "hello":string;
var count64: u64 = 10;
var another64 = 10_u64;
```

Defaults are `i32` for integer literals and `f64` for decimal literals. A
numeric literal can use `:Type` or `_Type`, including aliases, when the type
accepts that numeric value. Variable declarations can instead put the type
after the name. Explicit conversions use `value.as(Type)` or `value as Type`;
both forms perform the same compile-time and runtime checks.

Integer exponentiation uses `**` or `^`. The operators have the same meaning,
bind more tightly than multiplication, and associate from the right:
`2**3^2` is `512`. Negative exponents and results outside the target integer
type report an error.

Integer types use byte-addressable widths: `i8`, `i16`, `i32`, `i64`, `u8`,
`u16`, `u32`, and `u64`. The earlier experimental `u4` spelling was removed.
It is not a supported type and its former internal type identifier remains
reserved so old compiled metadata cannot be misinterpreted as another type.

A decimal literal requires at least one digit on both sides of `.`. Therefore
`123.45` is one floating-point literal, while `123.` is an integer followed by
`.` and `.123` is `.` followed by an integer. Two consecutive dots always form
the `..` range token, so `0..10` is two integer literals separated by a range
operator.

## Characters and strings

`char` is a built-in Unicode Scalar Value with a 32-bit payload. It accepts
U+0000 through U+10FFFF except surrogate code points U+D800 through U+DFFF.
Single-quoted literals contain exactly one scalar, which can occupy several
UTF-8 bytes. A combining sequence is not one `char`.

The implicit standard prelude supplies ordinary type aliases:

```adamantium
define String = List[char];
define string = String;
```

Both spellings resolve to the same type as `List[char]`. Double-quoted literals
construct character lists without a manual conversion. There is no String
primitive, separate string ownership policy, or conversion between distinct
string and character-list types.

```adamantium
fun main() {
    let letter:char = 'è';
    let fire:char = '🔥';
    let text:String = "Caffè";
    let characters:List[char] = List['C', 'a', 'f', 'f', 'è'];
    assert(text == characters);
    assert(text.length() == 5);
    assert(text.byte_length() == 6);
    assert(text.grapheme_length() == 5);
    for character in text { print(character); }
    characters[0] = 'c';
}
```

`length` and `length()` count list elements (Unicode scalars for character
lists). Indexing returns `char` and uses scalar positions; indexed assignment
accepts `char`. Out-of-bounds indexing produces a recoverable runtime error.
`byte_length()` reports the size of the UTF-8 encoding. `grapheme_length()` uses
Unicode extended grapheme cluster boundaries (Unicode 16.0). Grapheme clusters
can contain several scalars, including combining marks and emoji sequences.

Character lists print as text, compare by scalar content, and concatenate with
`+`. Equality does not normalize: `"é" != "e\u{301}"`, though both have one
grapheme cluster. Character comparison orders scalar values. Explicit
`.as(char)` integer conversions reject invalid scalars; `.as(u32)` converts a
character to its code point. Numeric assignment does not implicitly create a
character.

Both literal forms support `\n`, `\r`, `\t`, `\0`, `\\`, `\'`, `\"`, and
`\u{HEX}` (one to six hex digits). Empty or multi-scalar character literals,
surrogate escapes, and values above U+10FFFF are rejected.

Source text, input/output, and package boundaries use validated UTF-8. All
native `List[char]` values use UTF-8 backing, including generic list literals.
Individual `char` values have a 32-bit scalar payload; no character has a
separate heap allocation. Scalar indexes decode UTF-8 and never split an encoded
character. Sequential iteration caches the decoding position and mutation
invalidates that hint. Copies, moves, returns, nested lists, class fields, and
Optional values use the existing List ownership rules and managed resource
registry. Fresh list temporaries move without an extra clone.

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
