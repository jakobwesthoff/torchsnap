# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/bundle-app: the layout, the Info.plist and the
# permissions of an assembled bundle, and the failures that must stop
# an assembly. The binary is a compiled stub, the resources a temporary
# tree that satisfies packaging/macos/resources.manifest.

import plistlib
import stat
import sys
import unittest

import bundle_fixtures as fx

MACOS_ONLY = "builds Mach-O stubs with the macOS toolchain (cc -arch arm64)"


def plist_of(app):
    return plistlib.loads((app / "Contents/Info.plist").read_bytes())


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class LayoutTest(fx.BundleCase):
    def test_binary_lands_in_macos_dir_as_torchsnap_and_is_executable(self):
        self.assemble_ok()
        binary = self.app / "Contents/MacOS/torchsnap"
        self.assertTrue(binary.is_file())
        self.assertEqual(stat.S_IMODE(binary.stat().st_mode), 0o755)

    def test_binary_is_executable_even_when_the_source_is_not(self):
        binary = fx.compile_stub(self.scratch)
        binary.chmod(0o600)
        self.assemble_ok(binary=binary)
        mode = (self.app / "Contents/MacOS/torchsnap").stat().st_mode
        self.assertEqual(stat.S_IMODE(mode), 0o755)

    def test_every_helper_lands_next_to_the_app_and_is_executable(self):
        binary = fx.compile_stub(self.scratch)
        for name in fx.helper_executables():
            (binary.parent / name).write_bytes(b"helper " + name.encode())
            (binary.parent / name).chmod(0o600)
        self.assemble_ok(binary=binary, helpers=False)
        for name in fx.helper_executables():
            with self.subTest(helper=name):
                helper = self.app / "Contents/MacOS" / name
                self.assertEqual(helper.read_bytes(), b"helper " + name.encode())
                self.assertEqual(stat.S_IMODE(helper.stat().st_mode), 0o755)

    def test_every_manifest_entry_is_copied_to_its_destination(self):
        self.assemble_ok()
        res = self.app / "Contents/Resources"
        self.assertEqual((res / "icon.icns").read_bytes(), b"stub assets/app-icon/compiled/AppIcon.icns")
        self.assertTrue((res / "Assets.car").is_file())
        self.assertTrue((res / "gadget-document.icns").is_file())
        self.assertTrue(any((res / "gadgets").glob("*.torchsnap")))
        self.assertTrue((res / "mascots.pack").is_file())

    def test_the_real_manifest_satisfies_the_required_resources(self):
        self.assemble_ok()
        res = self.app / "Contents/Resources"
        for line in fx.REQUIRED.read_text().splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            if line.endswith("/"):
                self.assertTrue(
                    any(p.is_file() for p in (res / line).rglob("*")), line
                )
            else:
                self.assertTrue((res / line).is_file(), line)

    def test_a_second_assembly_replaces_the_first(self):
        self.assemble_ok()
        stale = self.app / "Contents/Resources/stale.txt"
        stale.write_text("old")
        self.assemble_ok()
        self.assertFalse(stale.exists())

    def test_files_and_directories_have_fixed_permissions(self):
        for path in self.sources.rglob("*"):
            path.chmod(0o700 if path.is_dir() else 0o600)
        self.assemble_ok()
        for path in (self.app / "Contents/Resources").rglob("*"):
            expected = 0o755 if path.is_dir() else 0o644
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), expected, path)

    def test_no_apple_double_files_are_written(self):
        self.assemble_ok()
        self.assertEqual([p for p in self.app.rglob("._*")], [])


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class PlistTest(fx.BundleCase):
    def test_version_fills_both_version_keys(self):
        self.assemble_ok(version="0.17.0-beta.1")
        plist = plist_of(self.app)
        self.assertEqual(plist["CFBundleShortVersionString"], "0.17.0-beta.1")
        self.assertEqual(plist["CFBundleVersion"], "0.17.0-beta.1")

    def test_minimum_system_version_comes_from_the_min_macos_file(self):
        self.assemble_ok()
        expected = fx.MIN_MACOS.read_text().strip()
        self.assertEqual(plist_of(self.app)["LSMinimumSystemVersion"], expected)

    def test_a_given_min_macos_file_wins_over_the_default(self):
        other = self.scratch / "min-macos"
        other.write_text("13.4\n")
        self.assemble_ok(extra=["--min-macos", other])
        self.assertEqual(plist_of(self.app)["LSMinimumSystemVersion"], "13.4")

    def test_identity_and_execution_keys(self):
        self.assemble_ok()
        plist = plist_of(self.app)
        self.assertEqual(plist["CFBundleIdentifier"], "app.torchsnap")
        self.assertEqual(plist["CFBundleExecutable"], "torchsnap")
        self.assertEqual(plist["CFBundlePackageType"], "APPL")
        self.assertIs(plist["LSUIElement"], True)
        self.assertIs(plist["NSHighResolutionCapable"], True)
        self.assertIs(plist["CSResourcesFileMapped"], True)
        self.assertNotIn("LSRequiresCarbon", plist)

    def test_icon_keys_name_the_catalog_and_the_fallback(self):
        self.assemble_ok()
        plist = plist_of(self.app)
        self.assertEqual(plist["CFBundleIconName"], "AppIcon")
        self.assertEqual(plist["CFBundleIconFile"], "icon.icns")

    def test_gadget_archives_are_registered_as_an_owned_type(self):
        self.assemble_ok()
        plist = plist_of(self.app)
        exported = plist["UTExportedTypeDeclarations"][0]
        self.assertEqual(exported["UTTypeIdentifier"], "app.torchsnap.gadget")
        self.assertEqual(exported["UTTypeConformsTo"], ["public.data"])
        self.assertEqual(exported["UTTypeIconFile"], "gadget-document.icns")
        tags = exported["UTTypeTagSpecification"]
        self.assertEqual(tags["public.filename-extension"], ["torchsnap"])
        self.assertEqual(tags["public.mime-type"], ["application/vnd.torchsnap.gadget+zip"])
        document = plist["CFBundleDocumentTypes"][0]
        self.assertEqual(document["CFBundleTypeRole"], "Viewer")
        self.assertEqual(document["LSHandlerRank"], "Owner")
        self.assertEqual(document["LSItemContentTypes"], ["app.torchsnap.gadget"])
        self.assertEqual(document["CFBundleTypeIconFile"], "gadget-document.icns")

    def test_no_placeholder_survives(self):
        self.assemble_ok()
        text = (self.app / "Contents/Info.plist").read_text()
        self.assertNotRegex(text, r"@[A-Z_]+@")


