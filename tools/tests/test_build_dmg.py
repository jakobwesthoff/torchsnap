# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/build-dmg and packaging/macos/dmg-settings.py (ADR 0024).
#
# The layout tests build a real image from a stub app with `diskutil`,
# mount it read-only and read the `.DS_Store` dmgbuild wrote, so nothing
# here needs Finder or a screen. `tools/build-dmg` and the `.DS_Store`
# reader run through `uv`, which fetches dmgbuild and ds-store; where
# `uv` or `diskutil` is missing (any CI runner that is not macOS), the
# image tests are skipped. The settings tests need neither.

import contextlib
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
TOOL = ROOT / "tools" / "build-dmg"
SETTINGS = ROOT / "packaging" / "macos" / "dmg-settings.py"
BACKGROUND = ROOT / "assets" / "dmg-background" / "dmg-background.tiff"

# The window of the DMG, from `window_rect` and `icon_locations` in
# `packaging/macos/dmg-settings.py` and `assets/dmg-background/README.md`: a
# 640 x 500 window whose content, 640 x 468 below Finder's title bar, the
# background fills, with the two icons centred at these points.
WINDOW_SIZE = (640, 500)
APP_POSITION = (150, 250)
APPLICATIONS_POSITION = (490, 250)

# Versions are pinned in `tools/build-dmg` (ADR 0024); the reader needs
# the same ds-store and mac-alias to decode what dmgbuild wrote.
READER_DEPENDENCIES = ["ds-store==1.3.4", "mac-alias==2.2.4"]

# Reads the mounted image: the window and icon view records of its
# `.DS_Store`, the decoded background alias and the files at the top.
READER = """
import hashlib, json, os, sys
from ds_store import DSStore
from mac_alias import Alias

mount = sys.argv[1]
with DSStore.open(os.path.join(mount, ".DS_Store"), "r") as store:
    root = store["."]
    alias = Alias.from_bytes(root["icvp"]["backgroundImageAlias"])
    out = {
        "bounds": root["bwsp"]["WindowBounds"],
        "show_toolbar": root["bwsp"]["ShowToolbar"],
        "show_statusbar": root["bwsp"]["ShowStatusBar"],
        "show_sidebar": root["bwsp"]["ShowSidebar"],
        "show_pathbar": root["bwsp"]["ShowPathbar"],
        "background_type": root["icvp"]["backgroundType"],
        "icon_size": root["icvp"]["iconSize"],
        "text_size": root["icvp"]["textSize"],
        "label_on_bottom": root["icvp"]["labelOnBottom"],
        "alias_file": alias.target.filename,
        "alias_volume": alias.volume.name,
        "locations": {
            name: list(store[name]["Iloc"])
            for name in ("Torchsnap.app", "Applications")
        },
    }
out["applications_target"] = os.readlink(os.path.join(mount, "Applications"))
with open(os.path.join(mount, ".background.tiff"), "rb") as f:
    out["background_sha256"] = hashlib.sha256(f.read()).hexdigest()
out["app_files"] = sorted(os.listdir(os.path.join(mount, "Torchsnap.app", "Contents")))
print(json.dumps(out))
"""


def load_settings(defines):
    """Run the settings file the way dmgbuild does and return its names."""
    namespace = {"defines": defines}
    exec(compile(SETTINGS.read_text(), str(SETTINGS), "exec"), namespace)
    return namespace


# What `codesign` needs of a bundle: the plist names the executable and
# the identifier the signature is made for.
STUB_PLIST = """\
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>torchsnap</string>
<key>CFBundleIdentifier</key><string>app.torchsnap.stub</string>
<key>CFBundleShortVersionString</key><string>0.0.0</string>
</dict></plist>
"""


def make_stub_app(parent, sign=False):
    """A bundle with a script as its executable; `sign` seals it ad hoc,
    which needs neither a keychain nor the network."""
    app = pathlib.Path(parent) / "Torchsnap.app"
    (app / "Contents" / "MacOS").mkdir(parents=True)
    (app / "Contents" / "Info.plist").write_text(STUB_PLIST)
    executable = app / "Contents" / "MacOS" / "torchsnap"
    executable.write_text("#!/bin/sh\n")
    executable.chmod(0o755)
    if sign:
        subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True, capture_output=True)
    return app


