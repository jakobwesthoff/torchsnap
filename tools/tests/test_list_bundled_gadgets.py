# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/list-bundled-gadgets, which `just stage-bundled-gadgets`
# reads the ids of the bundled gadgets from.

import pathlib
import subprocess
import sys
import tempfile
import unittest

TOOL = pathlib.Path(__file__).resolve().parent.parent / "list-bundled-gadgets"
REPO = TOOL.parent.parent


class ListBundledGadgetsTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.file = pathlib.Path(self._tmp.name) / "bundled.toml"

    def tearDown(self):
        self._tmp.cleanup()

    def run_tool(self, *args):
        return subprocess.run([sys.executable, "-I", str(TOOL), *args],
                              capture_output=True, text=True)

    def listing(self, toml):
        self.file.write_text(toml)
        return self.run_tool(self.file)

    def test_prints_one_id_per_line_in_file_order(self):
        result = self.listing('gadgets = [\n    "calculator",\n    "bangs",\n]\n')
        self.assertEqual((result.returncode, result.stdout), (0, "calculator\nbangs\n"))

    def test_a_missing_file_warns_and_prints_nothing(self):
        result = self.run_tool(self.file.with_name("absent.toml"))
        self.assertEqual((result.returncode, result.stdout), (0, ""))
        self.assertIn("not found", result.stderr)

    def test_an_empty_list_warns_and_prints_nothing(self):
        result = self.listing("gadgets = []\n")
        self.assertEqual((result.returncode, result.stdout), (0, ""))
        self.assertIn("declares no gadgets", result.stderr)

    def test_an_absent_key_warns_and_prints_nothing(self):
        result = self.listing("other = 1\n")
        self.assertEqual((result.returncode, result.stdout), (0, ""))
        self.assertIn("declares no gadgets", result.stderr)

    def test_a_duplicate_id_fails_and_names_it(self):
        result = self.listing('gadgets = ["bangs", "awake", "bangs"]\n')
        self.assertEqual(result.returncode, 1)
        self.assertIn("duplicate gadget id", result.stderr)
        self.assertIn("bangs", result.stderr)

    def test_a_non_string_id_fails(self):
        result = self.listing('gadgets = ["bangs", 3]\n')
        self.assertEqual(result.returncode, 1)
        self.assertIn("non-string gadget id", result.stderr)

    def test_malformed_toml_fails(self):
        result = self.listing("gadgets = [\n")
        self.assertEqual(result.returncode, 1)
        self.assertIn("not valid TOML", result.stderr)

    def test_the_committed_list_has_no_problem(self):
        result = self.run_tool(REPO / "gadgets/bundled.toml")
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stderr, "")
        self.assertIn("app-torchsnap-calculator", result.stdout.split())


if __name__ == "__main__":
    unittest.main()
