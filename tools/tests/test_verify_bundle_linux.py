# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for `tools/verify-bundle --platform linux`. Each test assembles a
# prefix from stub executables with `tools/bundle-app --platform linux`,
# checks that it passes, or breaks one property and checks that the tool
# names it. The stubs are real ELF files made by the host's C compiler,
# so the tests need a Linux host with `cc`, `readelf` and
# `desktop-file-validate`.

import platform
import shutil
import subprocess
import sys
import unittest

import bundle_fixtures as fx

NEEDS = "needs a Linux host with cc, readelf and desktop-file-validate"


def mark_as_aarch64(binary):
    """Rewrite the machine field of the ELF header. The host compiler makes
    x86-64 stubs only, and the check reads the header, never the code."""
    header = bytearray(binary.read_bytes())
    header[18:20] = (183).to_bytes(2, "little")  # EM_AARCH64
    binary.write_bytes(header)


def compile_stub(directory, name, source='int main(void) { return 0; }\n', *flags):
    code = directory / (name + ".c")
    code.write_text(source)
    binary = directory / name
    subprocess.run(["cc", "-o", str(binary), str(code), *flags], check=True, capture_output=True)
    return binary


@unittest.skipUnless(
    sys.platform == "linux" and all(shutil.which(t) for t in ("cc", "readelf", "desktop-file-validate")),
    NEEDS,
)
class VerifyLinuxTest(fx.LinuxBundleCase):
    def setUp(self):
        super().setUp()
        self.stub = compile_stub(self.scratch, "stub")
        shutil.copyfile(self.stub, self.binary)

    def place_helpers(self):
        for name in fx.helper_executables():
            shutil.copyfile(self.stub, self.build / name)

    def verify(self, *args):
        return subprocess.run(
            [str(fx.VERIFY_BUNDLE), "--platform", "linux", str(self.prefix), *map(str, args)],
            capture_output=True, text=True,
        )

    def assert_fails_naming(self, result, text):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(text, result.stdout + result.stderr)

    def edit_desktop(self, old, new):
        path = self.prefix / "share/applications/app.torchsnap.desktop"
        path.write_text(path.read_text().replace(old, new))

    def test_an_assembled_prefix_passes(self):
        self.assemble_ok()
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_a_library_outside_the_list_fails_and_is_named(self):
        self.assemble_ok()
        only_math = self.scratch / "libraries.txt"
        only_math.write_text("libm.so.6\n")
        self.assert_fails_naming(self.verify("--needed-libraries", only_math), "libc.so.6")

    def test_the_dynamic_loader_needs_no_entry(self):
        self.assemble_ok()
        everything_but_the_loader = self.scratch / "libraries.txt"
        everything_but_the_loader.write_text("libc.so.6\n")
        self.assertEqual(self.verify("--needed-libraries", everything_but_the_loader).returncode, 0)

    def test_aarch64_executables_pass_for_arch_aarch64(self):
        mark_as_aarch64(self.stub)
        mark_as_aarch64(self.binary)
        self.assemble_ok()
        result = self.verify("--arch", "aarch64")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_an_executable_of_another_architecture_fails(self):
        self.assemble_ok()
        self.assert_fails_naming(self.verify("--arch", "aarch64"), "expected aarch64")

    def test_without_arch_the_executables_match_the_machine(self):
        mark_as_aarch64(self.binary)
        self.assemble_ok()
        self.assert_fails_naming(self.verify(), f"expected {platform.machine()}")

    def test_the_dynamic_loader_of_aarch64_needs_no_entry(self):
        loader = self.scratch / "loader.so"
        source = self.scratch / "loader.c"
        source.write_text("int loader_symbol;\n")
        subprocess.run(
            ["cc", "-shared", "-fPIC", "-Wl,-soname,ld-linux-aarch64.so.1", "-o", str(loader), str(source)],
            check=True, capture_output=True,
        )
        linked = compile_stub(
            self.scratch, "linked", "int main(void) { return 0; }\n",
            "-Wl,--no-as-needed", str(loader),
        )
        mark_as_aarch64(linked)
        mark_as_aarch64(self.stub)
        shutil.copyfile(linked, self.binary)
        self.assemble_ok()
        result = self.verify("--arch", "aarch64")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_a_glibc_newer_than_the_limit_fails_with_check_glibc(self):
        self.assemble_ok()
        old = self.scratch / "max-glibc"
        old.write_text("2.2\n")
        self.assert_fails_naming(self.verify("--check-glibc", "--max-glibc", old), "build in the container")

    def test_the_glibc_limit_is_left_alone_without_check_glibc(self):
        self.assemble_ok()
        old = self.scratch / "max-glibc"
        old.write_text("2.2\n")
        self.assertEqual(self.verify("--max-glibc", old).returncode, 0)

    def test_a_glibc_within_the_limit_passes(self):
        self.assemble_ok()
        new = self.scratch / "max-glibc"
        new.write_text("99.0\n")
        self.assertEqual(self.verify("--check-glibc", "--max-glibc", new).returncode, 0)

    def test_the_limit_compares_numbers_not_text(self):
        # 2.9 is older than 2.35 although "2.9" sorts after "2.35".
        self.assemble_ok()
        limit = self.scratch / "max-glibc"
        limit.write_text("2.9\n")
        result = self.verify("--check-glibc", "--max-glibc", limit)
        self.assertNotEqual(result.returncode, 0)

    def test_a_file_that_is_no_elf_executable_fails(self):
        self.binary.write_bytes(b"not an executable")
        self.assemble_ok()
        self.assert_fails_naming(self.verify(), "torchsnap")

    def test_an_extra_file_in_bin_fails(self):
        self.assemble_ok()
        (self.prefix / "bin/extra").write_text("x")
        self.assert_fails_naming(self.verify(), "extra")

    def test_a_missing_required_file_fails_and_names_it(self):
        self.assemble_ok()
        (self.prefix / "share/torchsnap/ACKNOWLEDGEMENTS.txt").unlink()
        self.assert_fails_naming(self.verify(), "ACKNOWLEDGEMENTS.txt")

    def test_a_gadget_archive_without_its_data_fails(self):
        self.assemble_ok()
        for archive in (self.prefix / "share/torchsnap/gadgets").glob("*.torchsnap"):
            fx.write_gadget_archive(archive, {"manifest.toml": "[gadget]\n"})
        self.assert_fails_naming(self.verify(), "assets/bang.json")

    def test_a_compressed_mascot_pack_fails(self):
        self.assemble_ok()
        import zipfile
        fx.write_mascot_pack(self.prefix / "share/torchsnap/mascots.pack", method=zipfile.ZIP_DEFLATED)
        self.assert_fails_naming(self.verify(), "stored")

    def write_licences(self, **parts):
        fx.write_rust_licences(self.prefix / "share/torchsnap/licenses/Rust-crates.txt", **parts)

    def test_an_app_part_that_lists_the_sqlite_crates_passes(self):
        self.assemble_ok()
        self.write_licences()
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("lists the SQLite crates", result.stdout)

    def test_a_sqlite_crate_in_the_gadgets_part_only_fails(self):
        self.assemble_ok()
        self.write_licences(
            app=("rusqlite", "torchsnap-gadget-sql"), gadgets=("libsqlite3-sys",)
        )
        self.assert_fails_naming(self.verify(), "lacks libsqlite3-sys")

    def test_a_licence_file_without_its_second_part_fails(self):
        self.assemble_ok()
        self.write_licences(second_part=False)
        self.assert_fails_naming(self.verify(), 'no "Part 2 of 2"')

    def test_a_desktop_file_with_another_exec_fails(self):
        self.assemble_ok()
        self.edit_desktop("Exec=torchsnap %F", "Exec=other %F")
        self.assert_fails_naming(self.verify(), "Exec")

    def test_a_desktop_file_without_the_window_class_fails(self):
        self.assemble_ok()
        self.edit_desktop("StartupWMClass=app.torchsnap\n", "")
        self.assert_fails_naming(self.verify(), "StartupWMClass")

    def test_a_desktop_file_the_validator_rejects_fails(self):
        self.assemble_ok()
        self.edit_desktop("Type=Application", "Type=Bogus")
        self.assert_fails_naming(self.verify(), "desktop-file-validate")

    def test_a_mime_file_without_the_gadget_type_fails(self):
        self.assemble_ok()
        path = self.prefix / "share/mime/packages/app.torchsnap.xml"
        path.write_text("<mime-info/>")
        self.assert_fails_naming(self.verify(), "app.torchsnap.xml")

    def test_check_helpers_runs_the_app_in_its_check_mode(self):
        marker = self.scratch / "ran"
        source = (
            '#include <stdio.h>\n#include <string.h>\n'
            'int main(int argc, char **argv) {\n'
            '  if (argc > 1 && strcmp(argv[1], "--check-helpers") == 0) {\n'
            f'    FILE *f = fopen("{marker}", "w"); fclose(f); return 0; }}\n'
            '  return 1; }\n'
        )
        checking = compile_stub(self.scratch, "checking", source)
        shutil.copyfile(checking, self.binary)
        self.assemble_ok()
        self.assertEqual(self.verify("--check-helpers").returncode, 0)
        self.assertTrue(marker.exists())

    def test_a_failing_check_mode_fails(self):
        failing = compile_stub(self.scratch, "failing", "int main(void) { return 3; }\n")
        shutil.copyfile(failing, self.binary)
        self.assemble_ok()
        self.assert_fails_naming(self.verify("--check-helpers"), "--check-helpers")

    def test_a_checkout_path_in_the_executable_fails_check_paths(self):
        leaking = compile_stub(
            self.scratch, "leaking",
            'const char *path = "/work/checkout/src/main.rs";\nint main(void) { return path[0] == 0; }\n',
        )
        shutil.copyfile(leaking, self.binary)
        self.assemble_ok()
        result = self.verify("--check-paths", "--checkout", "/work/checkout", "--home", "/nonexistent-home")
        self.assert_fails_naming(result, "/work/checkout/src/main.rs")

    def test_a_checkout_prefix_inside_another_path_is_no_leak(self):
        # In the container the checkout is /src, which every crate path
        # below `library/std/src/` contains.
        inside = compile_stub(
            self.scratch, "inside",
            'const char *path = "library/std/src/lib.rs accessible/root";\n'
            'int main(void) { return path[0] == 0; }\n',
        )
        shutil.copyfile(inside, self.binary)
        self.assemble_ok()
        result = self.verify("--check-paths", "--checkout", "/src", "--home", "/root")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def place_gadget(self, wasm):
        fx.write_gadget_archive(
            self.prefix / "share/torchsnap/gadgets/leaking.torchsnap",
            {"manifest.toml": "[gadget]\n", "gadget.wasm": wasm},
        )

    def test_a_build_path_in_a_gadget_archive_fails_check_paths(self):
        self.assemble_ok()
        # A component holds its texts one after the other, without an end mark.
        self.place_gadget("\0asm called at /home/builder/.cargo/registry/src/serde/de.rsindex\0")
        result = self.verify("--check-paths", "--checkout", "/work/checkout", "--home", "/home/builder")
        self.assert_fails_naming(result, "/home/builder/.cargo/registry/src/serde/de.rs")
        self.assertIn("leaking.torchsnap", result.stdout + result.stderr)

    def test_a_gadget_archive_with_neutral_paths_passes_check_paths(self):
        self.assemble_ok()
        self.place_gadget("\0asm /home/.cargo/registry/src/serde/de.rs /torchsnap/gadgets/x/src/lib.rs\0")
        result = self.verify("--check-paths", "--checkout", "/work/checkout", "--home", "/home/builder")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_clean_executables_pass_check_paths(self):
        self.assemble_ok()
        result = self.verify("--check-paths", "--checkout", "/work/checkout", "--home", "/nonexistent-home")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
