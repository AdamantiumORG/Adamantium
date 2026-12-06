# Native executable benchmarks

Run from the compiler workspace:

```text
cargo build --locked --release -p adamantium-cli
python3 scripts/benchmark-native.py --iterations 7 --count 10000 --perf --output results.json
```

The suite covers 14 workloads and six Adamantium levels. Available GCC and Clang
are also measured at O2/O3. Each executable must match O0 output and exit status.
Compilation, timed execution, peak RSS and optional hardware counters use separate
measurements. Missing C compilers and unavailable perf counters are skipped.

`presence` and `presence-explicit` compare direct optional-integer conditions
against `value != None` using the same dynamically returned values. Run them with
`--workload presence --workload presence-explicit --count 100000`. The initial
measurements and limitations are in the [enhancement report](../../docs/compiler/enhancement-report.md).

## Recorded Linux run

Host: Linux-7.3.5-2-cachyos-eac-x86_64-with-glibc2.44. CPU: AMD Ryzen 5 5600X 6-Core Processor.

- adamantium 0.1.0
- gcc (GCC) 16.2.1 20261122
- clang version 23.1.5

Count: 10000; one warmup, 7 timed executions per configuration.
All 120 configurations for the original 12 workloads completed and matched outputs. Values below are median
wall time in milliseconds, including process startup. This is one local run;
small differences can be noise. The fixed sorting inputs particularly favor
constant evaluation in mature C compilers. These results do not establish parity.

| Workload | O0 | O1 | O2 | O3 | Os | Oz | GCC O2 | GCC O3 | Clang O2 | Clang O3 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| integer | 1.535 | 1.513 | 1.184 | 1.088 | 1.139 | 1.152 | 0.557 | 0.541 | 0.591 | 0.574 |
| floating | 1.736 | 1.861 | 1.628 | 1.460 | 1.490 | 1.542 | 0.516 | 0.516 | 0.542 | 0.544 |
| array | 2.099 | 2.013 | 1.474 | 1.519 | 1.546 | 1.530 | 0.522 | 0.576 | 0.523 | 0.545 |
| string | 3.212 | 3.548 | 2.981 | 3.160 | 3.241 | 3.393 | 0.545 | 0.509 | 0.770 | 0.767 |
| sorting | 19.660 | 21.467 | 15.520 | 14.393 | 15.746 | 15.643 | 0.671 | 0.527 | 0.564 | 0.590 |
| recursion | 7.008 | 7.367 | 3.591 | 3.624 | 3.364 | 3.730 | 0.557 | 0.556 | 0.548 | 0.577 |
| calls | 2.277 | 2.313 | 1.440 | 1.381 | 1.601 | 1.615 | 0.555 | 0.594 | 0.557 | 0.555 |
| loops | 7.392 | 7.106 | 3.643 | 3.665 | 3.646 | 3.488 | 0.741 | 0.730 | 0.755 | 0.759 |
| allocation | 4.419 | 4.343 | 3.702 | 4.077 | 4.398 | 3.955 | 0.556 | 0.602 | 0.581 | 0.570 |
| struct | 2.070 | 1.932 | 1.502 | 1.440 | 1.381 | 1.482 | 0.574 | 0.548 | 0.520 | 0.546 |
| branch | 2.051 | 2.099 | 1.441 | 1.453 | 1.445 | 1.527 | 0.592 | 0.560 | 0.578 | 0.604 |
| computational | 4.272 | 3.964 | 2.755 | 2.778 | 2.815 | 2.573 | 0.558 | 0.676 | 0.589 | 0.566 |

Raw [measurements and toolchain metadata](results-linux.json) include build times,
executable sizes, minimum/maximum execution times and peak RSS. `perf` was absent;
instructions retired, branch misses and cache misses are null. No hardware-counter
results are inferred from wall time. See [optimization documentation](../../docs/compiler/optimizations.md)
for pass policies, safety constraints and remaining work.