class LinuxLayoutTest(fx.LinuxBundleCase):
    def test_the_executables_land_in_bin_and_are_executable(self):
        self.assemble_ok()
        names = ["torchsnap", *fx.helper_executables()]
        self.assertEqual(sorted(p.name for p in (self.prefix / "bin").iterdir()), sorted(names))
        for name in names:
            self.assertEqual(stat.S_IMODE((self.prefix / "bin" / name).stat().st_mode), 0o755, name)

    def test_the_helper_is_the_file_built_next_to_the_binary(self):
        self.assemble_ok()
        name = fx.helper_executables()[0]
        self.assertEqual((self.prefix / "bin" / name).read_bytes(), b"helper " + name.encode())

    def test_every_manifest_entry_lands_below_the_prefix(self):
        self.assemble_ok()
        for _, destination in fx.manifest_entries(fx.LINUX_MANIFEST):
            with self.subTest(destination=destination):
                self.assertTrue((self.prefix / destination).exists())

    def test_the_icon_tree_is_copied_as_it_is(self):
        self.assemble_ok()
        icons = self.prefix / "share/icons/hicolor"
        self.assertTrue((icons / "scalable/apps/app.torchsnap.svg").is_file())
        self.assertTrue((icons / "256x256/apps/app.torchsnap.png").is_file())

    def test_the_real_list_of_required_files_is_satisfied(self):
        self.assemble_ok()
        for line in fx.LINUX_REQUIRED.read_text().splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            if line.endswith("/"):
                self.assertTrue(any(p.is_file() for p in (self.prefix / line).rglob("*")), line)
            else:
                self.assertTrue((self.prefix / line).is_file(), line)

    def test_there_is_no_macos_bundle_structure(self):
        self.assemble_ok()
        self.assertEqual([p.name for p in self.out.iterdir()], ["torchsnap"])
        self.assertFalse((self.prefix / "Contents").exists())

    def test_files_and_directories_have_fixed_permissions(self):
        for path in self.sources.rglob("*"):
            path.chmod(0o700 if path.is_dir() else 0o600)
        self.assemble_ok()
        for path in (self.prefix / "share").rglob("*"):
            expected = 0o755 if path.is_dir() else 0o644
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), expected, path)

    def test_a_second_assembly_replaces_the_first(self):
        self.assemble_ok()
        stale = self.prefix / "share/torchsnap/stale.txt"
        stale.write_text("old")
        self.assemble_ok()
        self.assertFalse(stale.exists())


