# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks of `just test-gadget`. A stub `cargo` first on PATH records its
# working directory and each argument, so the recipe runs in a second
# without building anything. `rustc` stays the real one, since the recipe
# asks it for the host triple.

import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent


def host_triple():
    output = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    return re.search(r"^host: (\S+)$", output, re.MULTILINE).group(1)


class TestGadgetRecipeTest(unittest.TestCase):
    def setUp(self):
        if shutil.which("just") is None:
            self.skipTest("just is not installed")

    def run_with_stub_cargo(self, *arguments):
        """Run `just test-gadget <arguments>`; return the process and the
        stub's calls, each a list of its working directory and arguments,
        or None when cargo was never called."""
        with tempfile.TemporaryDirectory() as directory:
            log = pathlib.Path(directory) / "calls.log"
            stub = pathlib.Path(directory) / "cargo"
            # One line per argument keeps an argument with a space whole;
            # an empty line ends each call.
            stub.write_text(f'#!/bin/sh\n{{ echo "$PWD"; printf \'%s\\n\' "$@"; echo; }} >> "{log}"\n')
            stub.chmod(0o755)
            env = {**os.environ, "PATH": f"{directory}:{os.environ['PATH']}"}
            process = subprocess.run(["just", "test-gadget", *arguments], cwd=REPO, env=env,
                                     capture_output=True, text=True)
            if not log.exists():
                return process, None
            calls = [call.splitlines() for call in log.read_text().split("\n\n") if call]
            return process, calls

    def test_the_recipe_runs_one_gadget_on_the_host_triple(self):
        process, calls = self.run_with_stub_cargo("template")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [[str(REPO / "gadgets"), "test", "--manifest-path", "template/Cargo.toml",
                                  "--target", host_triple()]])

    def test_further_arguments_reach_cargo_whole(self):
        process, calls = self.run_with_stub_cargo("calculator", "the inline", "--", "--nocapture")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls[0][-3:], ["the inline", "--", "--nocapture"])
        self.assertEqual(calls[0][1:3], ["test", "--manifest-path"])
        self.assertEqual(calls[0][3], "calculator/Cargo.toml")

    def test_an_unknown_crate_stops_before_cargo(self):
        process, calls = self.run_with_stub_cargo("nope")
        self.assertNotEqual(process.returncode, 0)
        self.assertIn("no crate at gadgets/nope/", process.stderr)
        self.assertIsNone(calls)

    def test_just_lists_the_recipe(self):
        summary = subprocess.run(["just", "--summary"], cwd=REPO, capture_output=True, text=True,
                                 check=True).stdout.split()
        self.assertIn("test-gadget", summary)


if __name__ == "__main__":
    unittest.main()
