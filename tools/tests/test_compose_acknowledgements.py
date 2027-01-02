# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/compose-acknowledgements and the packaging files around
# it (ADR 105): the one text file the Settings page opens.

import pathlib
import re
import subprocess
import tempfile
import unittest

from bundle_fixtures import MANIFEST, REQUIRED, manifest_entries, recipe_dependencies

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
TOOL = REPO / "tools/compose-acknowledgements"
BUNDLE_RECIPE = (REPO / "just/bundle.just").read_text()
MACOS_RECIPES = (REPO / "just/macos.just").read_text()
SOURCE = "target/acknowledgements/ACKNOWLEDGEMENTS.txt"
DESTINATION = "ACKNOWLEDGEMENTS.txt"


class PackagingFilesTest(unittest.TestCase):
    def test_the_manifest_ships_the_composed_file(self):
        self.assertIn((SOURCE, DESTINATION), manifest_entries(MANIFEST))

    def test_the_app_asks_for_the_shipped_file(self):
        self.assertIn(DESTINATION, REQUIRED.read_text().split())

    def test_the_separate_licence_files_still_ship(self):
        shipped = [destination for _, destination in manifest_entries(MANIFEST)]
        for name in (
            "licenses/Inter-OFL.txt",
            "licenses/GeistMono-OFL.txt",
            "licenses/Heroicons-MIT.txt",
            "licenses/Rust-crates.txt",
            "THIRD-PARTY-NOTICES",
        ):
            self.assertIn(name, shipped)

    def test_both_bundle_recipes_compose_it_after_the_crate_licences(self):
        for recipe, resources in (("bundle", "release-resources"), ("bundle-smoke", "bundle-resources")):
            self.assertIn(resources, recipe_dependencies(MACOS_RECIPES, recipe), recipe)
            steps = recipe_dependencies(BUNDLE_RECIPE, resources)
            self.assertLess(steps.index("stage-rust-licences"), steps.index("stage-acknowledgements"))

    def test_the_stage_recipe_writes_where_the_manifest_reads(self):
        path = re.search(r'ACKNOWLEDGEMENTS := "([^"]+)"', BUNDLE_RECIPE).group(1)
        self.assertEqual(path, SOURCE)
        recipe = BUNDLE_RECIPE[BUNDLE_RECIPE.index("stage-acknowledgements:"):].split("\n\n")[0]
        self.assertIn("tools/compose-acknowledgements", recipe)
        self.assertIn("ACKNOWLEDGEMENTS", recipe)


class ComposeTest(unittest.TestCase):
    def setUp(self):
        self.scratch = pathlib.Path(tempfile.mkdtemp(prefix="acknowledgements-test-"))
        self.addCleanup(lambda: subprocess.run(["rm", "-rf", str(self.scratch)]))
        self.sources = {
            "notices": "notice text\n",
            "inter": "inter licence text\n",
            "geist-mono": "geist mono licence text\n",
            "heroicons": "heroicons licence text\n",
            "noto-emoji": "noto emoji licence text\n",
            "rust-crates": "Licences of the Rust crates in Torchsnap\n\ncrate texts\n",
        }
        for name, text in self.sources.items():
            (self.scratch / name).write_text(text)

    def compose(self, **overrides):
        out = self.scratch / "out/ACKNOWLEDGEMENTS.txt"
        arguments = [str(TOOL), "--out", str(out)]
        for name in self.sources:
            arguments += [f"--{name}", str(overrides.get(name, self.scratch / name))]
        result = subprocess.run(arguments, capture_output=True, text=True)
        return result, out

    def test_the_file_holds_a_header_and_every_source_in_order(self):
        result, out = self.compose()
        self.assertEqual(result.returncode, 0, result.stderr)
        text = out.read_text()
        self.assertTrue(text.startswith("Acknowledgements\n"), text[:40])
        positions = [
            text.index(marker)
            for marker in (
                "notice text",
                "inter licence text",
                "geist mono licence text",
                "heroicons licence text",
                "noto emoji licence text",
                "crate texts",
            )
        ]
        self.assertEqual(positions, sorted(positions))

    def test_every_section_has_a_title_that_says_what_it_covers(self):
        result, out = self.compose()
        self.assertEqual(result.returncode, 0, result.stderr)
        text = out.read_text()
        for title in (
            "Third-party notices",
            "Inter typeface",
            "Geist Mono typeface",
            "Heroicons",
            "Noto Color Emoji font",
            "Rust crates",
        ):
            self.assertRegex(text, r"(?m)^\d\. " + title)

    def test_a_source_goes_in_unchanged(self):
        result, out = self.compose()
        self.assertEqual(result.returncode, 0, result.stderr)
        for text in self.sources.values():
            self.assertIn(text, out.read_text())

    def test_the_output_directory_is_created(self):
        result, out = self.compose()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(out.is_file())

    def test_a_missing_source_fails_and_writes_no_file(self):
        result, out = self.compose(heroicons=self.scratch / "nowhere")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("nowhere", result.stderr)
        self.assertFalse(out.exists())

    def test_an_empty_source_fails(self):
        (self.scratch / "inter").write_text("")
        result, out = self.compose()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("empty", result.stderr)
        self.assertFalse(out.exists())

    def test_a_missing_geist_mono_licence_fails(self):
        result, out = self.compose(**{"geist-mono": self.scratch / "nowhere"})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("nowhere", result.stderr)
        self.assertFalse(out.exists())

    def test_a_failed_run_keeps_the_previous_file(self):
        result, out = self.compose()
        self.assertEqual(result.returncode, 0, result.stderr)
        before = out.read_bytes()
        result, _ = self.compose(inter=self.scratch / "nowhere")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(out.read_bytes(), before)

    def test_the_defaults_read_the_notices_and_licences_of_the_repository(self):
        out = self.scratch / "default.txt"
        result = subprocess.run(
            [str(TOOL), "--out", str(out), "--rust-crates", str(self.scratch / "rust-crates")],
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        text = out.read_text()
        for path in (
            "THIRD-PARTY-NOTICES",
            "crates/torchsnap-ui/assets/fonts/LICENSE.txt",
            "crates/torchsnap-ui/assets/fonts/GeistMono-OFL.txt",
            "crates/torchsnap-ui/assets/heroicons/LICENSE",
            "assets/fonts/NotoColorEmoji-OFL.txt",
        ):
            self.assertIn((REPO / path).read_text().strip(), text, path)

    def test_every_licence_file_the_notices_name_is_in_the_file_as_text(self):
        """Somebody with an installed app has no checkout, so a path of the
        repository alone gives them no licence."""
        out = self.scratch / "default.txt"
        result = subprocess.run(
            [str(TOOL), "--out", str(out), "--rust-crates", str(self.scratch / "rust-crates")],
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        text = " ".join(out.read_text().split())
        notices = (REPO / "THIRD-PARTY-NOTICES").read_text()
        named = [path for path in re.findall(r"\(([\w.-]+(?:/[\w.-]+)+)\)", notices) if (REPO / path).is_file()]
        self.assertIn("crates/torchsnap-ui/src/theme/radix/LICENSE", named)
        missing = [path for path in named if " ".join((REPO / path).read_text().split()) not in text]
        self.assertEqual(missing, [])


if __name__ == "__main__":
    unittest.main()
