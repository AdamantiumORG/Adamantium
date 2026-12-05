#!/usr/bin/env python3
"""Measure compiled executables; compilation, timing and counters are separate."""
import argparse
import csv
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

LEVELS = ("-O0", "-O1", "-O2", "-O3", "-Os", "-Oz")
ROOT = Path(__file__).resolve().parents[1]


def run(command):
    output = subprocess.run(command, capture_output=True, timeout=120)
    if output.returncode:
        raise RuntimeError(f"command failed ({output.returncode}): {command}\n{output.stderr.decode(errors='replace')}")
    return output


def observable(output):
    return output.returncode, output.stdout.replace(b"\r\n", b"\n"), output.stderr.replace(b"\r\n", b"\n")


def measure(command, expected, iterations, warmups):
    samples = []
    for index in range(warmups + iterations):
        start = time.perf_counter_ns()
        output = run(command)
        elapsed = (time.perf_counter_ns() - start) / 1e6
        if observable(output) != expected:
            raise ValueError(f"incorrect output from {command}")
        if index >= warmups:
            samples.append(elapsed)
    return {"median_run_ms": statistics.median(samples), "min_run_ms": min(samples), "max_run_ms": max(samples)}


def counters(command, directory, use_perf):
    result = {"peak_rss_kb": None, "instructions": None, "branch_misses": None, "cache_misses": None}
    # Separate executions keep measurement wrappers out of wall-time samples.
    if sys.platform.startswith("linux") and Path("/usr/bin/time").exists():
        path = directory / "memory.txt"
        run(["/usr/bin/time", "-f", "%M", "-o", str(path), *command])
        result["peak_rss_kb"] = int(path.read_text().strip())
    if use_perf and shutil.which("perf"):
        path = directory / "perf.csv"
        output = subprocess.run(["perf", "stat", "-x", ",", "-o", str(path), "-e", "instructions,branch-misses,cache-misses", "--", *command], capture_output=True, timeout=120)
        if output.returncode == 0:
            for row in csv.reader(path.read_text().splitlines()):
                if len(row) > 2 and row[0].strip().isdigit():
                    result[row[2].replace("-", "_")] = int(row[0])
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, default=ROOT / "target/release/adamantium")
    parser.add_argument("--iterations", type=int, default=7)
    parser.add_argument("--warmups", type=int, default=1)
    parser.add_argument("--count", type=int, default=10000)
    parser.add_argument("--workload", action="append", help="repeat to select workloads")
    parser.add_argument("--perf", action="store_true")
    parser.add_argument("--output", type=Path, help="write measurements and host metadata as JSON")
    args = parser.parse_args()
    if args.iterations < 1 or args.warmups < 0 or not 1 <= args.count <= 1000000:
        parser.error("iterations must be positive, warmups nonnegative, count in 1..1000000")
    workloads = json.loads((ROOT / "benchmarks/native/workloads.json").read_text())
    names = {workload["name"] for workload in workloads}
    if args.workload and set(args.workload) - names:
        parser.error("unknown workload")
    compiler = str(args.compiler.resolve())
    versions = {"adamantium": run([compiler, "--version"]).stdout.decode().strip()}
    c_compilers = [name for name in ("gcc", "clang") if shutil.which(name)]
    for name in c_compilers:
        versions[name] = run([name, "--version"]).stdout.decode().splitlines()[0]
    rows = []
    with tempfile.TemporaryDirectory(prefix="adamantium-benchmark-") as temporary:
        directory = Path(temporary)
        project = directory / "project"
        (project / "code").mkdir(parents=True)
        (project / "project.toml").write_text("name='Benchmark'\nversion='1.0.0'\ndescription=''\nauthors=[]\n")
        (project / "requirement.toml").write_text("[packages]\n")
        for workload in workloads:
            if args.workload and workload["name"] not in args.workload:
                continue
            (project / "code/main.ad").write_text(workload["adamantium"])
            c_source = directory / "benchmark.c"
            c_source.write_text(workload["c"])
            configurations = [("adamantium", level) for level in LEVELS]
            configurations.extend((cc, level) for cc in c_compilers for level in ("-O2", "-O3"))
            expected = None
            for name, level in configurations:
                start = time.perf_counter_ns()
                if name == "adamantium":
                    run([compiler, "build", str(project), level])
                    executable = project / "target" / ("Benchmark.exe" if os.name == "nt" else "Benchmark")
                    command = [str(executable), "--count", str(args.count)]
                else:
                    executable = directory / (name + (".exe" if os.name == "nt" else ""))
                    run([name, "-std=c11", level, str(c_source), "-o", str(executable)])
                    command = [str(executable), str(args.count)]
                compile_ms = (time.perf_counter_ns() - start) / 1e6
                output = observable(run(command))
                if expected is None:
                    expected = output
                if output != expected:
                    raise ValueError(f"{workload['name']}: {name} {level} differs from -O0: {output!r} != {expected!r}")
                row = {"workload": workload["name"], "compiler": name, "level": level, "compile_ms": compile_ms,
                       "executable_bytes": executable.stat().st_size}
                row.update(measure(command, expected, args.iterations, args.warmups))
                row.update(counters(command, directory, args.perf))
                rows.append(row)
                print(f"{workload['name']} {name} {level}: {row['median_run_ms']:.3f} ms", file=sys.stderr, flush=True)
    writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]))
    writer.writeheader()
    writer.writerows(rows)
    if args.output:
        cpu = platform.processor()
        cpuinfo = Path("/proc/cpuinfo")
        if not cpu and cpuinfo.exists():
            cpu = next((line.split(":", 1)[1].strip() for line in cpuinfo.read_text().splitlines() if line.startswith("model name")), platform.machine())
        args.output.write_text(json.dumps({"host": platform.platform(), "cpu": cpu, "versions": versions,
            "count": args.count, "iterations": args.iterations, "warmups": args.warmups,
            "perf_requested": args.perf, "perf_available": bool(shutil.which("perf")), "results": rows}, indent=2) + "\n")


if __name__ == "__main__":
    main()
