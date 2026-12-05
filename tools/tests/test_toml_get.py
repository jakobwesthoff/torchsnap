# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/toml-get, which the gadget recipes use to read the
# wasm file name and the crate name.

import pathlib
import subprocess
import sys
import tempfile
import unittest

TOOL = pathlib.Path(__file__).resolve().parent.parent / "toml-get"

SAMPLE = """\
[gadget]
wasm = "calculator.wasm"
priority = 3

[package]
name = "calculator-gadget"
"""


def run(path, key):
    return subprocess.run([sys.executable, "-I", str(TOOL), str(path), key],
                          capture_output=True, text=True)


class TomlGetTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.file = pathlib.Path(self._tmp.name) / "sample.toml"
        self.file.write_text(SAMPLE)

    def tearDown(self):
        self._tmp.cleanup()

    def test_prints_a_string_without_a_trailing_newline(self):
        result = run(self.file, "gadget.wasm")
        self.assertEqual((result.returncode, result.stdout), (0, "calculator.wasm"))

    def test_reads_a_key_of_another_table(self):
        self.assertEqual(run(self.file, "package.name").stdout, "calculator-gadget")

    def test_a_missing_key_fails_and_names_it(self):
        result = run(self.file, "gadget.missing")
        self.assertEqual(result.returncode, 1)
        self.assertIn("gadget.missing", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_a_value_that_is_not_a_string_fails(self):
        result = run(self.file, "gadget.priority")
        self.assertEqual(result.returncode, 1)
        self.assertIn("not a string", result.stderr)

    def test_a_missing_file_fails(self):
        result = run(self.file.with_name("absent.toml"), "gadget.wasm")
        self.assertEqual(result.returncode, 1)
        self.assertIn("cannot read", result.stderr)

    def test_a_key_below_a_string_fails(self):
        self.assertEqual(run(self.file, "gadget.wasm.deeper").returncode, 1)

    def test_a_document_that_is_not_toml_fails(self):
        self.file.write_text("[gadget\n")
        result = run(self.file, "gadget.wasm")
        self.assertEqual(result.returncode, 1)
        self.assertIn("not valid TOML", result.stderr)

    def test_missing_arguments_print_the_usage(self):
        result = subprocess.run([sys.executable, "-I", str(TOOL)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("Usage", result.stderr)

    def test_the_tool_needs_no_bun(self):
        self.assertNotIn("bun", TOOL.read_text().splitlines()[0])


if __name__ == "__main__":
    unittest.main()
