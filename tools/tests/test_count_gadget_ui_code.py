# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""Tests for tools/count-gadget-ui-code: which lines count, which files
are tests, and the output a place gets."""

import pathlib
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
TOOL = REPO / "tools/count-gadget-ui-code"


def run(*places: str) -> list[list[str]]:
    result = subprocess.run(
        [str(TOOL), *places], capture_output=True, text=True, check=True
    )
    return [line.split("\t") for line in result.stdout.splitlines()]


class CountTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.scratch = pathlib.Path(directory.name)

    def write(self, relative: str, text: str) -> None:
        path = self.scratch / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def test_blank_lines_never_count_and_comments_count_only_in_the_first_number(self):
        self.write("src/lib.rs", "//! A crate.\n\n/// A function.\nfn f() {}\n   \n// why\nfn g() {}\n")
        self.assertEqual(run(str(self.scratch / "src")), [[str(self.scratch / "src"), "5", "2"], ["total", "5", "2"]])

    def test_test_files_and_test_directories_are_left_out(self):
        self.write("src/lib.rs", "fn f() {}\n")
        self.write("src/lib_tests.rs", "fn t() {}\n")
        self.write("src/tests.rs", "fn t() {}\n")
        self.write("src/test_support.rs", "fn t() {}\n")
        self.write("src/tests/more.rs", "fn t() {}\n")
        [line, _total] = run(str(self.scratch / "src"))
        self.assertEqual(line[1:], ["1", "1"])

    def test_a_missing_place_is_marked_and_counts_nothing(self):
        self.write("src/lib.rs", "fn f() {}\n")
        missing = str(self.scratch / "absent")
        self.assertEqual(
            run(missing, str(self.scratch / "src")),
            [[missing, "-", "-"], [str(self.scratch / "src"), "1", "1"], ["total", "1", "1"]],
        )

    def test_every_default_place_exists(self):
        # A deleted place would print `-` and quietly drop out of the
        # total, so the default set names only places in the tree.
        lines = run()
        self.assertEqual(lines[-1][0], "total")
        missing = [line[0] for line in lines[:-1] if line[1] == "-"]
        self.assertEqual(missing, [])


if __name__ == "__main__":
    unittest.main()
