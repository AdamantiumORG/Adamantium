# Adamantium, C, and Rust comparison benchmark

This benchmark measures one deliberately small integer workload implemented in
Adamantium, C, and Rust. It is a reproducible harness for tracking native-code
performance, not a general ranking of the languages.

All three programs execute the same loop, print the result so the computation
remains observable, and use optimized release builds. The scripts report build
time, executable size, and average execution time as CSV.

Windows:

```powershell
./benchmarks/language-comparison/run.ps1 -Iterations 20
```

Linux:

```text
./benchmarks/language-comparison/run.sh 20
```

Requirements are the Adamantium native toolchain, `rustc`, and `clang` on
Windows or a `cc`-compatible C compiler on Linux.
Run on an otherwise idle machine, record the commit, operating system, CPU,
compiler versions, and use several runs. Do not publish a single measurement as
a broad language-performance claim.

## Million-iteration counting

The second workload counts from zero to one million and prints the final value:

```sh
./benchmarks/language-comparison/run.sh 21 counting
```

On Windows use `./benchmarks/language-comparison/run.ps1 -Iterations 21 -Workload counting`.
The default workload remains `arithmetic`: a million dependent additions and
remainders. All language versions use i32 values and print only the final result.
Rust and C can fold the simple counting loop away; this tests optimization of
an equivalent source computation, not a guarantee of equal machine instructions.
The arithmetic workload retains its dependency chain and is the more useful
comparison of execution costs.

To compare a saved compiler, set `ADAMANTIUM_COMPILER` to its absolute path. The
scripts still build the current CLI, then select that saved binary for the
Adamantium project. The Linux harness accepts Adamantium's CRLF output.

[Recorded before/after results](results-counting-linux.json) contain 21 interleaved
samples per executable after three warmups, at O0/O2/O3, including process startup
and output capture. Every timed result was checked. These medians differ from the
shell harness's average, which also includes shell overhead. See the
[investigation report](../../docs/compiler/counting-performance.md) for root causes,
verification and limitations.
