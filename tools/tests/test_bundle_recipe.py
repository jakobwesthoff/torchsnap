# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The pack recipe of just/bundle.just writes the file that the bundle
# manifest reads, and the recipes that build the app build its helpers
# in the same cargo call.

import os
import pathlib
import platform
import re
import shutil
import subprocess
import sys
import unittest

from bundle_fixtures import recipe_dependencies

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
RECIPE = (REPO / "just/bundle.just").read_text()
MACOS = (REPO / "just/macos.just").read_text()
LINUX = (REPO / "just/linux.just").read_text()


def recipe_body(text, name):
    """The indented lines of recipe `name`, attributes and comments
    above it left out."""
    lines = text.splitlines()
    start = next(i for i, line in enumerate(lines) if re.match(rf"^{re.escape(name)}\b[^:]*:", line))
    body = []
    for line in lines[start + 1:]:
        if line and not line.startswith(" "):
            break
        body.append(line)
    return body


class BundleRecipeTest(unittest.TestCase):
    def test_the_pack_recipe_writes_where_the_manifest_reads(self):
        manifest = (REPO / "packaging/macos/resources.manifest").read_text()
        path = re.search(r'MASCOT_PACK := "([^"]+)"', RECIPE).group(1)
        self.assertIn(f"{path} mascots.pack", manifest)

    def test_the_app_and_its_helpers_are_built_in_one_cargo_call(self):
        # The compile helper's engine hash covers wasmtime's features, and
        # cargo unifies features within one call only.
        for file, recipe in [("macos.just", "bundle"), ("macos.just", "bundle-smoke"),
                             ("linux.just", "bundle"), ("linux.just", "bundle-smoke"),
                             ("start.just", "start")]:
            with self.subTest(recipe=recipe):
                body = recipe_body((REPO / "just" / file).read_text(), recipe)
                builds = [line for line in body if "cargo build" in line or "cargo run" in line]
                self.assertEqual(len(builds), 1, builds)
                self.assertIn("-p torchsnap-app --bin torchsnap", builds[0])
                self.assertIn('"${helpers[@]}"', builds[0])
                self.assertIn("    helpers=$(tools/list-helpers --cargo-args)", body)

    def test_the_bundles_are_checked_with_their_helpers_running(self):
        for recipes, recipe in [(MACOS, "bundle"), (MACOS, "bundle-smoke"),
                                (LINUX, "bundle"), (LINUX, "bundle-smoke")]:
            with self.subTest(recipe=recipe):
                # A command continued with a backslash is one line.
                body = "\n".join(recipe_body(recipes, recipe)).replace("\\\n", " ")
                checks = [line for line in body.splitlines() if "tools/verify-bundle" in line]
                self.assertEqual(len(checks), 1, checks)
                self.assertIn("--check-helpers", checks[0])

    def test_the_linux_release_bundle_checks_glibc_and_build_paths(self):
        check = "\n".join(recipe_body(LINUX, "bundle"))
        self.assertIn("--check-glibc", check)
        self.assertIn("--check-paths", check)

    def test_the_glibc_check_runs_only_where_the_variable_of_the_container_is_set(self):
        for recipe in ("bundle", "tarball", "appimage"):
            with self.subTest(recipe=recipe):
                body = "\n".join(recipe_body(LINUX, recipe))
                self.assertIn('[ "${TORCHSNAP_CHECK_GLIBC:-}" = 1 ] && glibc=(--check-glibc)', body)
                self.assertNotRegex(body, r"verify-bundle[^\n]*--check-glibc")
        containerfile = (REPO / "packaging/linux/Containerfile").read_text()
        self.assertIn("TORCHSNAP_CHECK_GLIBC=1", containerfile)

    def test_the_linux_smoke_bundle_leaves_out_what_a_debug_build_cannot_pass(self):
        check = "\n".join(recipe_body(LINUX, "bundle-smoke"))
        self.assertNotIn("--check-glibc", check)
        self.assertNotIn("--check-paths", check)

    def test_the_linux_release_build_remaps_the_home_and_the_checkout(self):
        body = "\n".join(recipe_body(LINUX, "bundle"))
        self.assertIn("--remap-path-prefix=$HOME=/home", body)
        self.assertIn("--remap-path-prefix=$checkout=/torchsnap", body)

    def test_the_linux_packages_are_built_from_the_bundle(self):
        for recipe in ("tarball", "appimage"):
            with self.subTest(recipe=recipe):
                self.assertIn("bundle", re.search(rf"(?m)^{recipe}:([^\n]*)", LINUX).group(1).split())

    def test_the_linux_update_archive_is_the_signed_appimage(self):
        header = re.search(r"(?m)^update-archive:([^\n]*)", LINUX).group(1).split()
        self.assertEqual(header, ["build-sign-update", "appimage"])
        body = "\n".join(recipe_body(LINUX, "update-archive"))
        self.assertIn("Torchsnap-{{ LINUX_ARCH }}.AppImage", body)
        self.assertIn("tools/with-release-env", body)
        self.assertIn("--pubkey-file packaging/updater/pubkey.txt", body)

    def test_both_linux_recipes_stage_the_resources_first(self):
        for recipe, resources in (("bundle", "release-resources"), ("bundle-smoke", "bundle-resources")):
            self.assertIn(resources, re.search(rf"(?m)^{recipe}:([^\n]*)", LINUX).group(1))

    def test_a_release_takes_every_resource_and_its_own_gadgets(self):
        resources = recipe_dependencies(RECIPE, "bundle-resources")
        self.assertEqual(
            recipe_dependencies(RECIPE, "release-resources"),
            ["stage-release-gadgets" if name == "stage-bundled-gadgets" else name for name in resources])


