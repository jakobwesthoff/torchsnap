# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/test-instance-socket, the one place outside the app that
# knows where the control socket of a profile lives.

import pathlib
import subprocess
import unittest

TOOL = pathlib.Path(__file__).resolve().parent.parent / "test-instance-socket"


class TestInstanceSocketTest(unittest.TestCase):
    def test_command_line_prints_the_socket_in_the_run_directory_of_the_profile(self):
        result = subprocess.run(
            [str(TOOL), "/tmp/ts-bench.abc"], capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "/tmp/ts-bench.abc/run/control.sock\n")

    def test_wrong_argument_count_is_a_usage_error(self):
        for args in ([], ["a", "b"]):
            result = subprocess.run(
                [str(TOOL), *args], capture_output=True, text=True, check=False
            )
            self.assertEqual(result.returncode, 2)
            self.assertIn("Usage", result.stderr)

    def test_relative_profile_is_refused(self):
        # The app reads TORCHSNAP_PROFILE_DIR as an absolute path; a relative
        # one would name a socket nobody listens on.
        result = subprocess.run(
            [str(TOOL), "relative/profile"], capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("absolute", result.stderr)


if __name__ == "__main__":
    unittest.main()
