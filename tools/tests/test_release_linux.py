# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for `release-build-linux` in just/release.just. The recipe runs
# for real, with `just`, in a scratch git repository whose remote is a
# bare repository next to it. The container is a stub of
# `tools/linux-container` that records its command line and leaves the
# files a real build would. The credential file is one the test writes
# with made-up values, so no real key is read and nothing is signed.

import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent

VERSION = "0.17.0"
PASSWORD = "made-up-password-2208"
KEY_TEXT = "MADE-UP-KEY-TEXT-9134"

# The release recipes name `BUNDLE_OUT`, which `macos.just` defines. That
# file is left out because its recipes are active on a Mac and need the
# whole recipe tree. On a Mac `release-build` of the real file is active
# too, and its dependencies that this test never runs are empty here.
STUB_JUSTFILE = """\
set allow-duplicate-recipes

BUNDLE_OUT := "target/bundle"

import 'just/release.just'

fullcycle:
update-archive:
signed-dmg:
"""

# What the recipe's container run leaves in `target/bundle`, for the
# architecture its `--arch` names.
LINUX_CONTAINER = """\
#!/usr/bin/env bash
printf '%s\\n' "$*" >> "$STUB_LOG"
env | grep -E '^(APPLE_|TAURI_|TORCHSNAP_UPDATER)' | sed 's/^/leaked-env /' >> "$STUB_LOG" || true
arch="$2"
[ "${STUB_CONTAINER_FAIL:-}" != "$arch" ] || exit 1
mkdir -p target/bundle
printf 'appimage %s' "$arch" > "target/bundle/Torchsnap-$arch.AppImage"
printf 'SIGNATURE' > "target/bundle/Torchsnap-$arch.AppImage.sig"
printf 'tarball %s' "$arch" > "target/bundle/Torchsnap-$arch.tar.gz"
[ "${STUB_NO_APPIMAGE:-}" != "$arch" ] || rm "target/bundle/Torchsnap-$arch.AppImage"
"""

ARCHES = ("x86_64", "aarch64")

CARGO = """\
#!/usr/bin/env bash
[ "$1" = metadata ] || exit 1
printf '{"packages":[{"name":"torchsnap-app","version":"%s"}]}' "$STUB_APP_VERSION"
"""