@contextlib.contextmanager
def mounted(image):
    """The image attached read-only at a mount point of its own."""
    mountpoint = pathlib.Path(tempfile.mkdtemp(prefix="build-dmg-mount-"))
    try:
        subprocess.run(
            ["diskutil", "image", "attach", "--readOnly", "--nobrowse",
             "--mountPoint", str(mountpoint), str(image)],
            check=True, capture_output=True,
        )  # fmt: skip
        yield mountpoint
    finally:
        subprocess.run(["diskutil", "eject", "force", str(mountpoint)], capture_output=True)
        with contextlib.suppress(OSError):
            mountpoint.rmdir()


class SettingsTest(unittest.TestCase):
    def setUp(self):
        self.settings = load_settings(
            {"app": "/somewhere/Torchsnap.app", "background": "/art/bg.tiff"}
        )

    def test_window_is_640_by_500(self):
        (_, size) = self.settings["window_rect"]
        self.assertEqual(tuple(size), WINDOW_SIZE)

    def test_icons_stand_where_tauri_put_them(self):
        locations = self.settings["icon_locations"]
        self.assertEqual(locations["Torchsnap.app"], APP_POSITION)
        self.assertEqual(locations["Applications"], APPLICATIONS_POSITION)

    def test_applications_is_a_symlink_to_the_system_folder(self):
        self.assertEqual(self.settings["symlinks"], {"Applications": "/Applications"})

    def test_app_and_background_come_from_the_defines(self):
        self.assertEqual(self.settings["files"], ["/somewhere/Torchsnap.app"])
        self.assertEqual(self.settings["background"], "/art/bg.tiff")

    def test_icon_names_follow_the_app_bundle_name(self):
        settings = load_settings({"app": "/x/Other.app", "background": "bg.tiff"})
        self.assertIn("Other.app", settings["icon_locations"])
        self.assertNotIn("Torchsnap.app", settings["icon_locations"])

    def test_window_chrome_is_hidden(self):
        for name in ("show_toolbar", "show_status_bar", "show_pathbar", "show_sidebar"):
            self.assertFalse(self.settings[name], name)

    def test_icon_view_with_bottom_labels(self):
        self.assertEqual(self.settings["default_view"], "icon-view")
        self.assertEqual(self.settings["label_pos"], "bottom")
        self.assertEqual(self.settings["icon_size"], 128)
        self.assertEqual(self.settings["text_size"], 16)

    def test_image_is_compressed_hfs_plus(self):
        self.assertEqual(self.settings["format"], "UDZO")
        self.assertEqual(self.settings["filesystem"], "HFS+")

    def test_no_setting_that_dmgbuild_2_ignores_or_deprecates_is_used(self):
        self.assertNotIn("compression_level", self.settings)
        self.assertNotIn("license", self.settings)

    def test_the_tool_pins_the_versions_the_reader_uses(self):
        match = re.search(r"^# dependencies = \[(.*)\]$", TOOL.read_text(), re.MULTILINE)
        pins = re.findall(r'"([^"]+)"', match.group(1))
        self.assertEqual(sorted(pins), sorted(["dmgbuild==2.0.0", *READER_DEPENDENCIES]))

    def test_missing_define_names_itself(self):
        with self.assertRaises(KeyError) as raised:
            load_settings({"app": "/x/Torchsnap.app"})
        self.assertIn("background", str(raised.exception))


def image_tests_possible():
    return (
        sys.platform == "darwin"
        and shutil.which("uv") is not None
        and shutil.which("diskutil") is not None
        and shutil.which("codesign") is not None
    )


def run_tool(*args):
    return subprocess.run(
        [str(TOOL), *map(str, args)],
        capture_output=True,
        text=True,
        env={**os.environ, "PYTHONDONTWRITEBYTECODE": "1"},
    )


