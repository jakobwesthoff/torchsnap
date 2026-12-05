# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks of `just test-target`, `just test-unit` and `just test-repeat`. A
# stub `cargo` first on PATH records each argument, so the recipes run in
# a second without building anything. `test-repeat` hands over to
# `tools/test-repeat`, which `test_test_repeat.py` checks; here only the
# hand-over is checked.

import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent


class TestSelectionRecipes(unittest.TestCase):
    def setUp(self):
        if shutil.which("just") is None:
            self.skipTest("just is not installed")

    def run_with_stub_cargo(self, *arguments):
        """Run `just <arguments>`; return the process and the stub's calls,
        each a list of arguments, or None when cargo was never called."""
        with tempfile.TemporaryDirectory() as directory:
            log = pathlib.Path(directory) / "calls.log"
            stub = pathlib.Path(directory) / "cargo"
            # One line per argument keeps an argument with a space whole;
            # an empty line ends each call.
            stub.write_text(f'#!/bin/sh\n{{ printf \'%s\\n\' "$@"; echo; }} >> "{log}"\n')
            stub.chmod(0o755)
            env = {**os.environ, "PATH": f"{directory}:{os.environ['PATH']}"}
            process = subprocess.run(["just", *arguments], cwd=REPO, env=env,
                                     capture_output=True, text=True)
            if not log.exists():
                return process, None
            return process, [call.splitlines() for call in log.read_text().split("\n\n") if call]

    def test_test_target_builds_one_integration_test_of_the_workspace(self):
        process, calls = self.run_with_stub_cargo("test-target", "crash_hook")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [["test", "--workspace", "--test", "crash_hook"]])

    def test_test_target_passes_further_arguments_whole(self):
        process, calls = self.run_with_stub_cargo("test-target", "crash_hook", "a name with spaces",
                                                  "--", "--nocapture")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [["test", "--workspace", "--test", "crash_hook", "a name with spaces",
                                  "--", "--nocapture"]])

    def test_test_target_needs_a_name(self):
        process, calls = self.run_with_stub_cargo("test-target")
        self.assertNotEqual(process.returncode, 0)
        self.assertIsNone(calls)

    def test_test_unit_builds_only_the_lib_tests_of_one_crate(self):
        process, calls = self.run_with_stub_cargo("test-unit", "torchsnap-ui")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [["test", "-p", "torchsnap-ui", "--lib"]])

    def test_test_unit_passes_further_arguments_whole(self):
        process, calls = self.run_with_stub_cargo("test-unit", "torchsnap-ui", "keys::", "--", "--exact")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [["test", "-p", "torchsnap-ui", "--lib", "keys::", "--", "--exact"]])

    def test_test_unit_needs_a_crate(self):
        process, calls = self.run_with_stub_cargo("test-unit")
        self.assertNotEqual(process.returncode, 0)
        self.assertIsNone(calls)

    def test_test_affected_runs_the_crates_and_everything_that_depends_on_them(self):
        process, calls = self.run_with_stub_cargo("test-affected", "torchsnap-ui", "torchsnap-base")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [["nextest", "run", "--workspace", "--no-fail-fast", "-E",
                                  "rdeps(torchsnap-ui) | rdeps(torchsnap-base)"]])

    def test_test_affected_needs_a_crate(self):
        process, calls = self.run_with_stub_cargo("test-affected")
        self.assertNotEqual(process.returncode, 0)
        self.assertIsNone(calls)

    def test_test_repeat_hands_the_count_the_selection_and_the_names_to_the_tool(self):
        process, calls = self.run_with_stub_cargo("test-repeat", "3", "torchsnap-base", "paths::a", "paths::b")
        # The tool calls the stub with the selection, then finds no test
        # executable in its empty output and stops.
        self.assertEqual(process.returncode, 2, process.stderr)
        self.assertEqual(calls, [["test", "-p", "torchsnap-base", "--lib", "--no-run",
                                  "--message-format=json-render-diagnostics"]])

    def test_test_repeat_needs_a_count_a_selection_and_a_name(self):
        process, calls = self.run_with_stub_cargo("test-repeat", "3", "torchsnap-base")
        self.assertNotEqual(process.returncode, 0)
        self.assertIsNone(calls)

    def test_just_lists_the_recipes(self):
        summary = subprocess.run(["just", "--summary"], cwd=REPO, capture_output=True, text=True,
                                 check=True).stdout.split()
        for recipe in ("test-target", "test-unit", "test-repeat", "test-affected"):
            self.assertIn(recipe, summary)

    def test_the_existing_test_recipes_stay(self):
        summary = subprocess.run(["just", "--summary"], cwd=REPO, capture_output=True, text=True,
                                 check=True).stdout.split()
        for recipe in ("test", "test-workspace", "test-gadgets", "test-gadget", "test-visual"):
            self.assertIn(recipe, summary)


if __name__ == "__main__":
    unittest.main()