@unittest.skipUnless(sys.platform == "linux" and shutil.which("just"), "needs a Linux host with just")
class LinuxArchitectureTest(unittest.TestCase):
    """What `just` makes of the Linux recipes for a named architecture,
    read from a dry run, which prints a recipe with its variables filled in."""

    def just(self, *args, arch=None):
        environment = {k: v for k, v in os.environ.items() if k != "TORCHSNAP_LINUX_ARCH"}
        if arch:
            environment["TORCHSNAP_LINUX_ARCH"] = arch
        result = subprocess.run(
            ["just", *args], cwd=REPO, capture_output=True, text=True, env=environment, check=True
        )
        return result.stdout + result.stderr

    def other_arch(self):
        return "aarch64" if platform.machine() == "x86_64" else "x86_64"

    def test_the_architecture_follows_the_machine(self):
        self.assertEqual(self.just("--evaluate", "LINUX_ARCH"), platform.machine())
        self.assertEqual(self.just("--evaluate", "LINUX_CROSS_TARGET"), "")

    def test_a_named_architecture_replaces_the_machines(self):
        arch = self.other_arch()
        self.assertEqual(self.just("--evaluate", "LINUX_ARCH", arch=arch), arch)
        self.assertEqual(self.just("--evaluate", "LINUX_CROSS_TARGET", arch=arch), f"{arch}-unknown-linux-gnu")

    def test_aarch64_is_linked_with_lld_and_x86_64_with_the_toolchains_default(self):
        self.assertIn("-fuse-ld=lld", self.just("--dry-run", "bundle", arch="aarch64"))
        self.assertNotIn("-fuse-ld=lld", self.just("--dry-run", "bundle", arch="x86_64"))

    def test_the_files_and_the_check_carry_the_architecture(self):
        arch = self.other_arch()
        tarball = self.just("--dry-run", "tarball", arch=arch)
        self.assertIn(f'directory="Torchsnap-$version-{arch}"', tarball)
        self.assertIn(f"Torchsnap-{arch}.tar.gz", tarball)
        self.assertIn(f"--arch {arch}", tarball)
        self.assertIn(f"--target {arch}-unknown-linux-gnu", tarball)
        self.assertIn(f"Torchsnap-{arch}.AppImage", self.just("--dry-run", "appimage", arch=arch))


if __name__ == "__main__":
    unittest.main()