@unittest.skipUnless(image_tests_possible(), "needs macOS, uv, diskutil and codesign")
class BuiltImageTest(unittest.TestCase):
    """One image is built for all tests: it takes seconds."""

    @classmethod
    def setUpClass(cls):
        cls.work = tempfile.mkdtemp(prefix="build-dmg-test-")
        cls.addClassCleanup(shutil.rmtree, cls.work, ignore_errors=True)
        app = make_stub_app(cls.work)
        cls.dmg = pathlib.Path(cls.work) / "out" / "Torchsnap.dmg"
        cls.result = run_tool("--app", app, "--out", cls.dmg)
        if cls.result.returncode != 0:
            raise AssertionError(cls.result.stderr)
        cls.layout = cls.read_layout()

    @classmethod
    def read_layout(cls):
        with mounted(cls.dmg) as mount:
            reader = subprocess.run(
                ["uv", "run", "--quiet"]
                + [arg for dep in READER_DEPENDENCIES for arg in ("--with", dep)]
                + ["python", "-I", "-c", READER, str(mount)],
                check=True, capture_output=True, text=True,
            )  # fmt: skip
        return json.loads(reader.stdout)

    def test_output_is_a_compressed_image(self):
        info = subprocess.run(
            ["diskutil", "image", "info", str(self.dmg)],
            capture_output=True, text=True, check=True,
        )  # fmt: skip
        self.assertIn("Image Format: UDZO\n", info.stdout)

    def test_window_bounds_are_640_by_500(self):
        # `{{x, y}, {width, height}}`
        numbers = [int(n) for n in self.layout["bounds"].replace("{", "").replace("}", "").split(",")]
        self.assertEqual(tuple(numbers[2:]), WINDOW_SIZE)

    def test_icon_positions(self):
        locations = self.layout["locations"]
        self.assertEqual(tuple(locations["Torchsnap.app"]), APP_POSITION)
        self.assertEqual(tuple(locations["Applications"]), APPLICATIONS_POSITION)

    def test_background_is_an_image_alias_to_the_hidden_file(self):
        self.assertEqual(self.layout["background_type"], 2)
        self.assertEqual(self.layout["alias_file"], ".background.tiff")
        self.assertEqual(self.layout["alias_volume"], "Torchsnap")

    def test_background_file_is_the_tracked_tiff_unchanged(self):
        self.assertEqual(
            self.layout["background_sha256"],
            hashlib.sha256(BACKGROUND.read_bytes()).hexdigest(),
        )

    def test_icon_view_settings(self):
        self.assertEqual(self.layout["icon_size"], 128)
        self.assertEqual(self.layout["text_size"], 16)
        self.assertTrue(self.layout["label_on_bottom"])

    def test_no_window_chrome(self):
        for name in ("show_toolbar", "show_statusbar", "show_sidebar", "show_pathbar"):
            self.assertFalse(self.layout[name], name)

    def test_applications_symlink(self):
        self.assertEqual(self.layout["applications_target"], "/Applications")

    def test_app_is_copied_in(self):
        self.assertEqual(self.layout["app_files"], ["Info.plist", "MacOS"])


def codesign_verify(app):
    return subprocess.run(
        ["codesign", "--verify", "--deep", "--strict", str(app)], capture_output=True, text=True
    )


