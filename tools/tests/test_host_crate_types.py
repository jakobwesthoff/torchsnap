# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the crate types of the root workspace's libraries
# (ADR 0073). Cargo reports them through `cargo metadata`, which reads
# the manifests without building anything.

import json
import pathlib
import shutil
import subprocess
import tomllib
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
ROOT_MANIFEST = REPO / "Cargo.toml"

# A `[lib]` target's `kind` lists its crate types, or `lib` when the
# manifest leaves them at the default.
LIBRARY_KINDS = {"lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro"}


def workspace_packages(manifest):
    """The packages of the workspace at `manifest`, as `cargo metadata` lists them."""
    result = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--offline", "--format-version", "1",
         "--manifest-path", str(manifest)],
        cwd=REPO, check=True, capture_output=True, text=True)
    return json.loads(result.stdout)["packages"]


class RootWorkspaceCrateTypesTest(unittest.TestCase):
    def setUp(self):
        # Without cargo the crate types cannot be checked, and a skipped
        # test would read as a pass.
        self.assertIsNotNone(shutil.which("cargo"), "cargo is not on PATH")
        self.packages = workspace_packages(ROOT_MANIFEST)

    def test_the_root_workspace_holds_the_app_crates_and_the_tools(self):
        # The release tool `torchsnap-sign-update` (ADR 0086) and the
        # gadget author tool `torchsnap-gadget-tool` build with the root
        # lockfile like the app crates.
        # Every directory below `crates/` is a member, and the two tools
        # are the only members outside it.
        crates = [
            tomllib.loads(manifest.read_text())["package"]["name"]
            for manifest in sorted((REPO / "crates").glob("*/Cargo.toml"))
        ]
        self.assertEqual(
            sorted(package["name"] for package in self.packages),
            sorted(crates + ["torchsnap-gadget-tool", "torchsnap-sign-update"]))

    def test_every_root_library_is_a_plain_rust_library(self):
        # The GPUI app links its libraries statically into one binary;
        # a `cdylib` or `staticlib` would only add build time.
        for package in self.packages:
            libs = [target for target in package["targets"]
                    if LIBRARY_KINDS.intersection(target["kind"])]
            for lib in libs:
                with self.subTest(package=package["name"]):
                    self.assertEqual(lib["crate_types"], ["lib"])


if __name__ == "__main__":
    unittest.main()
