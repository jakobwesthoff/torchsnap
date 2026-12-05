# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/stamp-gadget-api, which `just build-gadget` runs so a
# built gadget declares the gadget API of the WIT package it was built
# against.

import pathlib
import subprocess
import sys
import tempfile
import tomllib
import unittest

TOOL = pathlib.Path(__file__).resolve().parent.parent / "stamp-gadget-api"
REPO = pathlib.Path(__file__).resolve().parents[2]
WIT = REPO / "gadgets" / "gadget-sdk" / "wit" / "torchsnap-gadget.wit"

MANIFEST = """\
# A comment above the table.
[gadget]
id = "hello"
name = "Hello"
wasm = "hello.wasm"

[permissions]
clipboard = true
"""


def run(manifest, wit=WIT):
    return subprocess.run(
        [sys.executable, "-I", str(TOOL), str(manifest), str(wit)],
        capture_output=True,
        text=True,
    )


class StampGadgetApiTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self._tmp.name)
        self.manifest = self.dir / "manifest.toml"
        self.manifest.write_text(MANIFEST)
        self.wit = self.dir / "gadget.wit"
        self.wit.write_text("/// docs\npackage torchsnap:gadget@0.3.0;\n\ninterface x {}\n")

    def tearDown(self):
        self._tmp.cleanup()

    def api_of(self, path=None):
        with open(path or self.manifest, "rb") as handle:
            return tomllib.load(handle)["gadget"].get("api")

    def test_adds_the_api_at_the_end_of_the_gadget_table(self):
        result = run(self.manifest, self.wit)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.api_of(), "0.3")
        lines = self.manifest.read_text().splitlines()
        self.assertEqual(lines[5], 'api = "0.3"')
        self.assertEqual(lines[6], "level = 1")
        self.assertEqual(lines[7], "")
        self.assertEqual(lines[8], "[permissions]")

    def test_replaces_a_stale_api_in_place(self):
        self.manifest.write_text(MANIFEST.replace('name = "Hello"\n', 'name = "Hello"\napi = "0.2"\n'))
        self.assertEqual(run(self.manifest, self.wit).returncode, 0)
        text = self.manifest.read_text()
        self.assertEqual(text.count("api ="), 1)
        self.assertEqual(self.api_of(), "0.3")
        self.assertIn('name = "Hello"\napi = "0.3"\nlevel = 1\n', text)

    def level_of(self, path=None):
        with open(path or self.manifest, "rb") as handle:
            return tomllib.load(handle)["gadget"].get("level")

    def test_declares_level_one_when_the_manifest_has_no_level(self):
        self.assertEqual(run(self.manifest, self.wit).returncode, 0)
        self.assertEqual(self.level_of(), 1)

    def test_keeps_the_level_a_manifest_declares(self):
        self.manifest.write_text(MANIFEST.replace('wasm = "hello.wasm"\n', 'wasm = "hello.wasm"\nlevel = 2\n'))
        self.assertEqual(run(self.manifest, self.wit).returncode, 0)
        self.assertEqual(self.level_of(), 2)
        self.assertEqual(self.manifest.read_text().count("level ="), 1)

    def test_a_level_key_of_another_table_does_not_count(self):
        self.manifest.write_text(MANIFEST + "\n[extra]\nlevel = 7\n")
        self.assertEqual(run(self.manifest, self.wit).returncode, 0)
        self.assertEqual(self.level_of(), 1)

    def test_a_second_run_changes_nothing(self):
        run(self.manifest, self.wit)
        once = self.manifest.read_text()
        run(self.manifest, self.wit)
        self.assertEqual(self.manifest.read_text(), once)

    def test_follows_the_package_version_of_the_wit_file(self):
        self.wit.write_text("package torchsnap:gadget@1.12.4;\n")
        run(self.manifest, self.wit)
        self.assertEqual(self.api_of(), "1.12")

    def test_the_gadget_table_may_be_the_last_one(self):
        self.manifest.write_text('[gadget]\nid = "x"\nwasm = "x.wasm"')
        self.assertEqual(run(self.manifest, self.wit).returncode, 0)
        self.assertEqual(self.api_of(), "0.3")

    def test_leaves_an_api_key_of_another_table_alone(self):
        self.manifest.write_text(MANIFEST + 'api = "keep"\n')
        run(self.manifest, self.wit)
        with open(self.manifest, "rb") as handle:
            self.assertEqual(tomllib.load(handle)["permissions"]["api"], "keep")
        self.assertEqual(self.api_of(), "0.3")

    def test_a_manifest_without_a_gadget_table_fails_and_stays_as_it_was(self):
        self.manifest.write_text("[permissions]\nclipboard = true\n")
        result = run(self.manifest, self.wit)
        self.assertEqual(result.returncode, 1)
        self.assertIn("[gadget]", result.stderr)
        self.assertEqual(self.manifest.read_text(), "[permissions]\nclipboard = true\n")

    def test_a_wit_file_without_a_package_line_fails(self):
        self.wit.write_text("interface x {}\n")
        result = run(self.manifest, self.wit)
        self.assertEqual(result.returncode, 1)
        self.assertIn("package", result.stderr)
        self.assertEqual(self.manifest.read_text(), MANIFEST)

    def test_a_missing_manifest_fails(self):
        result = run(self.dir / "absent.toml", self.wit)
        self.assertEqual(result.returncode, 1)

    def test_every_gadget_manifest_of_the_repository_carries_the_current_api(self):
        self.assertEqual(run(self.manifest, WIT).returncode, 0)
        expected = self.api_of()
        for manifest in sorted((REPO / "gadgets").glob("*/manifest.toml")):
            with self.subTest(gadget=manifest.parent.name):
                self.assertEqual(self.api_of(manifest), expected)
                self.assertIsNotNone(self.level_of(manifest))


if __name__ == "__main__":
    unittest.main()
