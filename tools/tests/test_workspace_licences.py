# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Every package of the two workspaces declares a licence. A licence
# audit over a whole workspace (cargo-deny, `cargo about --workspace`)
# fails on a package without one, also on a crate that is not shipped.

import json
import pathlib
import shutil
import subprocess
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
MANIFESTS = ("Cargo.toml", "gadgets/Cargo.toml")


def workspace_packages(manifest):
    result = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--offline", "--locked", "--format-version", "1",
         "--manifest-path", str(REPO / manifest)],
        capture_output=True, text=True, check=True,
    )
    return json.loads(result.stdout)["packages"]


class WorkspaceLicenceTest(unittest.TestCase):
    def setUp(self):
        if shutil.which("cargo") is None:
            self.skipTest("cargo is not installed")

    def test_every_package_declares_a_licence(self):
        for manifest in MANIFESTS:
            unlicensed = [
                p["name"] for p in workspace_packages(manifest)
                if not (p["license"] or p["license_file"])
            ]
            with self.subTest(manifest=manifest):
                self.assertEqual(unlicensed, [], "declare `license` in their Cargo.toml")

    def test_the_tools_are_in_the_root_workspace(self):
        # Guards the test above: it must keep seeing the crates it was written for.
        names = [p["name"] for p in workspace_packages("Cargo.toml")]
        self.assertIn("torchsnap-sign-update", names)
        self.assertIn("torchsnap-gadget-tool", names)


if __name__ == "__main__":
    unittest.main()
