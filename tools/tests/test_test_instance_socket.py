# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/test-instance-socket, the one place outside the app that
# knows where the control socket of a profile lives.

import importlib.machinery
import importlib.util
import pathlib
import subprocess
import unittest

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

    def test_socket_lies_in_the_short_directory_below_the_user_temp_directory(self):
        module = load()
        user_temp = subprocess.check_output(
            ["getconf", "DARWIN_USER_TEMP_DIR"], text=True
        ).strip()
        self.assertTrue(user_temp.startswith("/") and user_temp.endswith("/"), user_temp)
        self.assertEqual(
            module.control_socket("/tmp/ts-bench.abc"),
            "%sts-%08x/control.sock" % (user_temp, module.short_hash(b"/tmp/ts-bench.abc")),
        )

    def test_command_line_prints_the_socket_of_the_profile(self):
        result = subprocess.run(
            [str(TOOL), "/tmp/ts-bench.abc"], capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        expected = load().control_socket("/tmp/ts-bench.abc")
        self.assertEqual(result.stdout, expected + "\n")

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
