# Async tasks and actors

Adamantium supports experimental `std/async` execution through `#[asyncfun]`,
`#[asyncclass]` and `#[asynclistener]`. Both native backends embed checked typed
IR for resumable execution on a fixed worker pool. Mutable messages and results
are copied between isolated contexts; raw native heap pointers are not shared.

See the [async language API and implementation limits](../async-runtime.md)
and the [complete runnable example](../../examples/asynchronous/code/main.ad).

```adamantium
use std/[async, asyncfun];

#[asyncfun]
fun answer() result:i32 {
    async.sleep(10);
    result = 42;
}

fun main() {
    var task = async.spawn(answer());
    print.newline(async.await(task));
}
```

Async bodies currently execute through a typed-IR interpreter backed by Rust
futures. Native coroutine lowering, an I/O reactor and structured child-task
cancellation remain future work. Main and lifecycle hooks remain synchronous.

### Class construction and guarded matches in workers

Workers may construct supported class values without declaring `__new__`.
A declared initialization hook still runs after field initialization; an empty
undecorated hook adds no call. Guarded literal/enum matches use the same ordered,
short-circuit semantics as native code. These changes do not alter task
ownership, cancellation, alias restrictions, or the existing executor model.
