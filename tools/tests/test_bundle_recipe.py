# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The pack recipe of just/bundle.just writes the file that the bundle
# manifest reads, and the recipes that build the app build its helpers
# in the same cargo call.

import pathlib
import re
import unittest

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
        self.assertIn("Torchsnap-x86_64.AppImage", body)
        self.assertIn("tools/with-release-env", body)
        self.assertIn("--pubkey-file packaging/updater/pubkey.txt", body)

    def test_both_linux_recipes_stage_the_resources_first(self):
        for recipe in ("bundle", "bundle-smoke"):
            self.assertIn("bundle-resources", re.search(rf"(?m)^{recipe}:([^\n]*)", LINUX).group(1))


if __name__ == "__main__":
    unittest.main()
