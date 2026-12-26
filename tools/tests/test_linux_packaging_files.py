# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the tracked files of the Linux bundle in `packaging/linux/`:
# the desktop file, the MIME type, the manifest and the lists the bundle
# check reads. The names the Rust side looks up are tested in
# `crates/torchsnap-platform/src/resource_name_tests.rs`.

import configparser
import pathlib
import re
import shutil
import subprocess
import unittest
import xml.etree.ElementTree as ET

from bundle_fixtures import MANIFEST as MACOS_MANIFEST, manifest_entries

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
LINUX = REPO / "packaging/linux"
MANIFEST = LINUX / "resources.manifest"
DESKTOP = LINUX / "app.torchsnap.desktop"
MIME_XML = LINUX / "app.torchsnap.xml"
REQUIRED = LINUX / "required-files.txt"

GADGET_MIME_TYPE = "application/vnd.torchsnap.gadget+zip"
PREFIX = "share/torchsnap/"
# Files of the macOS bundle that Linux has no use for.
MACOS_ONLY = {"icon.icns", "Assets.car", "gadget-document.icns"}


def listed(path):
    return [
        line.strip()
        for line in path.read_text().splitlines()
        if line.strip() and not line.strip().startswith("#")
    ]


class DesktopFileTest(unittest.TestCase):
    def setUp(self):
        parser = configparser.RawConfigParser()
        parser.optionxform = str
        parser.read(DESKTOP)
        self.entry = parser["Desktop Entry"]

    def test_the_entry_starts_the_app_and_accepts_files(self):
        self.assertEqual(self.entry["Type"], "Application")
        self.assertEqual(self.entry["Exec"], "torchsnap %F")

    def test_the_app_id_names_icon_and_window_class(self):
        self.assertEqual(DESKTOP.name, "app.torchsnap.desktop")
        self.assertEqual(self.entry["Icon"], "app.torchsnap")
        self.assertEqual(self.entry["StartupWMClass"], "app.torchsnap")

    def test_a_toggle_start_asks_for_no_startup_notification(self):
        # A start that only toggles the launcher opens no window, so a
        # startup notification would leave the busy cursor running.
        self.assertEqual(self.entry["StartupNotify"], "false")

    def test_the_gadget_type_is_registered_to_the_app(self):
        self.assertEqual(self.entry["MimeType"], GADGET_MIME_TYPE + ";")

    @unittest.skipIf(shutil.which("desktop-file-validate") is None, "desktop-file-validate is missing")
    def test_the_validator_accepts_the_file(self):
        result = subprocess.run(["desktop-file-validate", str(DESKTOP)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


class MimeTypeTest(unittest.TestCase):
    def test_the_type_is_the_one_of_the_macos_bundle_with_the_same_extension(self):
        namespace = "{http://www.freedesktop.org/standards/shared-mime-info}"
        mime = ET.parse(MIME_XML).getroot().find(f"{namespace}mime-type")
        self.assertEqual(mime.get("type"), GADGET_MIME_TYPE)
        self.assertEqual(mime.find(f"{namespace}glob").get("pattern"), "*.torchsnap")

    def test_archive_programs_are_not_offered_for_a_gadget(self):
        # A type below `application/zip` is opened by every program that
        # opens zips. macOS does not register the type as a zip either.
        namespace = "{http://www.freedesktop.org/standards/shared-mime-info}"
        mime = ET.parse(MIME_XML).getroot().find(f"{namespace}mime-type")
        self.assertIsNone(mime.find(f"{namespace}sub-class-of"))

    def test_the_verifier_of_the_macos_bundle_names_the_same_type(self):
        self.assertIn(GADGET_MIME_TYPE, (REPO / "tools/verify-bundle").read_text())


class ManifestTest(unittest.TestCase):
    def setUp(self):
        self.entries = manifest_entries(MANIFEST)
        self.destinations = [destination for _, destination in self.entries]

    def test_every_shared_file_of_the_macos_manifest_ships_below_the_resource_directory(self):
        for source, destination in manifest_entries(MACOS_MANIFEST):
            if destination in MACOS_ONLY:
                continue
            with self.subTest(destination=destination):
                self.assertIn((source, PREFIX + destination), self.entries)

    def test_nothing_of_the_macos_bundle_ships_on_linux(self):
        for destination in MACOS_ONLY:
            self.assertFalse(any(d.endswith(destination) for d in self.destinations), destination)

    def test_the_noto_licence_and_font_ship_together(self):
        self.assertIn(("assets/fonts/NotoColorEmoji-OFL.txt", PREFIX + "licenses/NotoColorEmoji-OFL.txt"), self.entries)
        self.assertIn(("assets/fonts/TorchsnapEmoji.ttf", PREFIX + "fonts/TorchsnapEmoji.ttf"), self.entries)

    def test_every_source_outside_target_exists_in_the_checkout(self):
        for source, _ in self.entries:
            if not source.startswith("target/"):
                with self.subTest(source=source):
                    self.assertTrue(any((REPO / source).parent.glob(pathlib.Path(source).name)), source)

    def test_the_icon_tree_is_complete(self):
        for name in ("scalable/apps/app.torchsnap.svg", "256x256/apps/app.torchsnap.png"):
            self.assertTrue((LINUX / "icons" / name).is_file(), name)


class RequiredFilesTest(unittest.TestCase):
    def test_every_required_path_is_produced_by_a_manifest_line(self):
        destinations = [d for _, d in manifest_entries(MANIFEST)]
        for path in listed(REQUIRED):
            with self.subTest(path=path):
                directory = path.rstrip("/")
                self.assertTrue(
                    any(d == directory or directory.startswith(d.rstrip("/") + "/") or d.startswith(directory + "/")
                        for d in destinations),
                    path,
                )

    def test_the_gadget_directory_and_the_acknowledgements_are_required(self):
        required = listed(REQUIRED)
        self.assertIn(PREFIX + "gadgets/", required)
        self.assertIn(PREFIX + "ACKNOWLEDGEMENTS.txt", required)


class LimitsTest(unittest.TestCase):
    def test_the_glibc_limit_is_one_version(self):
        self.assertRegex((LINUX / "max-glibc").read_text().strip(), r"^\d+\.\d+$")

    def test_the_libraries_are_sonames_without_duplicates(self):
        libraries = listed(LINUX / "needed-libraries.txt")
        self.assertEqual(len(libraries), len(set(libraries)))
        for library in libraries:
            self.assertRegex(library, r"^lib[\w+-]+\.so\.\d+$")


if __name__ == "__main__":
    unittest.main()
