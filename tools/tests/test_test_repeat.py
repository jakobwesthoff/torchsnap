# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks of tools/test-repeat. A stub `cargo` first on PATH prints the
# JSON lines a real `cargo test --no-run --message-format=json` prints,
# and the "test executable" it names is a shell script that records its
# arguments, its working directory and `CARGO_MANIFEST_DIR`, and fails on
# the runs a test lists. Nothing builds.

import json
import os
import pathlib
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
TOOL = REPO / "tools/test-repeat"


def artifact(executable, manifest, test=True):
    return json.dumps({"reason": "compiler-artifact", "profile": {"test": test},
                       "executable": executable, "manifest_path": manifest})


class TestTestRepeat(unittest.TestCase):
    def setUp(self):
        self._directory = tempfile.TemporaryDirectory()
        self.addCleanup(self._directory.cleanup)
        self.dir = pathlib.Path(self._directory.name)
        self.package = self.dir / "package"
        self.package.mkdir()
        self.manifest = str(self.package / "Cargo.toml")
        self.cargo_log = self.dir / "cargo.log"
        self.exe_log = self.dir / "exe.log"
        self.exe = self.dir / "tests-exe"

    def install(self, cargo_output_lines, cargo_status=0, failing_runs=(), fail_without_name=False):
        """Put the stub cargo and the stub test executable in place.
        `failing_runs` are the 1-based runs on which the executable fails."""
        counter = self.dir / "counter"
        failure = "echo 'boom'" if fail_without_name else "echo 'test a::first ... FAILED'"
        failing = " ".join(str(number) for number in failing_runs)
        self.exe.write_text(
            "#!/bin/sh\n"
            f'echo x >> "{counter}"\n'
            f'n=$(wc -l < "{counter}" | tr -d " ")\n'
            f'{{ echo "$PWD"; echo "$CARGO_MANIFEST_DIR"; printf \'%s\\n\' "$@"; echo; }} >> "{self.exe_log}"\n'
            f'for f in {failing}; do\n'
            f'  if [ "$f" = "$n" ]; then {failure}; exit 101; fi\n'
            "done\n"
            "exit 0\n")
        self.exe.chmod(0o755)
        output = self.dir / "cargo-output"
        output.write_text("\n".join(cargo_output_lines) + "\n")
        stub = self.dir / "cargo"
        stub.write_text(f'#!/bin/sh\nprintf \'%s\\n\' "$@" >> "{self.cargo_log}"\n'
                        f'cat "{output}"\nexit {cargo_status}\n')
        stub.chmod(0o755)

    def run_tool(self, *arguments):
        env = {**os.environ, "PATH": f"{self.dir}:{os.environ['PATH']}"}
        return subprocess.run([str(TOOL), *arguments], cwd=REPO, env=env, capture_output=True, text=True)

    def exe_calls(self):
        if not self.exe_log.exists():
            return []
        return [call.splitlines() for call in self.exe_log.read_text().split("\n\n") if call]

    def test_a_crate_name_selects_the_lib_tests_of_that_package(self):
        self.install([artifact(str(self.exe), self.manifest)])
        process = self.run_tool("2", "torchsnap-base", "paths::a")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(self.cargo_log.read_text().splitlines(),
                         ["test", "-p", "torchsnap-base", "--lib", "--no-run",
                          "--message-format=json-render-diagnostics"])

    def test_any_other_name_selects_an_integration_test_of_the_workspace(self):
        self.install([artifact(str(self.exe), self.manifest)])
        process = self.run_tool("1", "crash_hook", "a_test")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(self.cargo_log.read_text().splitlines(),
                         ["test", "--workspace", "--test", "crash_hook", "--no-run",
                          "--message-format=json-render-diagnostics"])

    def test_cargo_runs_once_however_often_the_tests_repeat(self):
        self.install([artifact(str(self.exe), self.manifest)])
        process = self.run_tool("4", "crash_hook", "a_test")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(self.cargo_log.read_text().count("--no-run"), 1)
        self.assertEqual(len(self.exe_calls()), 4)
        self.assertIn("4 of 4 runs passed", process.stdout)

    def test_the_executable_gets_the_names_exactly_and_the_package_directory(self):
        self.install([artifact(str(self.exe), self.manifest)])
        process = self.run_tool("1", "crash_hook", "a::one", "b::two words")
        self.assertEqual(process.returncode, 0, process.stderr)
        working, manifest_dir, *arguments = self.exe_calls()[0]
        self.assertEqual(pathlib.Path(working).resolve(), self.package.resolve())
        self.assertEqual(manifest_dir, str(self.package))
        self.assertEqual(arguments, ["--exact", "a::one", "b::two words"])

    def test_a_failing_run_is_reported_with_its_test_and_fails_the_tool(self):
        self.install([artifact(str(self.exe), self.manifest)], failing_runs=(2,))
        process = self.run_tool("3", "crash_hook", "a::first")
        self.assertEqual(process.returncode, 1)
        self.assertIn("run 1/3: passed", process.stdout)
        self.assertIn("run 2/3: FAILED a::first", process.stdout)
        self.assertIn("run 3/3: passed", process.stdout)
        self.assertIn("2 of 3 runs passed", process.stdout)

    def test_a_failure_without_a_test_name_still_fails_the_run(self):
        self.install([artifact(str(self.exe), self.manifest)], failing_runs=(1,), fail_without_name=True)
        process = self.run_tool("1", "crash_hook", "a::first")
        self.assertEqual(process.returncode, 1)
        self.assertIn("failed without naming a test", process.stdout)

    def test_a_failed_build_runs_no_test(self):
        self.install([artifact(str(self.exe), self.manifest)], cargo_status=101)
        process = self.run_tool("3", "crash_hook", "a_test")
        self.assertEqual(process.returncode, 2)
        self.assertIn("the build failed", process.stderr)
        self.assertEqual(self.exe_calls(), [])

    def test_artifacts_that_are_no_test_executables_are_ignored(self):
        self.install([
            "not json at all",
            json.dumps({"reason": "build-script-executed"}),
            artifact(str(self.dir / "dependency"), self.manifest, test=False),
            json.dumps({"reason": "compiler-artifact", "profile": {"test": True}, "executable": None,
                        "manifest_path": self.manifest}),
            artifact(str(self.exe), self.manifest),
        ])
        process = self.run_tool("1", "crash_hook", "a_test")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(len(self.exe_calls()), 1)

    def test_no_test_executable_stops_before_any_run(self):
        self.install([])
        process = self.run_tool("1", "crash_hook", "a_test")
        self.assertEqual(process.returncode, 2)
        self.assertIn("cargo built 0", process.stderr)

    def test_two_test_executables_stop_before_any_run(self):
        self.install([artifact(str(self.exe), self.manifest), artifact(str(self.exe), self.manifest)])
        process = self.run_tool("1", "crash_hook", "a_test")
        self.assertEqual(process.returncode, 2)
        self.assertIn("cargo built 2", process.stderr)
        self.assertEqual(self.exe_calls(), [])

    def test_bad_usage_is_refused_before_cargo(self):
        self.install([artifact(str(self.exe), self.manifest)])
        for arguments in ([], ["3"], ["3", "crash_hook"], ["0", "crash_hook", "t"], ["x", "crash_hook", "t"]):
            process = self.run_tool(*arguments)
            self.assertEqual(process.returncode, 2, arguments)
            self.assertIn("Usage", process.stderr)
        self.assertFalse(self.cargo_log.exists())


if __name__ == "__main__":
    unittest.main()
