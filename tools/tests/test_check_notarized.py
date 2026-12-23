# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/check-notarized. Stubs of the programs that need Apple
# (`spctl`, `xcrun`, `diskutil`, `plutil`) and a stub `verify-bundle` next
# to a copy of the tool answer as the test asks, so the checks run on any
# machine. The stub `diskutil` "mounts" an image by copying a stand-in app
# into the mount point; the stand-in's `Info.plist` holds just its version.

import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent

STUBS = {
    "spctl": """\
#!/usr/bin/env bash
echo "spctl $*" >> "$STUB_LOG"
[ -n "${STUB_SPCTL_FAIL:-}" ] || echo "source=Notarized Developer ID" >&2
""",
    "xcrun": """\
#!/usr/bin/env bash
echo "xcrun $*" >> "$STUB_LOG"
[ -z "${STUB_STAPLE_FAIL:-}" ]
""",
    "plutil": """\
#!/usr/bin/env bash
cat "${!#}"
""",
    "sleep": """\
#!/usr/bin/env bash
echo "sleep $*" >> "$STUB_LOG"
""",
    "diskutil": """\
#!/usr/bin/env bash
echo "diskutil $*" >> "$STUB_LOG"
case "$1" in
    image)
        [ -z "${STUB_ATTACH_FAIL:-}" ] || exit 1
        while [ $# -gt 0 ]; do
            case "$1" in
                --mountPoint) mountpoint="$2"; shift ;;
            esac
            shift
        done
        mkdir -p "$mountpoint/Torchsnap.app/Contents"
        echo "${STUB_MOUNTED_VERSION:-0.17.0}" > "$mountpoint/Torchsnap.app/Contents/Info.plist"
        ;;
    eject)
        [ -z "${STUB_DETACH_STUCK:-}" ] || exit 1
        [ "$2" = force ] || [ -z "${STUB_DETACH_BUSY:-}" ] || exit 1
        rm -rf "${!#}/Torchsnap.app"
        ;;
esac
""",
}

STUB_VERIFY_BUNDLE = """\
#!/usr/bin/env bash
echo "verify-bundle $*" >> "$STUB_LOG"
case "$1" in
    *torchsnap-dmg-mount*) [ -z "${STUB_VERIFY_BUNDLE_FAIL_MOUNTED:-}" ] || exit 1 ;;
esac
[ -z "${STUB_VERIFY_BUNDLE_FAIL:-}" ]
"""


def write_executable(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(0o755)


class CheckNotarizedCase(unittest.TestCase):
    def setUp(self):
        self.scratch = pathlib.Path(tempfile.mkdtemp(prefix="check-notarized-test-"))
        self.addCleanup(shutil.rmtree, self.scratch, ignore_errors=True)
        self.log = self.scratch / "calls.log"
        self.log.touch()
        self.tmp = self.scratch / "tmp"
        self.tmp.mkdir()
        for name, text in STUBS.items():
            write_executable(self.scratch / "stubs" / name, text)
        write_executable(self.scratch / "tools/check-notarized", (REPO / "tools/check-notarized").read_text())
        write_executable(self.scratch / "tools/verify-bundle", STUB_VERIFY_BUNDLE)

        self.app = self.scratch / "Torchsnap.app"
        (self.app / "Contents").mkdir(parents=True)
        (self.app / "Contents/Info.plist").write_text("0.17.0\n")
        self.dmg = self.scratch / "Torchsnap.dmg"
        self.dmg.write_text("stand-in disk image")

    def check(self, *arguments, **env):
        environment = {
            **os.environ,
            "PATH": f"{self.scratch / 'stubs'}:{os.environ['PATH']}",
            "STUB_LOG": str(self.log),
            "TMPDIR": str(self.tmp),
            **env,
        }
        return subprocess.run(
            [str(self.scratch / "tools/check-notarized"), *arguments],
            capture_output=True, text=True, env=environment,
        )

    def calls(self):
        return self.log.read_text().splitlines()

    def calls_starting(self, prefix):
        return [call for call in self.calls() if call.startswith(prefix)]

    def assert_fails(self, result, message):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(message, result.stderr)


class AppTest(CheckNotarizedCase):
    def test_a_notarized_app_passes(self):
        result = self.check(str(self.app))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_starting("spctl"), [f"spctl -a -vv -t exec {self.app}"])
        self.assertEqual(self.calls_starting("xcrun"), [f"xcrun stapler validate -q {self.app}"])
        self.assertEqual(self.calls_starting("verify-bundle"),
                         [f"verify-bundle {self.app} --signed --stapled --check-helpers"])

    def test_a_gatekeeper_refusal_fails(self):
        self.assert_fails(self.check(str(self.app), STUB_SPCTL_FAIL="1"), "does not accept")

    def test_a_missing_stapled_ticket_fails(self):
        self.assert_fails(self.check(str(self.app), STUB_STAPLE_FAIL="1"), "has no stapled ticket")

    def test_a_rejected_bundle_check_fails(self):
        self.assert_fails(self.check(str(self.app), STUB_VERIFY_BUNDLE_FAIL="1"), "tools/verify-bundle rejects")

    def test_the_version_is_checked_only_when_asked_for(self):
        (self.app / "Contents/Info.plist").write_text("0.16.0\n")
        self.assertEqual(self.check(str(self.app)).returncode, 0)
        self.assert_fails(self.check(str(self.app), "--version", "0.17.0"), "reports version 0.16.0")

    def test_the_version_that_matches_passes(self):
        self.assertEqual(self.check(str(self.app), "--version", "0.17.0").returncode, 0)

    def test_a_missing_app_fails(self):
        shutil.rmtree(self.app)
        self.assert_fails(self.check(str(self.app)), "not found")


