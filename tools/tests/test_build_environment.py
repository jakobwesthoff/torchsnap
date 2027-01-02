# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the build environment that `.cargo/config.toml` and the
# profiles of the root `Cargo.toml` give cargo. The files are read as
# text: `tomllib` needs Python 3.11, and the CI runner's `python3` is not
# pinned.

import pathlib
import re
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
CARGO_CONFIG = REPO / ".cargo/config.toml"
CARGO_MANIFEST = REPO / "Cargo.toml"
ASSET_RECIPES = REPO / "just/assets.just"
MIN_MACOS = REPO / "packaging/macos/min-macos"


def table_section(text, header):
    """The lines of the table `header` (as written, brackets included), up
    to the next table header."""
    pattern = r"^" + re.escape(header) + r"\n(.*?)(?=^\[|\Z)"
    match = re.search(pattern, text, re.MULTILINE | re.DOTALL)
    return match.group(1) if match else ""


class DeploymentTargetTest(unittest.TestCase):
    def setUp(self):
        self.assertTrue(CARGO_CONFIG.is_file(), ".cargo/config.toml is missing")
        self.env = table_section(CARGO_CONFIG.read_text(), "[env]")

    def test_cargo_pins_the_minimum_macos_version_of_the_release(self):
        match = re.search(r'^MACOSX_DEPLOYMENT_TARGET = "([^"]+)"$', self.env, re.MULTILINE)
        pinned = match.group(1) if match else None
        self.assertEqual(pinned, MIN_MACOS.read_text().strip())

    def test_the_pin_yields_to_the_environment(self):
        # `just bundle` sets the variable itself. A plain string value
        # leaves cargo's `force` off, so that value wins over this one.
        line = re.search(r"^MACOSX_DEPLOYMENT_TARGET = .*$", self.env, re.MULTILINE)
        self.assertIsNotNone(line, "[env] does not set MACOSX_DEPLOYMENT_TARGET")
        self.assertRegex(line.group(0), r'^MACOSX_DEPLOYMENT_TARGET = "[^"]+"$')

    def test_the_app_icon_is_compiled_for_the_minimum_of_the_release(self):
        targets = re.findall(r"--minimum-deployment-target (\S+)", ASSET_RECIPES.read_text())
        self.assertEqual(targets, ['"$min_macos"'])
        self.assertIn("min_macos=$(tr -d '[:space:]' < packaging/macos/min-macos)", ASSET_RECIPES.read_text())


class SplitDebuginfoTest(unittest.TestCase):
    """kache runs dsymutil on every test executable it stores whose debug
    info is split, so test builds turn splitting off. Dependencies keep the
    dev profile's value and torchsnap-app keeps it for its stack tests."""

    def setUp(self):
        self.manifest = CARGO_MANIFEST.read_text()

    def values_in(self, header):
        section = table_section(self.manifest, header)
        return re.findall(r'^split-debuginfo = "([^"]*)"$', section, re.MULTILINE)

    def test_test_builds_do_not_split_debug_info(self):
        self.assertEqual(self.values_in("[profile.test]"), ["off"])

    def test_dependencies_keep_the_dev_profiles_value(self):
        self.assertEqual(self.values_in('[profile.test.package."*"]'), ["unpacked"])

    def test_the_app_keeps_split_debug_info_for_its_stack_tests(self):
        self.assertEqual(self.values_in("[profile.test.package.torchsnap-app]"), ["unpacked"])


if __name__ == "__main__":
    unittest.main()
