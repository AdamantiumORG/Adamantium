# Random values

The standard `rng` namespace is available without imports:

```adamantium
fun main() {
    var fraction = rng.random();             // f64: 0.0 <= result < 1.0
    var number = rng.random(1,100);           // integer: 1 through 100 inclusive
    var decimal = rng.random(1.0,100.0);      // f64 between 1.0 and 100.0
    var coin = rng.rng_bool();               // false or true, equal probability
    var lucky = rng.pick(1,100);             // 1/100 probability of true
    var names = List["Ada","Ben","Cy"];
    var name = rng.choise(names);            // one random element
    names = rng.shuffle(names);              // shuffled copy
}
```

`rng.random` accepts zero or two arguments. Integer bounds produce an integer;
a floating-point bound produces `f64`. Both bounds must be finite and the lower
bound must not exceed the upper bound. Equal bounds return that value.

`rng.pick(chances,total)` requires integers with `0 <= chances <= total` and
`total > 0`. Zero chances always returns false; equal chances and total always
returns true. Invalid ranges and choosing from an empty list raise recoverable
runtime errors, which can be handled with `try`.

`rng.choice` is an alias for `rng.choise`. `rng.shuffle` returns a new list using
Fisher–Yates shuffling; the input remains unchanged. Empty and single-element
lists are supported. Element types are preserved by both list functions.

The same functions can be imported with `pack std/random;` and
`use std/random:[random,rng,rng_bool,choise,choice,shuffle,pick];`. The imported
`rng(low,high)` is an alias for the ranged `random(low,high)` operation.

The generator is seeded automatically per process. It is not intended for
cryptographic secrets. Random functions are currently unavailable in async workers.
