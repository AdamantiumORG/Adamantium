#!/usr/bin/env python3
"""Compare identical class construction workloads across two compiler binaries."""
import argparse
import json
import os
import pathlib
import statistics
import subprocess
import tempfile
import time

SOURCE = """class Box(pub value:int) { fun __new__() {} }
fun main() {
    var sum=0:i64;
    for i in 0..100000 {
        var box=Box(value=i);
        sum=sum+box.value.as(i64);
    }
    print.newline(sum);
}
"""


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, type=pathlib.Path)
    parser.add_argument("--compiler", required=True, type=pathlib.Path)
    args = parser.parse_args()
    rows = []
    with tempfile.TemporaryDirectory(prefix="adamantium-constructor-bench-") as temporary:
        root = pathlib.Path(temporary)
        (root / "code").mkdir()
        (root / "project.toml").write_text("name='ConstructorBench'\nversion='1.0.0'\ndescription=''\nauthors=[]\n")
        (root / "requirement.toml").write_text("[packages]\n")
        (root / "code/main.ad").write_text(SOURCE)
        for backend in ["nasm", "c"]:
            for label, compiler in [("baseline", args.baseline), ("current", args.compiler)]:
                for level in ["-O0", "-O2"]:
                    compilation = []
                    for _ in range(4):
                        start = time.perf_counter()
                        result = subprocess.run([str(compiler.resolve()), "build", str(root), level], env={**os.environ, "ADAMANTIUM_BACKEND": backend}, capture_output=True, timeout=120)
                        if result.returncode:
                            raise RuntimeError(result.stderr.decode(errors="replace"))
                        compilation.append(time.perf_counter() - start)
                    execution = []
                    executable = root / "target" / ("ConstructorBench.exe" if os.name == "nt" else "ConstructorBench")
                    for _ in range(8):
                        start = time.perf_counter()
                        output = subprocess.run([str(executable)], capture_output=True, timeout=30)
                        execution.append(time.perf_counter() - start)
                        if (output.returncode, output.stdout, output.stderr) != (0, b"4999950000\r\n", b""):
                            raise RuntimeError(f"observable behavior differs: {output}")
                    rows.append(dict(backend=backend, compiler=label, level=level,
                                     compile_ms=round(statistics.median(compilation[1:]) * 1000, 3),
                                     run_ms=round(statistics.median(execution[1:]) * 1000, 3)))
    print(json.dumps(rows, indent=2))


if __name__ == "__main__":
    run()
