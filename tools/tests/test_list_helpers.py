# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/list-helpers, which the build recipes, the bundle tools
# and the signing recipe read the helper executables from.

import pathlib
import subprocess
import sys
import tempfile
import unittest

TOOL = pathlib.Path(__file__).resolve().parent.parent / "list-helpers"
REPO = TOOL.parent.parent

COMPILE = """
[[helper]]
name = "compile"
package = "torchsnap-helper-compile"
identifier = "app.torchsnap.helper.compile"
"""

SQL = """
[[helper]]
name = "sql"
package = "torchsnap-helper-sql"
identifier = "app.torchsnap.helper.sql"
"""


class ListHelpersTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.table = pathlib.Path(self._tmp.name) / "helpers.toml"

    def tearDown(self):
        self._tmp.cleanup()

    def run_tool(self, *args):
        return subprocess.run([sys.executable, "-I", str(TOOL), *args],
                              capture_output=True, text=True)

    def listing(self, toml, flag):
        self.table.write_text(toml)
        return self.run_tool("--table", str(self.table), flag)

    def assert_fails_naming(self, toml, text):
        result = self.listing(toml, "--executables")
        self.assertEqual((result.returncode, result.stdout), (1, ""))
        self.assertIn(text, result.stderr)

    def test_cargo_args_build_every_helper_in_one_call(self):
        result = self.listing(COMPILE + SQL, "--cargo-args")
        self.assertEqual(
            (result.returncode, result.stdout),
            (0, "-p torchsnap-helper-compile --bin torchsnap-helper-compile "
                "-p torchsnap-helper-sql --bin torchsnap-helper-sql\n"),
        )

    def test_executables_one_per_line_in_table_order(self):
        result = self.listing(COMPILE + SQL, "--executables")
        self.assertEqual(
            (result.returncode, result.stdout),
            (0, "torchsnap-helper-compile\ntorchsnap-helper-sql\n"),
        )

    def test_signing_pairs_each_executable_with_its_identifier(self):
        result = self.listing(COMPILE, "--signing")
        self.assertEqual(
            (result.returncode, result.stdout),
            (0, "torchsnap-helper-compile app.torchsnap.helper.compile\n"),
        )

    def test_a_missing_table_fails(self):
        result = self.run_tool("--table", str(self.table), "--executables")
        self.assertEqual(result.returncode, 1)
        self.assertIn("not found", result.stderr)

    def test_a_table_without_helpers_fails(self):
        self.assert_fails_naming("", "lists no [[helper]]")

    def test_a_package_that_is_not_named_after_the_helper_fails(self):
        self.assert_fails_naming(COMPILE.replace('"torchsnap-helper-compile"', '"compiler"'),
                                 "expected 'torchsnap-helper-compile'")

    def test_a_missing_or_unknown_key_fails(self):
        self.assert_fails_naming(COMPILE.replace('identifier = "app.torchsnap.helper.compile"\n',
                                                 ""), "must have exactly")
        self.assert_fails_naming(COMPILE + 'entitlements = "none"\n', "must have exactly")

    def test_a_name_that_is_not_lowercase_words_fails(self):
        self.assert_fails_naming(COMPILE.replace('name = "compile"', 'name = "Compile"'),
                                 "'Compile'")

    def test_a_duplicate_name_or_identifier_fails(self):
        self.assert_fails_naming(COMPILE + COMPILE, "duplicate helper name")
        self.assert_fails_naming(
            COMPILE + SQL.replace("app.torchsnap.helper.sql", "app.torchsnap.helper.compile"),
            "duplicate helper identifier",
        )

    def test_malformed_toml_fails(self):
        self.assert_fails_naming("[[helper]\n", "not valid TOML")

    def test_the_committed_table_has_no_problem(self):
        result = self.run_tool("--executables")
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        self.assertIn("torchsnap-helper-compile\n", result.stdout)

    def test_every_listed_package_is_a_workspace_member(self):
        result = self.run_tool("--executables")
        for executable in result.stdout.split():
            with self.subTest(executable=executable):
                self.assertTrue((REPO / "crates" / executable / "Cargo.toml").is_file())

    def test_every_helper_crate_with_an_executable_is_listed(self):
        listed = set(self.run_tool("--executables").stdout.split())
        crates = {main.parent.parent.name
                  for main in (REPO / "crates").glob("torchsnap-helper-*/src/main.rs")}
        self.assertEqual(crates - listed, set(), "helper crates missing from the table")


if __name__ == "__main__":
    unittest.main()