class DiskImageTest(CheckNotarizedCase):
    def mount_point(self):
        [call] = self.calls_starting("diskutil image attach")
        words = call.split()
        return pathlib.Path(words[words.index("--mountPoint") + 1])

    def test_a_notarized_image_passes_and_is_detached(self):
        result = self.check(str(self.dmg), "--version", "0.17.0")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_starting("spctl"),
                         [f"spctl -a -vv -t open --context context:primary-signature {self.dmg}",
                          f"spctl -a -vv -t exec {self.mount_point()}/Torchsnap.app"])
        self.assertEqual(self.calls_starting("diskutil eject"), [f"diskutil eject {self.mount_point()}"])
        self.assertFalse(self.mount_point().exists(), "the mount directory is removed")

    def test_the_image_is_mounted_read_only(self):
        self.check(str(self.dmg))
        [call] = self.calls_starting("diskutil image attach")
        self.assertIn("--readOnly", call)

    def test_a_gatekeeper_refusal_fails_before_the_mount(self):
        self.assert_fails(self.check(str(self.dmg), STUB_SPCTL_FAIL="1"), "does not accept")
        self.assertEqual(self.calls_starting("diskutil"), [])

    def test_an_image_without_a_ticket_fails(self):
        self.assert_fails(self.check(str(self.dmg), STUB_STAPLE_FAIL="1"), "has no stapled ticket")

    def test_an_app_in_the_image_that_fails_the_bundle_check_fails_and_is_detached(self):
        result = self.check(str(self.dmg), STUB_VERIFY_BUNDLE_FAIL_MOUNTED="1")
        self.assert_fails(result, "tools/verify-bundle rejects the app in")
        self.assertEqual(self.calls_starting("diskutil eject"), [f"diskutil eject {self.mount_point()}"])
        self.assertFalse(self.mount_point().exists(), "the mount directory is removed")

    def test_an_app_in_the_image_with_another_version_fails(self):
        self.assert_fails(self.check(str(self.dmg), "--version", "0.17.0", STUB_MOUNTED_VERSION="0.16.0"),
                          "reports version 0.16.0")

    def test_an_image_that_cannot_be_mounted_fails_without_detaching(self):
        self.assert_fails(self.check(str(self.dmg), STUB_ATTACH_FAIL="1"), "could not mount")
        self.assertEqual(self.calls_starting("diskutil eject"), [])
        self.assertFalse(self.mount_point().exists(), "the mount directory is removed")

    def test_a_detach_that_stays_busy_is_retried_and_then_forced(self):
        result = self.check(str(self.dmg), STUB_DETACH_BUSY="1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(self.calls_starting("diskutil eject /")), 5, self.calls())
        self.assertEqual(self.calls_starting("diskutil eject force"),
                         [f"diskutil eject force {self.mount_point()}"])
        self.assertFalse(self.mount_point().exists(), "the mount directory is removed")

    def test_a_detach_that_cannot_be_forced_fails(self):
        self.assert_fails(self.check(str(self.dmg), STUB_DETACH_STUCK="1"), "could not detach")


class UsageTest(CheckNotarizedCase):
    def test_no_argument_prints_the_usage(self):
        self.assert_fails(self.check(), "usage")

    def test_two_targets_are_refused(self):
        self.assert_fails(self.check(str(self.app), str(self.dmg)), "only one")

    def test_an_unknown_option_is_refused(self):
        self.assert_fails(self.check("--bogus"), "unknown option")

    def test_a_target_of_another_kind_is_refused(self):
        self.assert_fails(self.check(str(self.scratch / "Torchsnap.zip")), "neither an app")


if __name__ == "__main__":
    unittest.main()