@unittest.skipUnless(image_tests_possible(), "needs macOS, uv, diskutil and codesign")
class SealedImageTest(unittest.TestCase):
    """The app inside the image keeps its code signature.

    `release-build` mounts the finished image and checks the app inside
    it. These tests pin what that check relies on: dmgbuild's copy of an
    ad-hoc signed app passes `codesign --verify --strict`, keeps the mode
    of the executable and brings no `._*` files. They exercise dmgbuild,
    not the recipe, so they pass against any recipe; the recipe's own
    tests are in `test_release_recipe.py`.
    """

    @classmethod
    def build_image(cls, name, tamper=False):
        work = pathlib.Path(tempfile.mkdtemp(prefix="build-dmg-test-"))
        cls.addClassCleanup(shutil.rmtree, work, ignore_errors=True)
        app = make_stub_app(work, sign=True)
        if tamper:
            # A change after signing breaks the seal, so the control image
            # shows that the verification below can fail.
            with open(app / "Contents" / "Info.plist", "a") as plist:
                plist.write("<!-- changed after signing -->\n")
        image = work / name
        result = run_tool("--app", app, "--out", image)
        if result.returncode != 0:
            raise AssertionError(result.stderr)
        return image

    @classmethod
    def setUpClass(cls):
        cls.sealed = cls.build_image("Sealed.dmg")
        cls.tampered = cls.build_image("Tampered.dmg", tamper=True)

    def test_the_mounted_app_passes_a_strict_signature_check(self):
        with mounted(self.sealed) as mount:
            verify = codesign_verify(mount / "Torchsnap.app")
        self.assertEqual(verify.returncode, 0, verify.stderr)

    def test_the_signature_check_fails_for_an_app_changed_after_signing(self):
        with mounted(self.tampered) as mount:
            verify = codesign_verify(mount / "Torchsnap.app")
        self.assertNotEqual(verify.returncode, 0)
        self.assertIn("Info.plist", verify.stderr)

    def test_the_executable_keeps_its_mode_and_the_signature_folder_is_there(self):
        with mounted(self.sealed) as mount:
            app = mount / "Torchsnap.app"
            mode = (app / "Contents" / "MacOS" / "torchsnap").stat().st_mode & 0o777
            sealed = (app / "Contents" / "_CodeSignature").is_dir()
        self.assertEqual(mode, 0o755)
        self.assertTrue(sealed)

    def test_the_mounted_app_has_no_appledouble_files(self):
        with mounted(self.sealed) as mount:
            strays = sorted(str(p) for p in (mount / "Torchsnap.app").rglob("._*"))
        self.assertEqual(strays, [])


@unittest.skipUnless(image_tests_possible(), "needs macOS, uv, diskutil and codesign")
class ToolArgumentsTest(unittest.TestCase):
    def setUp(self):
        self.work = tempfile.mkdtemp(prefix="build-dmg-test-")
        self.addCleanup(shutil.rmtree, self.work, ignore_errors=True)

    def test_missing_app_fails_without_writing_an_image(self):
        out = pathlib.Path(self.work) / "x.dmg"
        result = run_tool("--app", pathlib.Path(self.work) / "None.app", "--out", out)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("None.app", result.stderr)
        self.assertFalse(out.exists())

    def test_app_must_be_a_bundle_directory(self):
        not_a_bundle = pathlib.Path(self.work) / "file.txt"
        not_a_bundle.write_text("x")
        result = run_tool("--app", not_a_bundle, "--out", pathlib.Path(self.work) / "x.dmg")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("file.txt", result.stderr)

    def test_missing_background_fails_naming_it(self):
        app = make_stub_app(self.work)
        result = run_tool(
            "--app", app, "--out", pathlib.Path(self.work) / "x.dmg",
            "--background", pathlib.Path(self.work) / "nope.tiff",
        )  # fmt: skip
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("nope.tiff", result.stderr)

    def test_existing_output_is_replaced(self):
        app = make_stub_app(self.work)
        out = pathlib.Path(self.work) / "Torchsnap.dmg"
        out.write_text("stale")
        result = run_tool("--app", app, "--out", out)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertGreater(out.stat().st_size, len("stale"))
        header = subprocess.run(
            ["diskutil", "image", "info", str(out)], capture_output=True, text=True
        )
        self.assertIn("Image Format: UDZO\n", header.stdout)

    def test_volume_name_option(self):
        app = make_stub_app(self.work)
        out = pathlib.Path(self.work) / "T.dmg"
        result = run_tool("--app", app, "--out", out, "--volume-name", "Torchsnap Beta")
        self.assertEqual(result.returncode, 0, result.stderr)
        # Without `--mountPoint`, Finder's `/Volumes/<volume name>` is where
        # the volume name shows up.
        attached = subprocess.run(
            ["diskutil", "image", "attach", "--readOnly", "--nobrowse", str(out)],
            capture_output=True, text=True, check=True,
        )  # fmt: skip
        subprocess.run(
            ["diskutil", "eject", "force", "/Volumes/Torchsnap Beta"], capture_output=True
        )
        self.assertIn("/Volumes/Torchsnap Beta", attached.stdout)


if __name__ == "__main__":
    unittest.main()
