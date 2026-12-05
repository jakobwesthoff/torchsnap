# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the crate types of the host libraries, as ADR 0070 decides
# them for the Tauri host and ADR 0073 keeps them for the root
# workspace. Cargo reports them through `cargo metadata`, which reads
# the manifests without building anything.

import json
import pathlib
import shutil
import subprocess
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
MANIFEST = REPO / "src-tauri/Cargo.toml"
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


def host_targets():
    """The build targets of the Tauri host package."""
    [package] = workspace_packages(MANIFEST)
    return package["targets"]


class HostCrateTypesTest(unittest.TestCase):
    def setUp(self):
        # Without cargo the pin cannot be checked, and a skipped test
        # would read as a pass.
        self.assertIsNotNone(shutil.which("cargo"), "cargo is not on PATH")
        libs = [target for target in host_targets()
                if LIBRARY_KINDS.intersection(target["kind"])]
        self.assertEqual([lib["name"] for lib in libs], ["torchsnap_lib"])
        self.lib = libs[0]

    def test_the_host_library_is_built_as_rlib_only(self):
        self.assertEqual(self.lib["crate_types"], ["rlib"])


class RootWorkspaceCrateTypesTest(unittest.TestCase):
    def setUp(self):
        self.assertIsNotNone(shutil.which("cargo"), "cargo is not on PATH")
        self.packages = workspace_packages(ROOT_MANIFEST)

    def test_the_root_workspace_holds_the_four_crates_and_the_release_tool(self):
        # The release tool `torchsnap-sign-update` (ADR 0086) builds with
        # the root lockfile like the four app crates.
        self.assertEqual(
            sorted(package["name"] for package in self.packages),
            ["torchsnap-app", "torchsnap-core", "torchsnap-platform",
             "torchsnap-sign-update", "torchsnap-ui"])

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