class LinuxFailureTest(fx.LinuxBundleCase):
    def test_a_missing_source_fails_and_names_it(self):
        (self.sources / "target/mascot/mascots.pack").unlink()
        result = self.assemble()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("target/mascot/mascots.pack", result.stderr)

    def test_a_failed_assembly_leaves_nothing_and_keeps_the_previous_bundle(self):
        self.assemble_ok()
        (self.sources / "target/mascot/mascots.pack").unlink()
        self.assertNotEqual(self.assemble().returncode, 0)
        self.assertEqual([p.name for p in self.out.iterdir()], ["torchsnap"])
        self.assertTrue((self.prefix / "share/torchsnap/gadgets").is_dir())

    def test_a_missing_helper_fails_and_names_it(self):
        result = self.assemble(helpers=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("torchsnap-helper-compile", result.stderr)
        self.assertFalse(self.prefix.exists())

    def test_a_destination_outside_the_prefix_fails(self):
        manifest = self.scratch / "escape.manifest"
        manifest.write_text("THIRD-PARTY-NOTICES ../Evil\n")
        result = self.assemble(extra=["--resources", manifest])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("../Evil", result.stderr)


class TemplateTest(fx.BundleCase):
    def test_tracked_document_icon_is_an_icns_file(self):
        icon = fx.REPO / "assets/document-icon/gadget-document.icns"
        self.assertEqual(icon.read_bytes()[:4], b"icns")


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class FailureTest(fx.BundleCase):
    def test_a_missing_required_resource_fails_and_names_it(self):
        (self.sources / "assets/app-icon/compiled/Assets.car").unlink()
        result = self.assemble()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("assets/app-icon/compiled/Assets.car", result.stderr)

    def test_a_failed_assembly_leaves_no_half_built_bundle(self):
        (self.sources / "assets/app-icon/compiled/Assets.car").unlink()
        self.assertNotEqual(self.assemble().returncode, 0)
        self.assertEqual(sorted(p.name for p in self.out.iterdir()), [])

    def test_a_failed_assembly_keeps_the_previous_bundle_intact(self):
        self.assemble_ok()
        (self.sources / "assets/app-icon/compiled/Assets.car").unlink()
        self.assertNotEqual(self.assemble().returncode, 0)
        self.assertTrue((self.app / "Contents/Resources/Assets.car").is_file())
        self.assertEqual([p.name for p in self.out.iterdir()], ["Torchsnap.app"])

    def test_a_glob_without_a_match_fails(self):
        for archive in (self.sources / "target/bundled-gadgets").glob("*.torchsnap"):
            archive.unlink()
        result = self.assemble()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("target/bundled-gadgets/*.torchsnap", result.stderr)

    def test_a_missing_helper_fails_and_names_it(self):
        result = self.assemble(helpers=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("torchsnap-helper-compile", result.stderr)
        self.assertFalse(self.app.exists())

    def test_a_broken_helper_table_fails(self):
        table = self.scratch / "helpers.toml"
        table.write_text("[[helper]\n")
        result = self.assemble(extra=["--helpers", table])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("not valid TOML", result.stderr)

    def test_a_missing_binary_fails(self):
        result = self.assemble(binary=self.scratch / "nope")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("nope", result.stderr)

    def test_a_version_that_is_not_semver_fails(self):
        for bad in ("1.2", "v1.2.3", "1.2.3 beta", ""):
            result = self.assemble(version=bad)
            self.assertNotEqual(result.returncode, 0, bad)

    def test_an_unreadable_min_macos_file_fails(self):
        bad = self.scratch / "min-macos"
        bad.write_text("eleven\n")
        result = self.assemble(extra=["--min-macos", bad])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("min-macos", result.stderr)

    def test_a_destination_outside_resources_fails(self):
        manifest = self.scratch / "escape.manifest"
        manifest.write_text("assets/app-icon/compiled/Assets.car ../Evil\n")
        result = self.assemble(extra=["--resources", manifest])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("../Evil", result.stderr)

    def test_two_entries_with_one_destination_fail(self):
        manifest = self.scratch / "clash.manifest"
        manifest.write_text(
            "assets/app-icon/compiled/Assets.car Assets.car\n"
            "assets/app-icon/compiled/AppIcon.icns Assets.car\n"
        )
        result = self.assemble(extra=["--resources", manifest])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Assets.car", result.stderr)

    def test_a_malformed_manifest_line_fails(self):
        manifest = self.scratch / "bad.manifest"
        manifest.write_text("only-one-column\n")
        result = self.assemble(extra=["--resources", manifest])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("only-one-column", result.stderr)


if __name__ == "__main__":
    import unittest

    unittest.main()
