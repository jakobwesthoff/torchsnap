# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks of `just build-gadget` and `just package-gadget`, which run the
# gadget author tool (`cargo torchsnap`, tools/gadget-tool) for a gadget
# under `gadgets/`.

import pathlib
import shutil
import subprocess
import tempfile
import unittest
import zipfile

REPO = pathlib.Path(__file__).resolve().parent.parent.parent


def just(*arguments, working_directory=REPO):
    return subprocess.run(
        ["just", "--justfile", str(REPO / "Justfile"), "--working-directory", str(working_directory),
         *arguments],
        capture_output=True, text=True)


class GadgetRecipesTest(unittest.TestCase):
    def setUp(self):
        if shutil.which("just") is None:
            self.skipTest("just is not installed")

    def test_build_gadget_runs_the_author_tool_on_the_gadget_directory(self):
        result = just("--dry-run", "build-gadget", "calculator")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('-p torchsnap-gadget-tool --bin cargo-torchsnap -- build "gadgets/calculator"',
                      result.stderr)

    def test_package_gadget_packs_without_building(self):
        result = just("--dry-run", "package-gadget", "calculator")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('-p torchsnap-gadget-tool --bin cargo-torchsnap -- pack "gadgets/calculator"',
                      result.stderr)
        self.assertNotIn("build", result.stderr.split("cargo-torchsnap", 1)[1].split("\n", 1)[0])

    def test_the_bangs_data_is_fetched_before_its_gadget_builds(self):
        result = just("--dry-run", "build-gadget", "bangs")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertLess(result.stderr.index("just ensure-bang-data"), result.stderr.index("cargo-torchsnap"))

    def test_no_recipe_uses_zip_or_the_retired_stamp_tool(self):
        for recipe in sorted((REPO / "just").glob("*.just")):
            text = recipe.read_text()
            with self.subTest(recipe=recipe.name):
                self.assertNotIn("zip -r", text)
                self.assertNotIn("stamp-gadget-api", text)
        self.assertFalse((REPO / "tools/stamp-gadget-api").exists())

    # The members the old recipe's `zip -r . -x 'target/*' 'Cargo.toml'
    # 'Cargo.lock' 'src/*' '.gitignore' '.git/*' '*.torchsnap'` made for
    # this tree, recorded with the real `zip`.
    TREE = [
        "manifest.toml", "demo.wasm", "README.md", "assets/bang.json", "assets/src/keep.txt",
        "migrations/001.sql", "Cargo.toml", "Cargo.lock", ".gitignore", "src/lib.rs",
        "target/debug/x", ".git/HEAD", "old.torchsnap", "assets/nested.torchsnap",
        "nested/target/z", "nested/Cargo.toml",
    ]
    MEMBERS = [
        "README.md", "assets/", "assets/bang.json", "assets/src/", "assets/src/keep.txt", "demo.wasm",
        "empty/", "manifest.toml", "migrations/", "migrations/001.sql", "nested/", "nested/Cargo.toml",
        "nested/target/", "nested/target/z",
    ]

    def test_package_gadget_makes_the_archive_the_zip_recipe_made(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            gadget = root / "gadgets" / "demo"
            for name in self.TREE:
                (gadget / name).parent.mkdir(parents=True, exist_ok=True)
                (gadget / name).write_text("x")
            (gadget / "empty").mkdir()
            # A manifest of the repository carries the current API; its
            # component is the file the tree already holds.
            manifest = (REPO / "gadgets/hello-world/manifest.toml").read_text()
            (gadget / "manifest.toml").write_text(
                manifest.replace("hello_world_gadget.wasm", "demo.wasm"))

            result = just("package-gadget", "demo", working_directory=root)
            self.assertEqual(result.returncode, 0, result.stderr)

            with zipfile.ZipFile(root / "gadgets" / "demo.torchsnap") as archive:
                self.assertEqual(sorted(archive.namelist()), sorted(self.MEMBERS))


if __name__ == "__main__":
    unittest.main()
