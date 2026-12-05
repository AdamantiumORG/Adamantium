import importlib.util
from pathlib import Path
import subprocess
import sys
import unittest

SPEC = importlib.util.spec_from_file_location("benchmark", Path(__file__).parents[1] / "benchmark-native.py")
benchmark = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(benchmark)


class BenchmarkTests(unittest.TestCase):
    def test_times_executions_and_checks_each_result(self):
        command = [sys.executable, "-c", "print(42)"]
        result = benchmark.measure(command, (0, b"42\n", b""), 3, 1)
        self.assertGreater(result["median_run_ms"], 0)
        self.assertLessEqual(result["min_run_ms"], result["median_run_ms"])
        self.assertLessEqual(result["median_run_ms"], result["max_run_ms"])
        with self.assertRaises(ValueError):
            benchmark.measure(command, (0, b"43\n", b""), 1, 0)

    def test_reports_failed_executable(self):
        with self.assertRaisesRegex(RuntimeError, "command failed"):
            benchmark.run([sys.executable, "-c", "raise SystemExit(3)"])

    def test_rejects_empty_samples_before_building(self):
        output = subprocess.run([sys.executable, str(SPEC.origin), "--iterations", "0"], capture_output=True)
        self.assertEqual(output.returncode, 2)
        self.assertIn(b"iterations must be positive", output.stderr)


if __name__ == "__main__":
    unittest.main()
