# Standard library specification

The official standard library is implemented by the `adamantium-stdlib` crate.
It keeps host operating-system services outside the lexer, parser, semantic
checker, and native backends. Language bindings and package adapters must call
this crate instead of duplicating platform-specific behavior.

This document is the normative pre-1.0 contract for contributors. Public
operations use UTF-8 text, never panic for expected host failures, and return
the shared `Result<T>` type unless their signature explicitly returns `Option`
or an infallible value. New modules must follow the same error and portability
rules and include tests on every supported host.

## Modules

| Module | Contract |
| --- | --- |
| `io` | UTF-8 console line input and flushed text output |
| `collections` | Generic hash maps and sets, plus non-mutating List helpers |
| `time` | Unix time in milliseconds, monotonic elapsed time, and sleeping |
| `random` | Process-seeded random values, deterministic seeding, and half-open ranges |
| `environment` | Read environment variables and the current directory |
| `process` | Run a program directly, with explicit arguments, directory, and environment |
| `network` | Resolve an address and perform a bounded TCP exchange with timeouts |
| `filesystem` | Read, write, append, list, create, test, and remove paths |
| `json` | Parse, validate, compact, and pretty-print JSON |
| `math` | Trigonometric functions in radians and high-precision pi constants |
| `asynchronous` | Cooperative worker pool, tasks, timers, actors and channels; [language bindings](async-runtime.md) |
| `testing` | Equality and boolean assertions with readable failures |

## Public API

The names below are the canonical host API. Adamantium source bindings may use
language-style names, but must preserve these arguments, results, and effects.

| Module | Operations |
| --- | --- |
| `io` | `read_line`, `read_line_from(reader)`, `write(text)`, `writeln(text)`, `write_to(writer, text, newline)` |
| `collections` | `HashMap<K,V>`, `HashSet<T>`, `contains`, `index_of`, `reversed`, `sorted` |
| `time` | `unix_milliseconds`, `sleep_milliseconds`, `Stopwatch.start`, `Stopwatch.elapsed_milliseconds` |
| `random` | `seed`, `next_u64`, `range(start, end)` |
| `environment` | `get`, `exists`, `current_directory` |
| `process` | `Command.new`, `argument`, `directory`, `environment`, `run` |
| `network` | `tcp_exchange(address, payload, timeout, maximum_response_bytes)` |
| `filesystem` | `read_text`, `write_text`, `append_text`, `create_directory`, `remove`, `exists`, `list` |
| `json` | `parse`, `compact`, `pretty` |
| `math` | `sin`, `cos`, `tan`, `PI`, `PI_F64` |
| `asynchronous` | `Runtime.new`, `Runtime.create`, `Runtime.spawn`, `Runtime.sleep`, `Task.join`, `Task.cancel`, `Actor.spawn`, `channel`, `join_all`, `yield_now` |
| `testing` | `equal`, `truthy` |

Collection transformations return new values and do not modify their input.
`process.Command` executes the program directly without a shell. `Task.join`
can be called once and converts a worker panic into a standard-library error.

## Console input and output

`input()` is a built-in function returning a `string`. `input("Name: ")`
prints and flushes a prompt before reading. Both forms read one UTF-8 line
from standard input, including redirected or piped input. They remove LF or
CRLF, preserve other whitespace, and return `""` at EOF. Invalid UTF-8 and
I/O failures are recoverable runtime errors (`R005`) that can be handled with
`try`.

The bundled `std/io` language module needs no package installation:

```adamantium
pack std/io;
use std/io:[read_line,read,write,writeln];

fun main() {
    var name = read("Your name: ");
    write("Hello, ");
    writeln(name);
}
```

`read_line()` is equivalent to `input()`; `read(prompt:string)` is equivalent
to `input(prompt)`. `write(text:string)` writes without a newline and
`writeln(text:string)` appends CRLF, matching `print.newline`. Both flush
standard output immediately. Qualified calls such as `std/io:read_line()`
are also supported after `pack std/io;`. These bindings work with both NASM
and portable C backends.

The Rust `adamantium_stdlib::io` module provides the same line and output
contracts, including stream-based helpers for embedding and testing.

## Hash collections

The compiler bundles `std/collections`, with generic `HashMap<K,V>` and
`HashSet<T>` classes. No package installation is required:

```adamantium
pack std/collections;
use std/collections:[HashMap,HashSet];

fun main() {
    var scores = HashMap<string,int>();
    scores.insert("Ada", 42);
    scores.insert("Ada", 43);
    print.newline(scores.get("Ada"));
    print.newline(scores.get("unknown"));
    print.newline(scores.get_or("unknown", 0));

    var names = HashSet<string>();
    names.insert("Ada");
    names.insert("Ada");
    print.newline(names.len());

    for name in names.values() {
        print.newline(name);
    }
}
```

