# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for `packaging/linux/install.sh` and `uninstall.sh`. The scripts
# run against a prefix assembled by `tools/bundle-app --platform linux`
# from stub executables, with a temporary HOME, so no real home is
# touched. The cache tools are stubs that log their calls.

import os
import pathlib
import shutil
import stat
import subprocess
import sys
import unittest

import bundle_fixtures as fx

PACKAGING = fx.REPO / "packaging/linux"
# What the scripts call besides the cache tools.
SYSTEM_TOOLS = ("bash", "cp", "mv", "rm", "mkdir", "chmod", "sed", "dirname", "basename", "cat")


def files_below(root):
    return sorted(str(p.relative_to(root)) for p in root.rglob("*") if p.is_file() or p.is_symlink())


@unittest.skipUnless(sys.platform == "linux", "the scripts install for Linux desktops")
class InstallScriptsTest(fx.LinuxBundleCase):
    def setUp(self):
        super().setUp()
        self.assemble_ok()
        for script in ("install.sh", "uninstall.sh"):
            shutil.copyfile(PACKAGING / script, self.prefix / script)
            (self.prefix / script).chmod(0o755)
        self.home = self.scratch / "home"
        self.home.mkdir()
        self.local = self.home / ".local"
        # A PATH of symlinks to the system tools only, so a cache tool of
        # the machine is not found unless a test adds a stub of it.
        self.tools = self.scratch / "tools"
        self.tools.mkdir()
        for name in SYSTEM_TOOLS:
            (self.tools / name).symlink_to(shutil.which(name))
        self.calls = self.scratch / "calls.log"

    def add_cache_tool(self, name):
        stub = self.tools / name
        stub.write_text(f'#!/bin/sh\necho "{name} $*" >> "{self.calls}"\n')
        stub.chmod(0o755)

    def run_script(self, script, home=None):
        return subprocess.run(
            [str(self.prefix / script)],
            capture_output=True, text=True,
            env={"HOME": str(home or self.home), "PATH": str(self.tools)},
        )

    def install(self):
        result = self.run_script("install.sh")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_the_prefix_lands_below_the_local_directory(self):
        self.install()
        for path in ("bin/torchsnap", "share/torchsnap/mascots.pack", "share/torchsnap/gadgets",
                     "share/mime/packages/app.torchsnap.xml",
                     "share/icons/hicolor/scalable/apps/app.torchsnap.svg",
                     "share/icons/hicolor/256x256/apps/app.torchsnap.png"):
            self.assertTrue((self.local / path).exists(), path)

    def test_every_executable_is_installed_and_executable(self):
        self.install()
        for name in ("torchsnap", *fx.helper_executables()):
            mode = (self.local / "bin" / name).stat().st_mode
            self.assertEqual(stat.S_IMODE(mode), 0o755, name)

    def test_the_desktop_file_starts_the_installed_executable_by_its_absolute_quoted_path(self):
        self.install()
        text = (self.local / "share/applications/app.torchsnap.desktop").read_text()
        self.assertIn(f'Exec="{self.local}/bin/torchsnap" %F\n', text)
        self.assertEqual(text.count("Exec="), 1)

    @unittest.skipIf(shutil.which("desktop-file-validate") is None, "desktop-file-validate is missing")
    def test_the_installed_desktop_file_is_valid(self):
        self.install()
        result = subprocess.run(
            ["desktop-file-validate", str(self.local / "share/applications/app.torchsnap.desktop")],
            capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_a_home_with_a_space_is_quoted(self):
        home = self.scratch / "my home"
        home.mkdir()
        result = self.run_script("install.sh", home=home)
        self.assertEqual(result.returncode, 0, result.stderr)
        text = (home / ".local/share/applications/app.torchsnap.desktop").read_text()
        self.assertIn(f'Exec="{home}/.local/bin/torchsnap" %F\n', text)

    def test_a_home_with_a_quote_is_refused(self):
        home = self.scratch / 'odd"home'
        home.mkdir()
        result = self.run_script("install.sh", home=home)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((home / ".local").exists())

    def test_the_caches_are_refreshed_by_the_tools_that_exist(self):
        for name in ("update-desktop-database", "update-mime-database"):
            self.add_cache_tool(name)
        self.install()
        calls = self.calls.read_text()
        self.assertIn(f"update-desktop-database {self.local}/share/applications", calls)
        self.assertIn(f"update-mime-database {self.local}/share/mime", calls)

    def test_an_install_without_the_cache_tools_succeeds(self):
        self.install()
        self.assertFalse(self.calls.exists())

    def test_an_update_replaces_an_executable_that_is_running(self):
        # Writing into a running executable fails with "Text file busy".
        shutil.copyfile(shutil.which("sleep"), self.prefix / "bin/torchsnap")
        self.install()
        running = subprocess.Popen([str(self.local / "bin/torchsnap"), "30"])
        self.addCleanup(lambda: (running.kill(), running.wait()))
        (self.prefix / "bin/torchsnap").write_bytes(b"new executable")
        (self.prefix / "bin/torchsnap").chmod(0o755)
        self.install()
        self.assertEqual((self.local / "bin/torchsnap").read_bytes(), b"new executable")

    def test_an_update_drops_a_resource_the_new_version_no_longer_ships(self):
        self.install()
        (self.local / "share/torchsnap/old-file").write_text("from the version before")
        self.install()
        self.assertFalse((self.local / "share/torchsnap/old-file").exists())

    def test_the_uninstall_removes_exactly_what_the_install_added(self):
        # The data of the app sits in the same directory as the resources.
        data = self.local / "share/app.torchsnap"
        data.mkdir(parents=True)
        (data / "settings.json").write_text("{}")
        (self.local / "bin").mkdir()
        (self.local / "bin/other-tool").write_text("not ours")
        before = files_below(self.home)
        self.install()
        self.assertNotEqual(files_below(self.home), before)
        result = self.run_script("uninstall.sh")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(files_below(self.home), before)

    def test_the_uninstall_of_nothing_succeeds(self):
        self.assertEqual(self.run_script("uninstall.sh").returncode, 0)


if __name__ == "__main__":
    unittest.main()
