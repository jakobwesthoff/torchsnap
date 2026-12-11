# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/generate-licences and the packaging files around it
# (ADR 0042). The generation tests run the real cargo-about against
# fixture crates without dependencies, so they need no network; they
# skip when the pinned cargo-about is not installed.

import importlib.machinery
import pathlib
import re
import shutil
import subprocess
import tempfile
import tomllib
import types
import unittest

from bundle_fixtures import MANIFEST, REQUIRED, manifest_entries, recipe_dependencies

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
TOOL = REPO / "tools/generate-licences"
ABOUT_TOML = REPO / "packaging/licences/about.toml"
BUNDLE_RECIPE = (REPO / "just/bundle.just").read_text()
MACOS_RECIPES = (REPO / "just/macos.just").read_text()
PIN = REPO / "packaging/licences/cargo-about-version"
LICENCES_SOURCE = "target/licences/rust-crates.txt"
LICENCES_DESTINATION = "licenses/Rust-crates.txt"


def pinned_version():
    return PIN.read_text().strip()


def cargo_about_is_pinned():
    if shutil.which("cargo-about") is None:
        return False
    out = subprocess.run(["cargo-about", "--version"], capture_output=True, text=True)
    return out.stdout.strip() == "cargo-about " + pinned_version()


class PackagingFilesTest(unittest.TestCase):
    def test_the_manifest_ships_the_generated_file(self):
        self.assertIn((LICENCES_SOURCE, LICENCES_DESTINATION), manifest_entries(MANIFEST))

    def test_the_app_asks_for_the_shipped_file(self):
        self.assertIn(LICENCES_DESTINATION, REQUIRED.read_text().split())

    def test_both_bundle_recipes_generate_the_file_before_assembling(self):
        # Dependencies run before the recipe's own lines, which assemble.
        for recipe in ("bundle", "bundle-smoke"):
            self.assertIn("bundle-resources", recipe_dependencies(MACOS_RECIPES, recipe), recipe)
        self.assertIn("stage-rust-licences", recipe_dependencies(BUNDLE_RECIPE, "bundle-resources"))

    def test_the_generation_fetches_the_crates_of_every_platform_first(self):
        # The run is offline and reads licence texts from the cargo registry,
        # and no build has filled it by then.
        body = BUNDLE_RECIPE[BUNDLE_RECIPE.index("stage-rust-licences:"):].split("\n\n")[0]
        self.assertLess(body.index("cargo fetch --locked\n"), body.index("tools/generate-licences"))
        self.assertLess(body.index("cargo fetch --locked --manifest-path gadgets/Cargo.toml"),
                        body.index("tools/generate-licences"))

    def test_the_stage_recipe_writes_where_the_manifest_reads(self):
        path = re.search(r'RUST_LICENCES := "([^"]+)"', BUNDLE_RECIPE).group(1)
        self.assertEqual(path, LICENCES_SOURCE)
        recipe = BUNDLE_RECIPE[BUNDLE_RECIPE.index("stage-rust-licences:"):]
        self.assertIn("RUST_LICENCES", recipe.split("\n\n")[0])

    def test_the_pin_is_an_exact_version(self):
        self.assertRegex(pinned_version(), r"^\d+\.\d+\.\d+$")

    def test_the_install_recipe_installs_the_pinned_version_locked(self):
        recipe = BUNDLE_RECIPE[BUNDLE_RECIPE.index("install-cargo-about:"):].split("\n\n")[0]
        self.assertIn("cargo-about-version", recipe)
        self.assertIn("--locked", recipe)
        self.assertIn("--features cli", recipe)

    def test_the_allow_list_names_only_permissive_licences(self):
        accepted = tomllib.loads(ABOUT_TOML.read_text())["accepted"]
        forbidden = re.compile(r"GPL|AGPL|LGPL|SSPL|EUPL|CC-BY-SA|OSL|CPL|EPL")
        self.assertEqual([a for a in accepted if forbidden.search(a)], [])
        self.assertIn("MPL-2.0", accepted)  # the workspace crates
        self.assertIn("MIT", accepted)
        self.assertIn("Apache-2.0", accepted)

    def test_the_allow_list_has_no_duplicates(self):
        accepted = tomllib.loads(ABOUT_TOML.read_text())["accepted"]
        self.assertEqual(len(accepted), len(set(accepted)))