This prints `43`, `None`, `0`, `1`, and `Ada` on separate lines.
Constructors take no arguments; type arguments must be explicit.

| Method | HashMap | HashSet |
| --- | --- | --- |
| `insert` | `insert(key, value)` adds or replaces a value | `insert(value)` adds a unique value |
| `get(key)` | Returns `Optional[V]`; a missing key returns `None` | — |
| `get_or(key, fallback)` | Returns the stored value or the fallback | — |
| `contains_key(key)` / `contains(value)` | Tests whether a key exists | Tests membership |
| `remove` | `remove(key)` returns whether a key existed | `remove(value)` returns whether a value existed |
| `len()` / `length()` | Entry count as `u64` | Unique value count as `u64` |
| `is_empty()` | Tests for zero entries | Tests for zero values |
| `clear()` | Removes every entry | Removes every value |
| `keys()` | Returns an independent `List[K]` | — |
| `values()` | Returns an independent `List[V]` | Returns an independent `List[T]` |

`insert` returns `true` for a new key/value and `false` for an existing one.
Replacing a map value does not change its entry count. Stored zero, `false`,
and empty strings remain distinguishable from a missing key.

Keys and set elements support every integer width, strings, booleans, and
enums. Strings hash and compare by UTF-8 content. Floating-point keys, List
keys, and class keys are rejected by the compiler. Map values support primitive
types (including floating point), enums, and recursively composed `List` and
`Optional` types. Class and offset values are not supported yet.

The runtime uses open addressing, process-randomized hashing, and automatic
growth. Table probes for lookup, insertion, and removal have average constant-time
cost; copying List payloads adds time proportional to the copied data.
Iteration order is unspecified and may change between runs or mutations.
Iterate through the snapshots from `keys()` or `values()`; direct iteration
through a map or set is not supported. Snapshot creation and collection copying
are linear in the table capacity and recursively copy List values.

Direct assignment and passing a collection as a function argument create
independent copies, including stored Lists. Reads (`get`, `get_or`, `values`)
return independently mutable List values. Explicit `.as_variable` aliases
continue to share a collection. The existing restrictions on nested class-field
copying also apply when a collection is embedded inside another class.
All backing storage is traced by the runtime garbage collector.
Both the C11 and NASM backends implement the same contract.

The Rust host module also exports `HashMap`, `HashSet`, and `VecDeque` from
`std::collections`, alongside `hash_key` and the existing List helpers.
`VecDeque` currently has a Rust host API only.

## Bundled mathematics, lists, and statistics

`std/math`, `std/lists`, and `std/stats` are implemented in Adamantium and
bundled with the compiler. They need no installed packages and work with both
native backends. Import only the functions you need:

```adamantium
pack std/math;
pack std/lists;
pack std/stats;
use std/math:[clamp,pow,gcd];
use std/lists:[sorted,rotated];
use std/stats:[mean,median,variance];

fun main() {
    var scores = List[2.0,4.0,4.0,4.0,5.0,5.0,7.0,9.0];
    print.newline(mean(scores));       // 5
    print.newline(median(scores));     // 4.5
    print.newline(variance(scores));   // 4 (population variance)
    var ordered = sorted<int>(List[3,1,2]);
    print.newline(ordered[0]);         // 1
    print.newline(pow(2.0,-3));         // 0.125
}
```

Qualified calls such as `std/math:gcd(54,24)` also work after `pack std/math;`.
Importing `std/stats` automatically loads its bundled `std/lists` dependency.
These are language APIs; the Rust host `math` API listed above is separate.

| Module | Functions and result types |
| --- | --- |
| `std/math` | `abs(value)`, `min(a,b)`, `max(a,b)`, `clamp(value,low,high)`, `square(value)`, `cube(value)` → `f64` |
| `std/math` | `lerp(a,b,t)`, `inverse_lerp(a,b,value)`, `remap(value,in_low,in_high,out_low,out_high)` → `f64` |
| `std/math` | `degrees(radians)`, `radians(degrees)`, `pow(base:f64,exponent:int)` → `f64` |
| `std/math` | `sign(value:f64)`, `gcd(a:int,b:int)`, `lcm(a:int,b:int)`, `factorial(n:int)` → `int` |
| `std/lists` | `length<T>(values)`, `count<T>(values,needle)`, `index_of<T>(values,needle)`, `last_index_of<T>(values,needle)` → `int` |
| `std/lists` | `is_empty<T>(values)`, `contains<T>(values,needle)` → `bool` |
| `std/lists` | `first<T>(values)`, `last<T>(values)` → `T` |
| `std/lists` | `reversed<T>(values)`, `sorted<T>(values)`, `filled<T>(values,value)`, `rotated<T>(values,steps:int)` → `List[T]` |
| `std/stats` | `sum`, `product`, `mean`, `minimum`, `maximum`, `median`, `variance`, `span`: each takes `List[f64]` and returns `f64` |

