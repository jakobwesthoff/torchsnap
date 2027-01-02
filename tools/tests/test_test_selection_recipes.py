# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks of the test recipes that pass arguments on to cargo. A stub `cargo`
# first on PATH records each argument, so the recipes run in a second
# without building anything.

import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent

# The ui crate's visual test executable, and the window scenes of the app.
SCREENSHOT_TESTS = "binary(visual) | test(screenshots) | test(under_a_parent)"


class TestSelectionRecipes(unittest.TestCase):
    def setUp(self):
        if shutil.which("just") is None:
            self.skipTest("just is not installed")

    def run_with_stub_cargo(self, *arguments):
        """Run `just <arguments>`; return the process and the stub's calls,
        each a list of arguments, or None when cargo was never called."""
        with tempfile.TemporaryDirectory() as directory:
            log = pathlib.Path(directory) / "calls.log"
            stub = pathlib.Path(directory) / "cargo"
            # One line per argument keeps an argument with a space whole;
            # an empty line ends each call.
            stub.write_text(f'#!/bin/sh\n{{ printf \'%s\\n\' "$@"; echo; }} >> "{log}"\n')
            stub.chmod(0o755)
            env = {**os.environ, "PATH": f"{directory}:{os.environ['PATH']}"}
            process = subprocess.run(["just", *arguments], cwd=REPO, env=env,
                                     capture_output=True, text=True)
            if not log.exists():
                return process, None
            return process, [call.splitlines() for call in log.read_text().split("\n\n") if call]

    def test_test_target_passes_further_arguments_whole(self):
        process, calls = self.run_with_stub_cargo("test-target", "crash_hook", "a name with spaces",
                                                  "--", "--nocapture")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [["test", "--workspace", "--test", "crash_hook", "a name with spaces",
                                  "--", "--nocapture"]])

    def test_test_unit_passes_further_arguments_whole(self):
        process, calls = self.run_with_stub_cargo("test-unit", "torchsnap-ui", "keys::", "--", "--exact")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [["test", "-p", "torchsnap-ui", "--lib", "keys::", "--", "--exact"]])

    @unittest.skipUnless(sys.platform == "linux", "only Linux has a software renderer to select")
    def test_recipes_that_call_cargo_draw_with_the_renderer_of_the_references(self):
        names = ("VK_LOADER_DRIVERS_SELECT", "LIBGL_ALWAYS_SOFTWARE")
        for recipe in (("test-unit", "torchsnap-app"), ("test-target", "visual")):
            for preset, expected in (
                ({}, ("*lvp*", "1")),
                (dict(zip(names, ("*radeon*", "0"))), ("*radeon*", "0")),
            ):
                with self.subTest(recipe=recipe, preset=preset), tempfile.TemporaryDirectory() as directory:
                    log = pathlib.Path(directory) / "environment.log"
                    stub = pathlib.Path(directory) / "cargo"
                    stub.write_text(f'#!/bin/sh\nenv > "{log}"\n')
                    stub.chmod(0o755)
                    env = {key: value for key, value in os.environ.items() if key not in names}
                    env |= preset | {"PATH": f"{directory}:{os.environ['PATH']}"}
                    subprocess.run(["just", *recipe], cwd=REPO, env=env,
                                   capture_output=True, check=True)
                    seen = dict(line.split("=", 1) for line in log.read_text().splitlines() if "=" in line)
                    self.assertEqual(tuple(seen.get(name) for name in names), expected)

    def test_test_affected_runs_the_crates_and_everything_that_depends_on_them(self):
        process, calls = self.run_with_stub_cargo("test-affected", "torchsnap-ui", "torchsnap-base")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [["nextest", "run", "--workspace", "--no-fail-fast", "-E",
                                  "rdeps(torchsnap-ui) | rdeps(torchsnap-base)"]])

    def test_test_visual_runs_the_selection_the_nextest_group_holds(self):
        process, calls = self.run_with_stub_cargo("test-visual")
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(calls, [["nextest", "run", "--workspace", "--no-fail-fast", "-E", SCREENSHOT_TESTS]])

    def test_test_visual_update_leaves_out_the_tests_that_plant_a_change(self):
        process, calls = self.run_with_stub_cargo("test-visual-update")
        self.assertEqual(process.returncode, 0, process.stderr)
        (call,) = calls
        self.assertEqual(call[:4], ["nextest", "run", "--workspace", "--no-fail-fast"])
        for planted in ("a_changed_rendering", "the_tolerance"):
            self.assertIn(f"- test({planted})", call[-1])


class NextestConfigTest(unittest.TestCase):
    """The group of the screenshot tests and the profile that leaves them out.

    Both name the same selection as `just test-visual`. A test the group
    missed would render beside every other test; one the profile missed
    would run on a CI machine that is meant to skip the pixels.
    """

    def setUp(self):
        self.config = tomllib.loads((REPO / ".config/nextest.toml").read_text())

    def test_the_group_holds_two_renderers_at_most(self):
        self.assertEqual(self.config["test-groups"]["screenshots"], {"max-threads": 2})

    def test_the_default_profile_puts_the_screenshot_tests_in_the_group(self):
        (group, _first) = self.config["profile"]["default"]["overrides"]
        self.assertEqual(group, {"filter": SCREENSHOT_TESTS, "test-group": "screenshots"})

    def test_the_test_that_starts_first_exists(self):
        (_group, first) = self.config["profile"]["default"]["overrides"]
        self.assertEqual(set(first), {"filter", "priority"})
        match = re.fullmatch(r"binary\(visual\) & test\((\w+)\)", first["filter"])
        self.assertIsNotNone(match, first["filter"])
        source = (REPO / "crates/torchsnap-ui/tests/visual/main.rs").read_text()
        self.assertIn(match[1], re.findall(r"#\[test\]\nfn (\w+)\(", source))

    def test_the_ci_profile_leaves_the_screenshot_tests_out(self):
        profile = self.config["profile"]["without-screenshots"]
        self.assertEqual(profile["default-filter"], f"not ({SCREENSHOT_TESTS})")

    def test_the_ci_workflow_selects_that_profile(self):
        workflow = (REPO / ".github/workflows/ci.yml").read_text()
        self.assertIn("NEXTEST_PROFILE: without-screenshots", workflow)


if __name__ == "__main__":
    unittest.main()
