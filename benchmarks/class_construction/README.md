# Optional lifecycle call benchmark

`run.py --baseline PATH --compiler PATH` compares identical explicit-empty-hook
source on NASM and C11 at O0/O2. It creates 100,000 objects, sums their fields,
and verifies stdout (`4999950000` plus CRLF), empty stderr and exit code 0 on
every run. It records build and execution time separately: one warmup, three
build samples and seven execution samples; reported values are medians.

The December 2026 Linux x86-64 measurements in `results-linux.json` compare a
clean source archive of compiler HEAD `77868bb` with this implementation. Both
CLI binaries used Cargo's dev profile; generated programs used the indicated
optimization levels. NASM object caching includes the compiler binary hash;
C compilation remains uncached. Measurements are exploratory, sequential and
subject to linker/OS noise. They do not establish a general performance gain.

| Backend/level | Build baseline/current (ms) | Run baseline/current (ms) |
| --- | ---: | ---: |
| NASM O0 | 401.544 / 427.974 | 23.656 / 22.947 |
| NASM O2 | 423.161 / 394.299 | 24.774 / 22.222 |
| C11 O0 | 411.954 / 413.559 | 27.754 / 27.681 |
| C11 O2 | 413.330 / 410.543 | 28.626 / 26.825 |

Use separate Cargo target directories when building baseline and current
compilers from different source trees; sharing output directories can reuse
incompatible workspace artifacts. Copy binaries before running this benchmark.