All unspecified math arguments above are `f64`. List functions require explicit
type arguments. Equality searches require a type supporting `==`; sorting
requires a type supporting `<=`. Transformations return independent copies and
preserve the input length. `sorted` uses stable insertion sort (quadratic time),
while the other list operations take linear time. Positive rotation steps move
elements right, negative steps move them left, and steps wrap by list length.
Rotating or sorting an empty list returns an empty list. Missing search values
return index `-1`. `first` and `last` raise a recoverable error on empty lists.

`lerp` extrapolates when `t` is outside `[0,1]`; `inverse_lerp` and `remap` do
not clamp. Equal input endpoints and reversed clamp bounds raise recoverable
errors. `pow` uses an integer exponent and exponentiation by squaring; `0^0`
is `1`, and zero to a negative exponent raises a recoverable error. `gcd` and
`lcm` require nonnegative integers; `gcd(0,0)` and `lcm(0,n)` return zero.
`factorial(0)` is one, and negative arguments raise recoverable errors.
Integer overflow follows the normal checked arithmetic rules.

Empty statistical inputs give `sum = 0` and `product = 1`; the other statistics
raise recoverable errors. `median` sorts a copy and averages the two central
values for an even length. `variance` uses Welford's recurrence and divides by
population size (one element gives zero). `span` is maximum minus minimum.
Floating-point operations follow normal `f64` arithmetic and rounding; these
APIs do not provide special handling for NaN, infinity, or floating overflow.
Use `try` to handle the documented input errors.

## Networking example

The current networking contract is exposed to runtime and package adapters by
the Rust standard-library crate. This example sends a complete HTTP request,
waits at most two seconds, and reads at most 64 KiB:

```rust
use adamantium_stdlib::network::tcp_exchange;
use std::time::Duration;

let response = tcp_exchange(
    "example.com:80",
    b"GET / HTTP/1.0\r\nHost: example.com\r\n\r\n",
    Duration::from_secs(2),
    64 * 1024,
)?;
```

The operation resolves one endpoint, establishes one TCP connection, writes
the full payload, then reads until EOF or the byte limit. DNS, connection,
timeout, write, and read failures retain distinct operation identifiers.
Direct Adamantium syntax for this module is not stable yet; documentation must
not present a proposed binding as an implemented language feature.

Core generated arithmetic and recoverable-error behavior continue to live in
the runtime. The standard library owns reusable trigonometric functions and
constants. `sin`, `cos`, and `tan` accept radians and return `f64`. `PI` is a
3,255-character decimal string, including `3.`, for applications that need to
choose their own precision. `PI_F64` is the nearest `f64` value for direct
floating-point calculations.

## Error contract

Fallible operations return `adamantium_stdlib::Result<T>`. Its error contains a
stable operation name and a platform error message. The stable name lets the
language runtime classify errors without parsing operating-system text.

The library never invokes a command shell. Process arguments are passed as
individual values. Network reads have a caller-provided byte limit and both
connect and I/O operations have a timeout. These limits are part of the public
contract.

## Cross-platform behavior

Paths use the host platform's native representation. Text is UTF-8. Directory
list results are sorted to give deterministic behavior. Environment values and
process output that are not valid UTF-8 use a lossy conversion rather than
causing a panic. Missing variables return `None`.

Random ranges use `start..end`, so `end` is excluded. An empty or reversed
range returns `None`. JSON follows the JSON data model provided by
`serde_json`, including objects, arrays, strings, numbers, booleans, and null.

## Architecture boundary

The crate exposes Rust contracts used by runtime and package adapters. It does
not parse Adamantium source and it does not generate assembly. This boundary
allows the x86-64 and future ARM64 backends to share the same standard-library
semantics.

## Contribution rules

Every public operation requires deterministic semantics where the host allows
them, a stable error operation name, API documentation, unit tests, and a
cross-platform test when it touches the operating system. Platform-specific
extensions belong behind a portable contract or in an external package. A
breaking signature or semantic change follows the
[language specification](language/specification.md) and the
[project versioning policy](VERSIONING.md).
