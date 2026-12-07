#!/usr/bin/env python3
"""Compile and time real Adamantium async executables; standard library only."""
import argparse
import os
import pathlib
import shutil
import statistics
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--compiler", type=pathlib.Path, default=pathlib.Path("target/release/adamantium"))
parser.add_argument("--count", type=int, default=5000)
parser.add_argument("--samples", type=int, default=3)
options = parser.parse_args()
if options.count <= 0 or options.samples <= 0:
    parser.error("count and samples must be positive")
compiler = options.compiler.resolve()

cases = {
    "task spawn/yield/await": """
#[asyncfun]
fun work(value:i32) result:i32 {async.yield(); result=value;}
fun main() {
    async.configure(4);
    for index in 0..COUNT {
        var task=async.spawn(work(index));
        assert(async.await(task)==index);
    }
}
""",
    "actor mailbox": """
#[asyncclass]
class Counter(value:i32) {
    fun __new__() {}
    #[asynclistener]
    fun add() {self.value=self.value+1;}
    #[asynclistener]
    fun read() result:i32 {result=self.value;}
}
fun main() {
    async.configure(4);
    var counter=async.spawn_class(Counter(value=0));
    for index in 0..COUNT {counter.add();}
    assert(async.await(counter.read())==COUNT);
    async.shutdown(counter);
}
""",
    "channel send/receive pair": """
fun main() {
    async.configure(4);
    var queue=async.channel(64);
    for index in 0..COUNT {
        async.send(queue,index);
        assert(async.unwrap(async.receive(queue))==index);
    }
    async.close(queue);
}
""",
}
backends = ["c"]
if shutil.which("nasm"):
    backends.append("nasm")

for backend in backends:
    for label, body in cases.items():
        with tempfile.TemporaryDirectory(prefix="adamantium-async-bench-") as temporary:
            root = pathlib.Path(temporary)
            (root / "code").mkdir()
            (root / "project.toml").write_text("name='AsyncBench'\nversion='1.0.0'\ndescription=''\nauthors=[]\n")
            (root / "requirement.toml").write_text("[packages]\n")
            (root / "code/main.ad").write_text("use std/[async,asyncfun,asyncclass,asynclistener];\n" + body.replace("COUNT", str(options.count)))
            subprocess.run([str(compiler), "build", str(root), "-O2"], env={**os.environ, "ADAMANTIUM_BACKEND": backend}, capture_output=True, check=True)
            executable = root / "target" / ("AsyncBench.exe" if os.name == "nt" else "AsyncBench")
            measurements = []
            for _ in range(options.samples):
                start = time.perf_counter()
                subprocess.run([str(executable)], capture_output=True, check=True, timeout=60)
                measurements.append(time.perf_counter() - start)
            median = statistics.median(measurements)
            print(f"{backend}: {label}: {options.count} operations, median {median:.6f}s, {options.count / median:.0f} operations/s", flush=True)
