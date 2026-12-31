# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/verify-bundle. Each test assembles a bundle from a
# stub binary with tools/bundle-app, checks that it passes, or breaks
# one property and checks that the tool names it.

import os
import pathlib
import plistlib
import stat
import subprocess
import sys
import tempfile
import unittest
import zipfile

import bundle_fixtures as fx

MACOS_ONLY = "builds Mach-O stubs with the macOS toolchain (cc -arch arm64)"

ENTITLEMENTS = {
    "com.apple.security.cs.disable-library-validation": True,
    "com.apple.security.cs.allow-unsigned-executable-memory": True,
}


class VerifyCase(fx.BundleCase):
    def verify(self, *args, env=None):
        return self.run_tool(fx.VERIFY_BUNDLE, self.app, *args, env=env)

    def assert_fails_naming(self, result, text):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(text, result.stdout + result.stderr)

    def edit_plist(self, **changes):
        path = self.app / "Contents/Info.plist"
        plist = plistlib.loads(path.read_bytes())
        for key, value in changes.items():
            if value is None:
                plist.pop(key, None)
            else:
                plist[key] = value
        path.write_bytes(plistlib.dumps(plist))

    def sign(self, entitlements=ENTITLEMENTS, runtime=True, helper_args=None):
        """Sign as `just signed-bundle` does: each helper with the
        identifier of its table row, the hardened runtime and no
        entitlements (or with `helper_args` instead), then the app."""
        listing = subprocess.run([str(fx.LIST_HELPERS), "--signing"],
                                 check=True, capture_output=True, text=True)
        for line in listing.stdout.splitlines():
            name, identifier = line.split()
            args = helper_args or ["--options", "runtime", "--identifier", identifier]
            subprocess.run(
                ["codesign", "--force", "--sign", "-", *args, str(self.app / "Contents/MacOS" / name)],
                check=True, capture_output=True,
            )
        path = self.scratch / "entitlements.plist"
        path.write_bytes(plistlib.dumps(entitlements))
        command = ["codesign", "--force", "--sign", "-", "--entitlements", str(path)]
        if runtime:
            command += ["--options", "runtime"]
        subprocess.run([*command, str(self.app)], check=True, capture_output=True)


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class StructureTest(VerifyCase):
    def test_an_assembled_bundle_passes(self):
        self.assemble_ok()
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_a_missing_executable_fails(self):
        self.assemble_ok()
        (self.app / "Contents/MacOS/torchsnap").unlink()
        self.assert_fails_naming(self.verify(), "Contents/MacOS/torchsnap")

    def test_a_missing_helper_fails_and_names_it(self):
        self.assemble_ok()
        (self.app / "Contents/MacOS/torchsnap-helper-compile").unlink()
        self.assert_fails_naming(self.verify(), "Contents/MacOS/torchsnap-helper-compile")

    def test_an_executable_no_table_row_names_fails(self):
        self.assemble_ok()
        (self.app / "Contents/MacOS/torchsnap-helper-gone").write_bytes(b"x")
        self.assert_fails_naming(self.verify(), "torchsnap-helper-gone")

    def test_a_broken_helper_table_fails(self):
        self.assemble_ok()
        table = self.scratch / "broken.toml"
        table.write_text("[[helper]\n")
        self.assert_fails_naming(self.verify("--helpers", table), "not valid TOML")

    def test_a_missing_required_resource_fails_and_names_it(self):
        self.assemble_ok()
        (self.app / "Contents/Resources/Assets.car").unlink()
        self.assert_fails_naming(self.verify(), "Assets.car")

    def test_an_empty_required_directory_fails(self):
        self.assemble_ok()
        for path in (self.app / "Contents/Resources/gadgets").iterdir():
            path.unlink()
        self.assert_fails_naming(self.verify(), "gadgets/")

    def test_an_app_part_without_the_sqlite_crates_fails(self):
        self.assemble_ok()
        fx.write_rust_licences(self.app / "Contents/Resources/licenses/Rust-crates.txt", app=())
        self.assert_fails_naming(self.verify(), "lacks rusqlite")

    def test_an_apple_double_file_fails(self):
        self.assemble_ok()
        (self.app / "Contents/Resources/._icon.icns").write_bytes(b"x")
        self.assert_fails_naming(self.verify(), "._icon.icns")

    def test_a_given_required_resources_file_replaces_the_default(self):
        self.assemble_ok()
        extra = self.scratch / "required.txt"
        extra.write_text("mascots.pack\nnot-there.bin\n")
        self.assert_fails_naming(self.verify("--required-resources", extra), "not-there.bin")


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class MascotPackTest(VerifyCase):
    """`mascots.pack` is the one shipped file whose content is checked:
    the app finds each image by the name `mascots.json` implies."""

    def pack(self):
        return self.app / "Contents/Resources/mascots.pack"

    def replace_pack(self, **kwargs):
        self.assemble_ok()
        fx.write_mascot_pack(self.pack(), **kwargs)
        return self.verify()

    def test_a_pack_that_matches_mascots_json_passes(self):
        result = self.replace_pack(variants=("original", "snappy-xmas"))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_a_missing_image_fails_and_names_it(self):
        result = self.replace_pack(drop=("snappy-original-192.webp",))
        self.assert_fails_naming(result, "snappy-original-192.webp")

    def test_an_image_mascots_json_does_not_list_fails_and_names_it(self):
        result = self.replace_pack(extra=("snappy-ghost-96.webp",))
        self.assert_fails_naming(result, "snappy-ghost-96.webp")

    def test_a_missing_data_file_fails_and_names_it(self):
        result = self.replace_pack(drop=("timezone-coordinates.json",))
        self.assert_fails_naming(result, "timezone-coordinates.json")

    def test_a_compressed_entry_fails_and_says_so(self):
        result = self.replace_pack(method=zipfile.ZIP_DEFLATED)
        self.assert_fails_naming(result, "stored")

    def test_a_file_that_is_no_zip_fails(self):
        self.assemble_ok()
        self.pack().write_bytes(b"not a zip")
        self.assert_fails_naming(self.verify(), "mascots.pack")


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class GadgetAssetsTest(VerifyCase):
    """A gadget archive is packed with a blacklist, so one built without
    its gitignored data still passes the build. The bangs gadget reads
    `assets/bang.json` when its live fetch fails."""

    def archive(self):
        return self.app / "Contents/Resources/gadgets/app-torchsnap-bangs.torchsnap"

    def replace_archive(self, entries):
        self.assemble_ok()
        fx.write_gadget_archive(self.archive(), entries)
        return self.verify()

    def test_an_archive_with_its_required_asset_passes(self):
        self.assemble_ok()
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("app-torchsnap-bangs.torchsnap holds assets/bang.json", result.stdout)

    def test_an_archive_without_the_asset_fails_and_names_it(self):
        result = self.replace_archive({"manifest.toml": "[gadget]\n"})
        self.assert_fails_naming(result, "assets/bang.json")

    def test_a_missing_archive_fails_and_names_it(self):
        self.assemble_ok()
        self.archive().unlink()
        self.assert_fails_naming(self.verify(), "app-torchsnap-bangs.torchsnap")

    def test_a_file_that_is_no_zip_fails(self):
        self.assemble_ok()
        self.archive().write_bytes(b"not a zip")
        self.assert_fails_naming(self.verify(), "app-torchsnap-bangs.torchsnap")

    def test_an_error_page_instead_of_bang_data_fails(self):
        result = self.replace_archive({"assets/bang.json": "<html>503</html>"})
        self.assert_fails_naming(result, "assets/bang.json")

    def test_data_that_is_no_list_of_bangs_fails(self):
        for body in ("[]", "{}", "[1]", '[{"t": "w"}]'):
            with self.subTest(body=body):
                self.setUp()
                result = self.replace_archive({"assets/bang.json": body})
                self.assert_fails_naming(result, "assets/bang.json")

    def test_a_given_list_replaces_the_default(self):
        self.assemble_ok()
        extra = self.scratch / "assets.txt"
        extra.write_text("# comment\n\nbangs.torchsnap manifest.toml\nbangs.torchsnap not-there.bin\n")
        result = self.verify("--required-gadget-assets", extra)
        self.assert_fails_naming(result, "not-there.bin")
        self.assertNotIn("manifest.toml is missing", result.stdout)

    def test_the_default_list_names_only_bundled_gadgets(self):
        bundled = subprocess.run([str(fx.REPO / "tools/list-bundled-gadgets"), str(fx.REPO / "gadgets/bundled.toml")],
                                 capture_output=True, text=True, check=True).stdout.split()
        for line in fx.REQUIRED_GADGET_ASSETS.read_text().splitlines():
            if line.strip() and not line.startswith("#"):
                archive = line.split()[0]
                with self.subTest(archive=archive):
                    self.assertIn(archive.removesuffix(".torchsnap"), bundled)


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class PlistTest(VerifyCase):
    def test_wrong_executable_name_fails(self):
        self.assemble_ok()
        self.edit_plist(CFBundleExecutable="other")
        self.assert_fails_naming(self.verify(), "CFBundleExecutable")

    def test_wrong_identifier_fails(self):
        self.assemble_ok()
        self.edit_plist(CFBundleIdentifier="app.other")
        self.assert_fails_naming(self.verify(), "CFBundleIdentifier")

    def test_ui_element_off_fails(self):
        self.assemble_ok()
        self.edit_plist(LSUIElement=False)
        self.assert_fails_naming(self.verify(), "LSUIElement")

    def test_missing_icon_name_fails(self):
        self.assemble_ok()
        self.edit_plist(CFBundleIconName=None)
        self.assert_fails_naming(self.verify(), "CFBundleIconName")

    def test_broken_gadget_registration_fails(self):
        self.assemble_ok()
        path = self.app / "Contents/Info.plist"
        plist = plistlib.loads(path.read_bytes())
        plist["CFBundleDocumentTypes"][0]["LSHandlerRank"] = "Default"
        path.write_bytes(plistlib.dumps(plist))
        self.assert_fails_naming(self.verify(), "LSHandlerRank")

    def test_obsolete_carbon_key_fails(self):
        self.assemble_ok()
        self.edit_plist(LSRequiresCarbon=True)
        self.assert_fails_naming(self.verify(), "LSRequiresCarbon")


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class MinimumMacosTest(VerifyCase):
    def test_binary_minos_below_the_plist_fails(self):
        self.assemble_ok(binary=fx.compile_stub(self.scratch, min_os="11.0"))
        self.assert_fails_naming(self.verify(), "minos")

    def test_binary_minos_above_the_file_fails(self):
        self.assemble_ok(binary=fx.compile_stub(self.scratch, min_os="13.0"))
        self.assert_fails_naming(self.verify(), "minos")

    def test_plist_and_file_disagreeing_fails(self):
        self.assemble_ok()
        other = self.scratch / "min-macos"
        other.write_text("13.0\n")
        self.assert_fails_naming(self.verify("--min-macos", other), "LSMinimumSystemVersion")

    def test_a_helper_minos_that_differs_fails_and_names_it(self):
        binary = fx.compile_stub(self.scratch)
        self.place_helpers(binary.parent, min_os="13.0")
        self.assemble_ok(binary=binary, helpers=False)
        self.assert_fails_naming(self.verify(), "torchsnap-helper-compile minos")

    def test_a_trailing_zero_is_not_a_difference(self):
        self.assemble_ok()
        same = self.scratch / "min-macos"
        same.write_text("12.0.0\n")
        self.assertEqual(self.verify("--min-macos", same).returncode, 0)


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class ArchitectureTest(VerifyCase):
    def test_an_x86_64_only_binary_fails(self):
        self.assemble_ok(binary=fx.compile_stub(self.scratch, arch="x86_64", min_os="12.0"))
        self.assert_fails_naming(self.verify(), "arm64")

    def test_an_x86_64_only_helper_fails_and_names_it(self):
        binary = fx.compile_stub(self.scratch)
        self.place_helpers(binary.parent, arch="x86_64")
        self.assemble_ok(binary=binary, helpers=False)
        self.assert_fails_naming(self.verify(), "torchsnap-helper-compile: architectures")


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class SignatureTest(VerifyCase):
    def test_signed_with_runtime_and_entitlements_passes(self):
        self.assemble_ok()
        self.sign()
        result = self.verify("--signed")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_unsigned_fails_with_signed(self):
        self.assemble_ok()
        self.assert_fails_naming(self.verify("--signed"), "codesign")

    def test_signed_without_hardened_runtime_fails(self):
        self.assemble_ok()
        self.sign(runtime=False)
        self.assert_fails_naming(self.verify("--signed"), "runtime")

    def test_signed_without_an_entitlement_fails_and_names_it(self):
        self.assemble_ok()
        self.sign(entitlements={"com.apple.security.cs.disable-library-validation": True})
        self.assert_fails_naming(
            self.verify("--signed"), "com.apple.security.cs.allow-unsigned-executable-memory"
        )

    def test_a_signature_broken_after_signing_fails(self):
        self.assemble_ok()
        self.sign()
        (self.app / "Contents/Resources/icon.icns").write_bytes(b"changed")
        self.assert_fails_naming(self.verify("--signed"), "codesign")

    def test_a_helper_signed_with_another_identifier_fails(self):
        self.assemble_ok()
        self.sign(helper_args=["--options", "runtime", "--identifier", "app.torchsnap.other"])
        self.assert_fails_naming(self.verify("--signed"), "app.torchsnap.other")

    def test_a_helper_without_hardened_runtime_fails(self):
        self.assemble_ok()
        self.sign(helper_args=["--identifier", "app.torchsnap.helper.compile"])
        self.assert_fails_naming(
            self.verify("--signed"), "torchsnap-helper-compile: hardened runtime"
        )

    def test_a_helper_with_entitlements_fails(self):
        self.assemble_ok()
        path = self.scratch / "helper-entitlements.plist"
        path.write_bytes(plistlib.dumps(ENTITLEMENTS))
        self.sign(helper_args=["--options", "runtime", "--identifier",
                               "app.torchsnap.helper.compile", "--entitlements", str(path)])
        self.assert_fails_naming(self.verify("--signed"), "signed with entitlements")

    def test_stapled_asks_stapler_and_fails_when_it_does(self):
        self.assemble_ok()
        fake = self.scratch / "bin"
        fake.mkdir()
        xcrun = fake / "xcrun"
        xcrun.write_text("#!/bin/sh\necho \"xcrun $*\" >> \"$XCRUN_LOG\"\nexit ${XCRUN_EXIT:-0}\n")
        xcrun.chmod(0o755)
        log = self.scratch / "xcrun.log"
        env = {**os.environ, "PATH": f"{fake}:{os.environ['PATH']}", "XCRUN_LOG": str(log)}
        ok = self.verify("--stapled", env=env)
        self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
        self.assertIn("stapler validate", log.read_text())
        failing = self.verify("--stapled", env={**env, "XCRUN_EXIT": "65"})
        self.assert_fails_naming(failing, "stapler")


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class CheckHelpersTest(VerifyCase):
    def test_an_app_whose_check_passes_passes(self):
        self.assemble_ok(binary=fx.compile_stub(self.scratch, exit_code=0))
        result = self.verify("--check-helpers")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_an_app_whose_check_fails_fails(self):
        self.assemble_ok(binary=fx.compile_stub(self.scratch, exit_code=1))
        self.assert_fails_naming(self.verify("--check-helpers"), "--check-helpers mode exits 1")

    def test_the_app_is_not_run_without_the_flag(self):
        self.assemble_ok(binary=fx.compile_stub(self.scratch, exit_code=1))
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class PathLeakTest(VerifyCase):
    def setUp(self):
        super().setUp()
        self.home = self.scratch / "home/builder"
        self.checkout = self.scratch / "checkout"

    def leak_args(self, *extra):
        return ["--check-paths", "--home", self.home, "--checkout", self.checkout, *extra]

    def test_a_clean_binary_passes(self):
        self.assemble_ok()
        result = self.verify(*self.leak_args())
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_the_home_directory_in_the_binary_fails(self):
        leaked = f"{self.home}/.cargo/registry/src/foo.rs"
        self.assemble_ok(binary=fx.compile_stub(self.scratch, text=leaked))
        self.assert_fails_naming(self.verify(*self.leak_args()), str(self.home))

    def test_the_checkout_path_in_the_binary_fails(self):
        leaked = f"{self.checkout}/crates/app/src/main.rs"
        self.assemble_ok(binary=fx.compile_stub(self.scratch, text=leaked))
        self.assert_fails_naming(self.verify(*self.leak_args()), str(self.checkout))

    def test_a_path_that_starts_with_an_allowlist_entry_passes(self):
        leaked = f"{self.home}/Library/Caches/shaders.metallib"
        self.assemble_ok(binary=fx.compile_stub(self.scratch, text=leaked))
        allow = self.scratch / "allow.txt"
        allow.write_text(f"# why\n{self.home}/Library/Caches/\n")
        result = self.verify(*self.leak_args("--allowlist", allow))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_an_allowlist_entry_does_not_cover_other_paths(self):
        leaked = f"{self.home}/.cargo/foo.rs"
        self.assemble_ok(binary=fx.compile_stub(self.scratch, text=leaked))
        allow = self.scratch / "allow.txt"
        allow.write_text(f"{self.home}/Library/Caches/\n")
        self.assert_fails_naming(self.verify(*self.leak_args("--allowlist", allow)), ".cargo")

    def test_the_update_trust_override_in_the_binary_fails(self):
        # The name exists only in builds with the updater's `test-update-trust`
        # feature (ADR 0025).
        self.assemble_ok(binary=fx.compile_stub(self.scratch, text="TORCHSNAP_UPDATE_PUBKEY"))
        self.assert_fails_naming(self.verify(*self.leak_args()), "test-update-trust")

    def test_a_path_in_a_helper_fails_and_names_the_helper(self):
        binary = fx.compile_stub(self.scratch)
        self.place_helpers(binary.parent, text=f"{self.home}/.cargo/registry/src/bar.rs")
        self.assemble_ok(binary=binary, helpers=False)
        self.assert_fails_naming(
            self.verify(*self.leak_args()), "build-machine paths in torchsnap-helper-compile"
        )

    def test_paths_are_ignored_without_the_flag(self):
        leaked = f"{self.home}/.cargo/foo.rs"
        self.assemble_ok(binary=fx.compile_stub(self.scratch, text=leaked))
        self.assertEqual(self.verify().returncode, 0)

    def test_home_defaults_to_the_environment(self):
        leaked = f"{self.home}/x.rs"
        self.assemble_ok(binary=fx.compile_stub(self.scratch, text=leaked))
        env = {**os.environ, "HOME": str(self.home)}
        result = self.verify("--check-paths", "--checkout", self.checkout, env=env)
        self.assert_fails_naming(result, str(self.home))


if __name__ == "__main__":
    import unittest

    unittest.main()
