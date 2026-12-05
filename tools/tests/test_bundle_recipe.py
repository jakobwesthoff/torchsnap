# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Static checks of just/bundle.just. The recipe builds a release binary,
# which no unit test does, so the checks read its text and ask `just`
# whether the Justfile still parses with it.

import pathlib
import re
import shutil
import subprocess
import sys
import unittest

MACOS_ONLY = "the release and bundle recipes are macOS-only ([macos] in just/)"

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
RECIPE = (REPO / "just/bundle.just").read_text()


class BundleRecipeTest(unittest.TestCase):
    def test_the_justfile_imports_the_recipes_without_making_them_optional(self):
        justfile = (REPO / "Justfile").read_text()
        self.assertIn("import 'just/bundle.just'", justfile)
        self.assertNotIn("import?", justfile)

    @unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
    def test_just_lists_both_recipes(self):
        if shutil.which("just") is None:
            self.skipTest("just is not installed")
        summary = subprocess.run(
            ["just", "--summary"], cwd=REPO, capture_output=True, text=True, check=True
        ).stdout.split()
        self.assertIn("bundle", summary)
        self.assertIn("bundle-verify", summary)

    def test_the_release_target_dir_defaults_below_private_tmp(self):
        self.assertRegex(RECIPE, r'target_dir="\$\{TORCHSNAP_RELEASE_TARGET_DIR:-/private/tmp/')

    def test_a_target_dir_below_home_is_refused(self):
        self.assertRegex(RECIPE, r'"\$HOME"/\*\) .*exit 1')

    def test_the_build_directory_is_checked_before_anything_is_built(self):
        home_check = RECIPE.index('"$HOME"/*)')
        private = RECIPE.index('tools/private-dir "$target_dir"')
        self.assertLess(home_check, private)
        self.assertLess(private, RECIPE.index("just stage-bundled-gadgets"))
        self.assertLess(private, RECIPE.index("cargo build --release"))
        self.assertLess(private, RECIPE.index("\n    tools/bundle-app"))

    def test_a_refused_build_directory_stops_the_recipe_and_names_the_way_out(self):
        start = RECIPE.index('tools/private-dir "$target_dir"')
        handler = RECIPE[start : RECIPE.index("\n    }", start)]
        self.assertIn("|| {", handler)
        self.assertNotIn("|| true", handler)
        self.assertIn("exit 1", handler)
        self.assertIn("TORCHSNAP_RELEASE_TARGET_DIR", handler)

    def test_home_and_checkout_are_remapped_checkout_last(self):
        home = RECIPE.index("--remap-path-prefix=$HOME=")
        checkout = RECIPE.index("--remap-path-prefix=$checkout=")
        self.assertLess(home, checkout)

    def test_the_deployment_target_comes_from_the_min_macos_file(self):
        self.assertRegex(RECIPE, r"MACOSX_DEPLOYMENT_TARGET=.*packaging/macos/min-macos")

    def test_the_version_comes_from_the_app_crate(self):
        self.assertRegex(RECIPE, r'select\(\.name == "torchsnap-app"\)')

    def test_the_bundle_is_checked_for_paths_after_assembly(self):
        assemble = RECIPE.index("\n    tools/bundle-app")
        verify = RECIPE.index("\n    tools/verify-bundle")
        self.assertLess(assemble, verify)
        self.assertRegex(RECIPE[verify:], r"verify-bundle .*--check-paths")

    def test_the_recipe_builds_only_the_torchsnap_binary_in_release(self):
        self.assertRegex(RECIPE, r"cargo build --release -p torchsnap-app --bin torchsnap")

    def test_both_bundle_recipes_pack_the_mascots_before_assembling(self):
        for recipe in ("bundle:", "bundle-smoke:"):
            body = RECIPE[RECIPE.index(recipe):]
            self.assertLess(
                body.index("just stage-mascot-pack"),
                body.index("tools/bundle-app"),
                recipe,
            )

    def test_the_pack_recipe_writes_where_the_manifest_reads(self):
        manifest = (REPO / "packaging/macos/resources.manifest").read_text()
        path = re.search(r'MASCOT_PACK := "([^"]+)"', RECIPE).group(1)
        self.assertIn(f"{path} mascots.pack", manifest)


if __name__ == "__main__":
    unittest.main()
