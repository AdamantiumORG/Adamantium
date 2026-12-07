# Native async execution smoke benchmark

```text
cargo build --release -p adamantium-cli --locked
python3 benchmarks/async_runtime/run.py --compiler target/release/adamantium
```

This compiles and executes Adamantium source with both native backends when
NASM is installed. It checks results and reports the median of three process
runs, excluding compilation and including runtime initialization and shutdown.
Every executable uses four polling workers plus the shared timer driver.

Cases measure 5,000 task spawn/yield/await round trips, actor messages, and
channel send/receive pairs. The channel case deliberately measures native
caller bridging; it is not the throughput of two long-lived worker tasks.
Use `--count` and `--samples` to change the smoke workload. These are local
end-to-end measurements, not controlled latency distributions or memory profiles.
The separate Rust host benchmark is available with:

```text
cargo run --release -p adamantium-stdlib --example async_runtime --locked
```