def write_executable(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(0o755)


def git(cwd, *args):
    return subprocess.run(["git", "-C", str(cwd), *args], check=True, capture_output=True, text=True).stdout


def sha256(text):
    return hashlib.sha256(text.encode()).hexdigest()


class ReleaseBuildLinuxTest(unittest.TestCase):
    def setUp(self):
        self.scratch = pathlib.Path(tempfile.mkdtemp(prefix="release-linux-test-"))
        self.addCleanup(shutil.rmtree, self.scratch, ignore_errors=True)
        self.repo = self.scratch / "repo"
        self.origin = self.scratch / "origin.git"
        self.stubs = self.scratch / "stubs"
        self.home = self.scratch / "home"
        self.home.mkdir()
        self.log = self.scratch / "calls.log"
        self.log.touch()

        write_executable(self.stubs / "cargo", CARGO)
        write_executable(self.repo / "tools/linux-container", LINUX_CONTAINER)
        write_executable(self.repo / "tools/with-release-env", (REPO / "tools/with-release-env").read_text())
        (self.repo / "just").mkdir(exist_ok=True)
        shutil.copy(REPO / "just/release.just", self.repo / "just/release.just")
        (self.repo / "Justfile").write_text(STUB_JUSTFILE)
        (self.repo / "Cargo.lock").write_text(
            f'[[package]]\nname = "torchsnap-app"\nversion = "{VERSION}"\n'
        )
        (self.repo / ".gitignore").write_text("target/\n")

        git(self.scratch, "init", "--bare", "-b", "main", str(self.origin))
        git(self.repo, "init", "-b", "main")
        git(self.repo, "config", "user.email", "test@example.com")
        git(self.repo, "config", "user.name", "Test")
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-m", "release candidate")
        git(self.repo, "remote", "add", "origin", str(self.origin))
        git(self.repo, "push", "-u", "origin", "main")

        self.key_path = self.scratch / "updater.key"
        self.key_path.write_text(KEY_TEXT)
        self.env_file = self.scratch / "release.env"
        self.write_env_file()

    def write_env_file(self, drop=()):
        values = {
            "APPLE_API_KEY": "KEYID",
            "TORCHSNAP_UPDATER_KEY_PATH": str(self.key_path),
            "TORCHSNAP_UPDATER_KEY_PASSWORD": PASSWORD,
        }
        lines = [f'{k}="{v}"' for k, v in values.items() if k not in drop]
        self.env_file.write_text("\n".join(lines) + "\n")

    def run_recipe(self, version=VERSION, **env):
        environment = {k: v for k, v in os.environ.items() if not k.startswith(("APPLE_", "TORCHSNAP_", "TAURI_"))}
        environment.update(
            PATH=f"{self.stubs}:{environment['PATH']}",
            HOME=str(self.home),
            STUB_LOG=str(self.log),
            STUB_APP_VERSION=VERSION,
            TORCHSNAP_RELEASE_ENV=str(self.env_file),
        )
        environment.update(env)
        return subprocess.run(
            ["just", "release-build-linux", version],
            cwd=self.repo, capture_output=True, text=True, env=environment,
        )

    def assert_fails_before_the_build(self, result, text):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(text, result.stderr)
        self.assertEqual(self.log.read_text(), "", "the container must not have run")

    @property
    def dist(self):
        return self.repo / "target/release-dist-linux"

    def test_the_files_of_both_architectures_and_their_receipt_are_staged(self):
        result = self.run_recipe()
        self.assertEqual(result.returncode, 0, result.stderr)
        files = [f"Torchsnap-{arch}.{kind}" for arch in ARCHES for kind in ("AppImage", "AppImage.sig", "tar.gz")]
        self.assertEqual(sorted(p.name for p in self.dist.iterdir()), sorted(files + ["linux.json"]))
        receipt = json.loads((self.dist / "linux.json").read_text())
        checksums = {}
        for arch in ARCHES:
            checksums[f"Torchsnap-{arch}.AppImage"] = sha256(f"appimage {arch}")
            checksums[f"Torchsnap-{arch}.tar.gz"] = sha256(f"tarball {arch}")
        self.assertEqual(receipt, {
            "version": VERSION,
            "commit": git(self.repo, "rev-parse", "HEAD").strip(),
            "sha256": checksums,
        })

    def test_a_container_of_each_architecture_builds_the_update_archive_and_the_tarball(self):
        self.run_recipe()
        calls = self.log.read_text().splitlines()
        self.assertEqual([call.split()[:2] for call in calls], [["--arch", arch] for arch in ARCHES])
        for call in calls:
            self.assertTrue(call.endswith("update-archive tarball"), call)

    def test_the_release_file_and_the_key_are_mounted_read_only(self):
        self.run_recipe()
        call = self.log.read_text().splitlines()[0]
        self.assertIn(f"--mount {self.env_file}:/run/torchsnap/release.env:ro", call)
        self.assertIn(f"--mount {self.key_path}:/run/torchsnap/updater.key:ro", call)
        self.assertIn("--env TORCHSNAP_RELEASE_ENV=/run/torchsnap/release.env", call)
        self.assertIn("--env TORCHSNAP_UPDATER_KEY_PATH=/run/torchsnap/updater.key", call)

    def test_no_credential_reaches_the_container_through_the_environment_or_the_command_line(self):
        self.run_recipe()
        log = self.log.read_text()
        self.assertNotIn(PASSWORD, log)
        self.assertNotIn("leaked-env", log)

    def test_a_failed_container_run_stages_nothing(self):
        result = self.run_recipe(STUB_CONTAINER_FAIL="aarch64")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.dist.exists())

    def test_a_missing_appimage_after_the_build_stages_nothing(self):
        result = self.run_recipe(STUB_NO_APPIMAGE="aarch64")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Torchsnap-aarch64.AppImage", result.stderr)
        self.assertFalse((self.dist / "linux.json").exists())

    def test_a_stale_staging_directory_is_replaced(self):
        self.dist.mkdir(parents=True)
        (self.dist / "stale").write_text("old")
        self.assertEqual(self.run_recipe().returncode, 0)
        self.assertFalse((self.dist / "stale").exists())

    def test_a_version_that_is_not_the_crates_is_refused(self):
        self.assert_fails_before_the_build(self.run_recipe("0.18.0"), "0.18.0")

    def test_a_version_that_is_not_semver_is_refused(self):
        self.assert_fails_before_the_build(self.run_recipe("v1"), "")

    def test_a_branch_other_than_main_is_refused(self):
        git(self.repo, "checkout", "-q", "-b", "topic")
        self.assert_fails_before_the_build(self.run_recipe(), "not on main")

    def test_a_dirty_tree_is_refused(self):
        (self.repo / "untracked").write_text("x")
        self.assert_fails_before_the_build(self.run_recipe(), "uncommitted or untracked")

    def test_a_head_that_is_not_origin_main_is_refused(self):
        (self.repo / "more").write_text("x")
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-m", "not pushed")
        self.assert_fails_before_the_build(self.run_recipe(), "differs from origin/main")

    def test_a_missing_release_file_is_refused(self):
        self.env_file.unlink()
        self.assert_fails_before_the_build(self.run_recipe(), "TORCHSNAP_UPDATER_KEY_PATH")

    def test_a_missing_password_is_refused(self):
        self.write_env_file(drop=("TORCHSNAP_UPDATER_KEY_PASSWORD",))
        self.assert_fails_before_the_build(self.run_recipe(), "PASSWORD")

    def test_a_missing_key_file_is_refused(self):
        self.key_path.unlink()
        self.assert_fails_before_the_build(self.run_recipe(), "updater key")

    def test_the_apple_credentials_are_not_required(self):
        # The file of this test has no signing identity and no notary key.
        self.assertEqual(self.run_recipe().returncode, 0)


if __name__ == "__main__":
    unittest.main()
