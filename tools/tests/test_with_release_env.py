# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/with-release-env. The credential file is one the test
# writes with made-up values, and the command is `env`, which prints what
# it received, so nothing signs, notarizes or reads a real key.

import os
import pathlib
import subprocess
import tempfile
import unittest

TOOL = pathlib.Path(__file__).resolve().parent.parent / "with-release-env"

PASSWORD = "made-up-password-4417"


class WithReleaseEnvTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = pathlib.Path(scratch.name)
        self.env_file = self.scratch / "release.env"
        self.env_file.write_text(
            'APPLE_SIGNING_IDENTITY="Developer ID Application: Example (TEAM123456)"\n'
            "APPLE_API_KEY=FILEKEY\n"
            f"TORCHSNAP_UPDATER_KEY_PASSWORD='{PASSWORD}'\n"
        )

    def run_tool(self, *command, release_env=None, **env):
        """Run the tool with only the variables the test names, so the
        developer's own credentials never take part."""
        base = {"PATH": os.environ["PATH"], "HOME": str(self.scratch)}
        if release_env is not None:
            base["TORCHSNAP_RELEASE_ENV"] = str(release_env)
        return subprocess.run(
            [str(TOOL), *command], capture_output=True, text=True, env={**base, **env},
            stdin=subprocess.DEVNULL, timeout=30,
        )

    def received(self, **kwargs):
        result = self.run_tool("env", **kwargs)
        self.assertEqual(result.returncode, 0, result.stderr)
        return dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)

    def test_the_command_receives_the_variables_of_the_file(self):
        received = self.received(release_env=self.env_file)
        self.assertEqual(received["APPLE_API_KEY"], "FILEKEY")
        self.assertEqual(received["TORCHSNAP_UPDATER_KEY_PASSWORD"], PASSWORD)

    def test_a_variable_of_the_caller_wins_over_the_file(self):
        received = self.received(release_env=self.env_file, APPLE_API_KEY="CALLERKEY")
        self.assertEqual(received["APPLE_API_KEY"], "CALLERKEY")
        self.assertEqual(received["TORCHSNAP_UPDATER_KEY_PASSWORD"], PASSWORD)

    def test_the_default_file_is_release_env_below_the_config_directory(self):
        config = self.scratch / ".config/torchsnap"
        config.mkdir(parents=True)
        (config / "release.env").write_text("APPLE_API_KEY=DEFAULTKEY\n")
        self.assertEqual(self.received()["APPLE_API_KEY"], "DEFAULTKEY")

    def test_without_a_file_the_command_runs_with_the_environment_of_the_caller(self):
        received = self.received(release_env=self.scratch / "missing.env", APPLE_API_KEY="CALLERKEY")
        self.assertEqual(received["APPLE_API_KEY"], "CALLERKEY")
        self.assertNotIn("APPLE_SIGNING_IDENTITY", received)

    def test_the_command_keeps_its_arguments_whole(self):
        result = self.run_tool("printf", "%s|", "a b", "c", release_env=self.env_file)
        self.assertEqual(result.stdout, "a b|c|")

    def test_the_exit_status_of_the_command_is_the_exit_status_of_the_tool(self):
        result = self.run_tool("sh", "-c", "exit 7", release_env=self.env_file)
        self.assertEqual(result.returncode, 7)

    def test_a_missing_command_is_a_usage_error(self):
        result = self.run_tool(release_env=self.env_file)
        self.assertEqual(result.returncode, 2)
        self.assertIn("usage", result.stderr)


if __name__ == "__main__":
    unittest.main()
