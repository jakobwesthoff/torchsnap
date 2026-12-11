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
                             ("start.just", "start")]:
            with self.subTest(recipe=recipe):
                body = recipe_body((REPO / "just" / file).read_text(), recipe)
                builds = [line for line in body if "cargo build" in line or "cargo run" in line]
                self.assertEqual(len(builds), 1, builds)
                self.assertIn("-p torchsnap-app --bin torchsnap", builds[0])
                self.assertIn('"${helpers[@]}"', builds[0])
                self.assertIn("    helpers=$(tools/list-helpers --cargo-args)", body)

    def test_the_bundles_are_checked_with_their_helpers_running(self):
        for recipe in ("bundle", "bundle-smoke"):
            with self.subTest(recipe=recipe):
                checks = [line for line in recipe_body(MACOS, recipe) if "tools/verify-bundle" in line]
                self.assertEqual(len(checks), 1, checks)
                self.assertIn("--check-helpers", checks[0])


if __name__ == "__main__":
    unittest.main()
