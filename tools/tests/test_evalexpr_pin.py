# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the evalexpr pin of ADR 0082. evalexpr 12.0.0 changed its
# licence from MIT to AGPL-3.0-only, which an MPL-2.0 app cannot ship.
# A `cargo update` or a loosened requirement in the calculator gadget
# would pull a later release into `gadgets/Cargo.lock` without any
# compile error, so the lock file and the licence cargo reports for it
# are checked here.

import json
import pathlib
import subprocess
import tomllib
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
GADGETS = REPO / "gadgets"
LOCK = GADGETS / "Cargo.lock"

PINNED_VERSION = "11.3.1"
ALLOWED_LICENCE = "MIT"


def locked_versions(lock_text, crate):
    """Every version of `crate` that the lock file text records."""
    packages = tomllib.loads(lock_text).get("package", [])
    return [p["version"] for p in packages if p["name"] == crate]


def metadata_licences(crate):
    """The (version, licence) pairs `cargo metadata` reports for `crate`
    in the gadgets workspace, resolved for the gadget target. `--locked`
    makes a stale lock file an error instead of letting cargo rewrite it
    to the version the manifests allow."""
    result = subprocess.run(
        ["cargo", "metadata", "--offline", "--locked", "--format-version", "1",
         "--filter-platform", "wasm32-wasip2",
         "--manifest-path", str(GADGETS / "Cargo.toml")],
        cwd=REPO, check=True, capture_output=True, text=True)
    packages = json.loads(result.stdout)["packages"]
    return [(p["version"], p["license"]) for p in packages if p["name"] == crate]


class LockedVersionHelperTest(unittest.TestCase):
    def test_reads_every_locked_version_of_a_crate(self):
        lock = (
            'version = 4\n'
            '[[package]]\nname = "evalexpr"\nversion = "13.1.0"\n'
            '[[package]]\nname = "evalexpr"\nversion = "11.3.1"\n'
            '[[package]]\nname = "regex"\nversion = "1.0.0"\n')
        self.assertEqual(locked_versions(lock, "evalexpr"), ["13.1.0", "11.3.1"])

    def test_a_planted_13_1_entry_differs_from_the_pin(self):
        lock = '[[package]]\nname = "evalexpr"\nversion = "13.1.0"\n'
        self.assertNotEqual(locked_versions(lock, "evalexpr"), [PINNED_VERSION])


class EvalexprPinTest(unittest.TestCase):
    def test_lock_file_holds_exactly_the_pinned_version(self):
        self.assertEqual(
            locked_versions(LOCK.read_text(), "evalexpr"), [PINNED_VERSION],
            "evalexpr 12.0.0 and later are AGPL-3.0-only (ADR 0082)")

    def test_cargo_reports_the_mit_licence_for_it(self):
        self.assertEqual(
            metadata_licences("evalexpr"), [(PINNED_VERSION, ALLOWED_LICENCE)])


if __name__ == "__main__":
    unittest.main()
