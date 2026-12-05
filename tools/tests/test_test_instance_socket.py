# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/test-instance-socket, the one place outside the app that
# knows where the control socket of a profile lives.

import importlib.machinery
import importlib.util
import os
import pathlib
import subprocess
import sys
import unittest

MACOS_ONLY = "tools/test-instance-socket asks getconf for DARWIN_USER_TEMP_DIR, which only macOS has"

TOOL = pathlib.Path(__file__).resolve().parent.parent / "test-instance-socket"


def load():
    loader = importlib.machinery.SourceFileLoader("test_instance_socket", str(TOOL))
    spec = importlib.util.spec_from_loader("test_instance_socket", loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


class TestInstanceSocketTest(unittest.TestCase):
    def test_hash_is_fnv_1a_over_the_bytes(self):
        # The published FNV-1a 32-bit vectors: the empty input is the offset
        # basis, "a" and "foobar" are the reference values.
        module = load()
        self.assertEqual(module.short_hash(b""), 0x811C9DC5)
        self.assertEqual(module.short_hash(b"a"), 0xE40C292C)
        self.assertEqual(module.short_hash(b"foobar"), 0xBF9CF968)

    @unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
    def test_socket_lies_in_the_short_directory_below_the_user_temp_directory(self):
        module = load()
        user_temp = subprocess.check_output(
            ["getconf", "DARWIN_USER_TEMP_DIR"], text=True
        ).strip()
        self.assertTrue(user_temp.startswith("/") and user_temp.endswith("/"), user_temp)
        self.assertTrue(
            load().control_socket("/tmp/ts-bench.abc").startswith(user_temp),
            "the socket lies below the user temporary directory",
        )
        self.assertEqual(
            module.control_socket("/tmp/ts-bench.abc"),
            "%sts-%08x/control.sock" % (user_temp, module.short_hash(b"/tmp/ts-bench.abc")),
        )

    @unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
    def test_command_line_prints_the_socket_of_the_profile(self):
        result = subprocess.run(
            [str(TOOL), "/tmp/ts-bench.abc"], capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        expected = load().control_socket("/tmp/ts-bench.abc")
        self.assertEqual(result.stdout, expected + "\n")

    def run_with_getconf(self, output):
        """Runs the tool with a `getconf` that prints `output`."""
        import stat
        import tempfile

        with tempfile.TemporaryDirectory() as bin_dir:
            getconf = pathlib.Path(bin_dir) / "getconf"
            getconf.write_text(f"#!/bin/sh\nprintf '%s\\n' '{output}'\n")
            getconf.chmod(getconf.stat().st_mode | stat.S_IXUSR)
            env = {"PATH": bin_dir + os.pathsep + "/usr/bin:/bin"}
            return subprocess.run(
                [str(TOOL), "/tmp/ts-bench.abc"], capture_output=True, text=True, env=env, check=False
            )

    def test_an_answer_without_a_trailing_slash_is_joined(self):
        result = self.run_with_getconf("/var/folders/ab/T")
        self.assertEqual(result.returncode, 0, result.stderr)
        expected = "/var/folders/ab/T/ts-%08x/control.sock" % load().short_hash(b"/tmp/ts-bench.abc")
        self.assertEqual(result.stdout, expected + "\n")

    def test_an_empty_or_undefined_answer_is_refused(self):
        for answer in ("", "undefined", "relative/T/"):
            result = self.run_with_getconf(answer)
            self.assertEqual(result.returncode, 1, (answer, result.stderr))
            self.assertIn("DARWIN_USER_TEMP_DIR", result.stderr)
            self.assertEqual(result.stdout, "")

    def test_wrong_argument_count_is_a_usage_error(self):
        for args in ([], ["a", "b"]):
            result = subprocess.run(
                [str(TOOL), *args], capture_output=True, text=True, check=False
            )
            self.assertEqual(result.returncode, 2)
            self.assertIn("Usage", result.stderr)

    def test_relative_profile_is_refused(self):
        # The app reads TORCHSNAP_PROFILE_DIR as an absolute path; a relative
        # one would hash to a socket nobody listens on.
        result = subprocess.run(
            [str(TOOL), "relative/profile"], capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("absolute", result.stderr)


if __name__ == "__main__":
    unittest.main()
