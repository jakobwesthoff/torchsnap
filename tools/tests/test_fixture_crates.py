# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the standalone wasm fixture crates of `torchsnap-gadget-runtime`.
# `just build-test-fixtures` builds each one with
# `cargo build --manifest-path`, and cargo refuses that when a root
# workspace above the crate does not list it. The root `exclude` names
# the fixtures directory only, which does not cover the crates below
# it, so every fixture declares an empty `[workspace]` of its own.

import pathlib
import shutil
import subprocess
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
FIXTURES = REPO / "crates/torchsnap-gadget-runtime/tests/fixtures"
MANIFESTS = sorted(FIXTURES.glob("*/Cargo.toml"))


class FixtureCratesTest(unittest.TestCase):
    def setUp(self):
        # Without cargo the check cannot run, and a skipped test would
        # read as a pass.
        self.assertIsNotNone(shutil.which("cargo"), "cargo is not on PATH")

    def test_the_fixture_crates_are_found(self):
        self.assertGreaterEqual(len(MANIFESTS), 7)

    def test_every_fixture_manifest_resolves_on_its_own(self):
        # `cargo metadata` fails with "current package believes it's in
        # a workspace when it's not" for a fixture the root workspace
        # does not know, the same error the recipe's build hits.
        for manifest in MANIFESTS:
            with self.subTest(fixture=manifest.parent.name):
                result = subprocess.run(
                    ["cargo", "metadata", "--no-deps", "--offline",
                     "--format-version", "1", "--manifest-path", str(manifest)],
                    cwd=REPO, capture_output=True, text=True)
                self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