class GenerateTest(unittest.TestCase):
    def setUp(self):
        if not cargo_about_is_pinned():
            self.skipTest("cargo-about %s is not installed" % pinned_version())
        self.scratch = pathlib.Path(tempfile.mkdtemp(prefix="licences-test-"))
        self.addCleanup(shutil.rmtree, self.scratch, ignore_errors=True)

    def fixture(self, name, licence, workspace=False):
        """A crate without dependencies that declares `licence`."""
        root = self.scratch / name
        (root / "src").mkdir(parents=True)
        (root / "src/lib.rs").write_text("")
        manifest = '[package]\nname = "%s"\nversion = "1.0.0"\nedition = "2021"\nlicense = "%s"\n' % (
            name,
            licence,
        )
        if workspace:
            manifest += "\n[workspace]\n"
        (root / "Cargo.toml").write_text(manifest)
        subprocess.run(
            ["cargo", "generate-lockfile", "--offline"], cwd=root, check=True, capture_output=True
        )
        return root / "Cargo.toml"

    def generate(self, app, gadgets, config=ABOUT_TOML):
        out = self.scratch / "out/rust-crates.txt"
        result = subprocess.run(
            [
                str(TOOL),
                "--config", str(config),
                "--app-manifest", str(app),
                "--gadgets-manifest", str(gadgets),
                "--out", str(out),
            ],
            capture_output=True,
            text=True,
        )
        return result, out

    def test_allowed_licences_produce_one_file_with_every_crate(self):
        app = self.fixture("fixture-app", "MIT")
        gadgets = self.fixture("fixture-gadgets", "Apache-2.0", workspace=True)
        result, out = self.generate(app, gadgets)
        self.assertEqual(result.returncode, 0, result.stderr)
        text = out.read_text()
        self.assertIn("fixture-app 1.0.0", text)
        self.assertIn("fixture-gadgets 1.0.0", text)
        self.assertIn("Permission is hereby granted, free of charge", text)
        self.assertNotIn("&#x", text)  # licence text is not HTML escaped

    def test_a_disallowed_licence_fails_and_writes_no_file(self):
        app = self.fixture("fixture-app", "GPL-3.0-only")
        gadgets = self.fixture("fixture-gadgets", "MIT", workspace=True)
        result, out = self.generate(app, gadgets)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("GPL-3.0-only", result.stderr)
        self.assertFalse(out.exists())

    def test_a_disallowed_gadget_licence_fails_too(self):
        app = self.fixture("fixture-app", "MIT")
        gadgets = self.fixture("fixture-gadgets", "AGPL-3.0-only", workspace=True)
        result, out = self.generate(app, gadgets)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(out.exists())

    def test_a_missing_licence_field_fails(self):
        app = self.fixture("fixture-app", "MIT")
        gadgets = self.fixture("fixture-gadgets", "MIT", workspace=True)
        text = gadgets.read_text().replace('license = "MIT"\n', "")
        gadgets.write_text(text)
        result, out = self.generate(app, gadgets)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(out.exists())

    def test_a_failed_run_keeps_the_previous_file(self):
        app = self.fixture("fixture-app", "MIT")
        gadgets = self.fixture("fixture-gadgets", "MIT", workspace=True)
        result, out = self.generate(app, gadgets)
        self.assertEqual(result.returncode, 0, result.stderr)
        before = out.read_bytes()
        bad = self.fixture("bad-app", "GPL-3.0-only")
        result, _ = self.generate(bad, gadgets)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(out.read_bytes(), before)

    def test_the_allow_list_decides(self):
        app = self.fixture("fixture-app", "GPL-3.0-only")
        gadgets = self.fixture("fixture-gadgets", "MIT", workspace=True)
        config = self.scratch / "about.toml"
        config.write_text('accepted = ["MIT", "GPL-3.0-only"]\n')
        result, _ = self.generate(app, gadgets, config)
        self.assertEqual(result.returncode, 0, result.stderr)


    def test_the_app_part_lists_sqlite(self):
        """The app links SQLite through `torchsnap-storage` and
        `torchsnap-gadget-sql`, whose dependencies are for native targets
        only, so the app's part must name both crates of it."""
        out = self.scratch / "out/rust-crates.txt"
        result = subprocess.run([str(TOOL), "--out", str(out)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        app = out.read_text().split("Part 2 of 2", 1)[0]
        for name in ("rusqlite", "libsqlite3-sys", "torchsnap-gadget-sql"):
            listed = re.compile(r"^  %s \d" % re.escape(name), re.MULTILINE)
            self.assertIsNotNone(listed.search(app), name + " in the app part")

class ToolArgumentsTest(unittest.TestCase):
    def test_the_app_target_defaults_to_the_host_triple(self):
        loader = importlib.machinery.SourceFileLoader("generate_licences", str(TOOL))
        module = types.ModuleType(loader.name)
        module.__file__ = str(TOOL)
        loader.exec_module(module)
        report = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True)
        self.assertIn("host: " + module.host_triple() + "\n", report.stdout)

    def test_the_app_target_can_be_chosen(self):
        result = subprocess.run([str(TOOL), "--help"], capture_output=True, text=True)
        self.assertIn("--app-target", result.stdout)

    def test_a_missing_cargo_about_is_reported_with_the_install_command(self):
        result = subprocess.run(
            [str(TOOL), "--out", "/dev/null"],
            capture_output=True,
            text=True,
            env={"PATH": "/usr/bin:/bin"},
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("just install-cargo-about", result.stderr)


if __name__ == "__main__":
    unittest.main()
