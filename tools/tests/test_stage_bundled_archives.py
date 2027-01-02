# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/stage-bundled-archives. The tool has no `.py` suffix,
# so it is loaded by path. It never looks into an archive, so a few bytes
# stand in for each.

import contextlib
import io
import pathlib
import tempfile
import unittest

from support import load_tool

stage_tool = load_tool("stage-bundled-archives")


def run(*argv):
    """Runs the tool's main without its progress lines on stdout."""
    with contextlib.redirect_stdout(io.StringIO()):
        return stage_tool.main([str(arg) for arg in argv])


class StageBundledArchivesTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self._tmp.name)
        self.stage = self.dir / "bundled-gadgets"
        self.stage.mkdir()
        self.built = self.dir / "gadgets"
        self.built.mkdir()

    def tearDown(self):
        self._tmp.cleanup()

    def fresh(self, name, content=b"new"):
        """An archive as the gadget build just wrote it."""
        path = self.built / name
        path.write_bytes(content)
        return path

    def staged(self):
        """The names and bytes of what the stage holds."""
        return {path.name: path.read_bytes() for path in self.stage.iterdir()}

    def test_new_archive_is_copied(self):
        run(self.stage, self.fresh("app-torchsnap-awake.torchsnap"))
        self.assertEqual(self.staged(), {"app-torchsnap-awake.torchsnap": b"new"})

    def test_staged_copy_is_replaced(self):
        (self.stage / "app-torchsnap-calculator.torchsnap").write_bytes(b"old and longer")
        run(self.stage, self.fresh("app-torchsnap-calculator.torchsnap"))
        self.assertEqual(self.staged(), {"app-torchsnap-calculator.torchsnap": b"new"})

    def test_unlisted_archive_and_stray_entries_are_removed(self):
        (self.stage / "retired.torchsnap").write_bytes(b"old")
        (self.stage / ".stray").write_text("left over")
        (self.stage / "leftover-dir").mkdir()
        (self.stage / "leftover-dir/file").write_text("left over")
        run(self.stage, self.fresh("app-torchsnap-calculator.torchsnap"))
        self.assertEqual(self.staged(), {"app-torchsnap-calculator.torchsnap": b"new"})

    def test_no_archives_empties_the_stage(self):
        (self.stage / "app-torchsnap-calculator.torchsnap").write_bytes(b"old")
        run(self.stage)
        self.assertEqual(self.staged(), {})

    def test_missing_stage_dir_is_created(self):
        self.stage.rmdir()
        run(self.stage, self.fresh("app-torchsnap-awake.torchsnap"))
        self.assertEqual(self.staged(), {"app-torchsnap-awake.torchsnap": b"new"})


if __name__ == "__main__":
    unittest.main()
