# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/private-dir. Every directory is made by the test inside
# its own temporary directory; no test touches /private/tmp. A directory
# of another user is faked by passing a uid that is not ours (the `uid`
# parameter of the functions), never by changing ownership. Fixture modes
# are set with chmod because mkdir's mode argument is masked by the umask.

import importlib.machinery
import importlib.util
import os
import pathlib
import stat
import subprocess
import sys
import tempfile
import unittest

TOOL = pathlib.Path(__file__).resolve().parent.parent / "private-dir"
ME = os.geteuid()
SOMEONE_ELSE = ME + 1


def load():
    loader = importlib.machinery.SourceFileLoader("private_dir", str(TOOL))
    spec = importlib.util.spec_from_loader("private_dir", loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


class PrivateDirCase(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        # realpath: the temporary directory of macOS lies below the /var link.
        self.base = pathlib.Path(os.path.realpath(self._tmp.name))
        os.chmod(self.base, 0o700)
        self.mod = load()

    def make(self, name, mode=0o700):
        path = self.base / name
        path.mkdir()
        os.chmod(path, mode)
        return path

    def mode(self, path):
        return stat.S_IMODE(os.lstat(path).st_mode)

    def run_tool(self, path):
        return subprocess.run(
            [sys.executable, "-I", str(TOOL), str(path)],
            capture_output=True, text=True, timeout=30, stdin=subprocess.DEVNULL,
        )


class ToolFileTest(PrivateDirCase):
    def test_the_tool_is_executable_and_names_python3(self):
        self.assertTrue(os.access(TOOL, os.X_OK))
        self.assertEqual(TOOL.read_text().splitlines()[0], "#!/usr/bin/env python3")


class CheckStatTest(PrivateDirCase):
    def test_an_own_directory_without_group_or_other_write_is_accepted(self):
        for mode in (0o700, 0o755, 0o750, 0o705):
            with self.subTest(mode=oct(mode)):
                path = self.make(f"d{mode:o}", mode)
                self.assertIsNone(self.mod.check_stat(os.lstat(path), ME))

    def test_a_directory_writable_by_group_or_others_is_refused(self):
        for mode in (0o770, 0o707, 0o777, 0o720, 0o702):
            with self.subTest(mode=oct(mode)):
                path = self.make(f"d{mode:o}", mode)
                message = self.mod.check_stat(os.lstat(path), ME)
                self.assertIn("writable by group or others", message)

    def test_a_directory_of_another_user_is_refused(self):
        path = self.make("foreign")
        self.assertIn("owned by uid", self.mod.check_stat(os.lstat(path), SOMEONE_ELSE))

    def test_a_symlink_is_refused(self):
        target = self.make("target")
        link = self.base / "link"
        link.symlink_to(target)
        self.assertIn("symbolic link", self.mod.check_stat(os.lstat(link), ME))

    def test_a_regular_file_is_refused(self):
        path = self.base / "file"
        path.write_text("x")
        self.assertIn("not a directory", self.mod.check_stat(os.lstat(path), ME))


class AncestorsTest(PrivateDirCase):
    def test_a_directory_below_our_own_private_one_is_accepted(self):
        self.assertIsNone(self.mod.check_ancestors(str(self.base / "new"), ME))

    def test_a_group_or_other_writable_parent_without_sticky_bit_is_refused(self):
        parent = self.make("open", 0o777)
        message = self.mod.check_ancestors(str(parent / "new"), ME)
        self.assertIn("writable", message)

    def test_a_writable_parent_with_sticky_bit_is_accepted(self):
        parent = self.make("sticky", 0o1777)
        self.assertIsNone(self.mod.check_ancestors(str(parent / "new"), ME))

    def test_a_parent_of_another_user_is_refused(self):
        parent = self.make("foreign")
        message = self.mod.check_ancestors(str(parent / "new"), SOMEONE_ELSE)
        self.assertIn("owned by uid", message)

    def test_a_symlink_ancestor_of_another_user_is_refused(self):
        real = self.make("real")
        link = self.base / "link"
        link.symlink_to(real)
        message = self.mod.check_ancestors(str(link / "new"), SOMEONE_ELSE)
        self.assertIn("owned by uid", message)

    def test_a_missing_parent_is_refused_without_creating_it(self):
        message = self.mod.check_ancestors(str(self.base / "absent" / "new"), ME)
        self.assertIn("parent", message)
        self.assertFalse((self.base / "absent").exists())

    def test_a_dangling_ancestor_link_is_refused_in_one_line(self):
        link = self.base / "dangling"
        link.symlink_to(self.base / "nowhere")
        message = self.mod.check_ancestors(str(link / "new"), ME)
        self.assertIn("parent", message)
        self.assertNotIn("\n", message)

    def test_a_symlink_to_a_writable_directory_is_refused_through_its_target(self):
        writable = self.make("writable", 0o777)
        link = self.base / "link"
        link.symlink_to(writable)
        message = self.mod.check_ancestors(str(link / "new"), ME)
        self.assertIn("writable", message)


class CommandLineTest(PrivateDirCase):
    def refused(self, path, phrase):
        result = self.run_tool(path)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertEqual(len(result.stderr.strip().splitlines()), 1, result.stderr)
        self.assertIn(phrase, result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def test_a_missing_directory_is_created_private_and_silently(self):
        path = self.base / "new"
        result = self.run_tool(path)
        self.assertEqual((result.returncode, result.stdout, result.stderr), (0, "", ""))
        self.assertEqual(self.mode(path), 0o700)

    def test_an_existing_private_directory_is_accepted_and_left_alone(self):
        path = self.make("existing")
        (path / "keep").write_text("x")
        self.assertEqual(self.run_tool(path).returncode, 0)
        self.assertEqual((path / "keep").read_text(), "x")

    def test_an_own_directory_with_mode_0755_is_tightened_to_0700(self):
        path = self.make("legacy", 0o755)
        self.assertEqual(self.run_tool(path).returncode, 0)
        self.assertEqual(self.mode(path), 0o700)

    def test_a_directory_writable_by_others_is_refused_and_not_changed(self):
        path = self.make("open", 0o777)
        self.refused(path, "writable by group or others")
        self.assertEqual(self.mode(path), 0o777)

    def test_a_symlink_to_a_good_directory_is_refused_and_the_target_untouched(self):
        target = self.make("target", 0o755)
        link = self.base / "link"
        link.symlink_to(target)
        before = os.lstat(target)
        self.refused(link, "symbolic link")
        after = os.lstat(target)
        self.assertEqual((before.st_mode, before.st_mtime_ns), (after.st_mode, after.st_mtime_ns))

    def test_a_dangling_symlink_is_refused_and_its_target_not_created(self):
        link = self.base / "link"
        link.symlink_to(self.base / "nowhere")
        self.refused(link, "symbolic link")
        self.assertFalse((self.base / "nowhere").exists())

    def test_a_regular_file_is_refused(self):
        path = self.base / "file"
        path.write_text("x")
        self.refused(path, "not a directory")

    def test_a_trailing_slash_is_refused_because_lstat_would_follow_a_link(self):
        target = self.make("target")
        link = self.base / "link"
        link.symlink_to(target)
        self.refused(f"{link}/", "normalised")
        self.refused(f"{self.base / 'plain'}/", "normalised")
        self.assertFalse((self.base / "plain").exists())

    def test_dot_segments_and_double_slashes_are_refused(self):
        self.refused(f"{self.base}/./x", "normalised")
        self.refused(f"{self.base}//x", "normalised")
        self.refused(f"{self.base}/a/../x", "normalised")

    def test_a_relative_path_is_refused(self):
        self.refused("relative/dir", "absolute")

    def test_a_missing_parent_is_refused_and_not_created(self):
        self.refused(self.base / "absent" / "new", "parent")
        self.assertFalse((self.base / "absent").exists())

    def test_a_parent_writable_by_others_without_sticky_bit_is_refused(self):
        parent = self.make("open", 0o777)
        self.refused(parent / "new", "writable")
        self.assertFalse((parent / "new").exists())

    def test_a_sticky_parent_is_accepted(self):
        parent = self.make("sticky", 0o1777)
        self.assertEqual(self.run_tool(parent / "new").returncode, 0)
        self.assertEqual(self.mode(parent / "new"), 0o700)


class PrepareTest(PrivateDirCase):
    def test_another_user_cannot_have_an_accepted_directory(self):
        path = self.make("existing")
        self.assertIsNotNone(self.mod.prepare(str(path), SOMEONE_ELSE))


if __name__ == "__main__":
    unittest.main()
