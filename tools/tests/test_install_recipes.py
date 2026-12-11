# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the recipes a fresh checkout runs first: `asset-tray-icon`
# (part of `just install`) and `just doctor`. Both run against a PATH
# that holds only the programs the recipe itself needs plus stubs, so the
# result does not depend on what the machine has installed.

import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
JUST = shutil.which("just")
BASE_TIME = 1_000_000

# What a recipe's shebang line and its plumbing call. Everything else
# stays off the PATH, `magick` and `brew` in particular.
PLUMBING = ("env", "bash", "mktemp", "rm", "head", "tr", "grep", "sed")


def restricted_bin(directory):
    """A directory of symlinks to the plumbing programs, to use as PATH."""
    if shutil.which("just") is None:
        raise unittest.SkipTest("just is not installed")
    bin_dir = pathlib.Path(directory) / "bin"
    bin_dir.mkdir()
    for name in PLUMBING:
        (bin_dir / name).symlink_to(shutil.which(name))
    return bin_dir


def write_stub(path, body):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("#!/usr/bin/env bash\n" + body)
    path.chmod(0o755)


def run_just(bin_dir, working_directory, recipe):
    """Run `recipe` with `bin_dir` as the whole PATH."""
    return subprocess.run(
        [JUST, "--justfile", str(REPO / "Justfile"), "--working-directory", str(working_directory), recipe],
        env={**os.environ, "PATH": str(bin_dir)}, capture_output=True, text=True)


class TrayIconRecipeTest(unittest.TestCase):
    """`asset-tray-icon` regenerates the tracked tray icon only when needed.

    A fresh clone gives the source and the icon the same mtime. The
    recipe must count that as up to date, or `just install` needs
    ImageMagick 7 on every machine that never changed the source.
    """

    def run_recipe(self, source_age, tray_exists=True, with_magick=True):
        """Run the recipe in a scratch checkout, return (result, magick calls).

        `source_age` is how many seconds newer the source is than the
        tray icon (negative: older, zero: the same mtime).
        """
        with tempfile.TemporaryDirectory() as directory:
            bin_dir = restricted_bin(directory)
            checkout = pathlib.Path(directory) / "checkout"
            source = checkout / "assets/snappy-tray-template-3-44px.png"
            tray = checkout / "assets/tray-icon/tray-icon-template.png"
            source.parent.mkdir(parents=True)
            tray.parent.mkdir(parents=True)
            source.write_bytes(b"source")
            os.utime(source, (BASE_TIME + source_age, BASE_TIME + source_age))
            if tray_exists:
                tray.write_bytes(b"tray")
                os.utime(tray, (BASE_TIME, BASE_TIME))
            write_stub(checkout / "tools/png-to-alpha-mask", ': > "$2"\n')
            calls = pathlib.Path(directory) / "magick.log"
            if with_magick:
                write_stub(bin_dir / "magick", f'echo "$*" >> "{calls}"\n: > "${{@: -1}}"\n')
            result = run_just(bin_dir, checkout, "asset-tray-icon")
            return result, calls.read_text().splitlines() if calls.exists() else []

    def test_equal_mtimes_count_as_up_to_date_without_imagemagick(self):
        result, _ = self.run_recipe(source_age=0, with_magick=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Tray icon: up to date.", result.stdout)

    def test_an_older_source_counts_as_up_to_date(self):
        result, calls = self.run_recipe(source_age=-10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Tray icon: up to date.", result.stdout)
        self.assertEqual(calls, [])

    def test_a_newer_source_regenerates_the_icon_with_magick(self):
        result, calls = self.run_recipe(source_age=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Generating tray icon...", result.stdout)
        self.assertEqual(len(calls), 1)
        self.assertIn("-resize 44x44", calls[0])

    def test_a_missing_icon_is_generated_even_from_an_older_source(self):
        result, calls = self.run_recipe(source_age=-10, tray_exists=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(calls), 1)


@unittest.skipUnless(sys.platform == "linux", "the recipe picks its install hints by os()")
class DoctorHintsOnLinuxTest(unittest.TestCase):
    """`just doctor` on Linux names distribution packages, not Homebrew."""

    def run_doctor(self):
        with tempfile.TemporaryDirectory() as directory:
            return run_just(restricted_bin(directory), REPO, "doctor")

    def test_no_hint_names_homebrew(self):
        result = self.run_doctor()
        self.assertNotIn("brew install", result.stdout)

    def test_a_hint_names_the_distribution_package(self):
        result = self.run_doctor()
        self.assertIn("install the `jq` package of your distribution", result.stdout)
        self.assertIn("install the `ripgrep` package of your distribution", result.stdout)
        self.assertIn("install the `imagemagick` package of your distribution", result.stdout)

    def test_a_missing_magick_is_optional(self):
        result = self.run_doctor()
        required, _, optional = result.stdout.partition("Optional:")
        self.assertNotIn("magick", required)
        self.assertRegex(optional, r"-\S*\s+magick\s+missing .*regenerate the tray icon")


if __name__ == "__main__":
    unittest.main()
