# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the release recipes of just/release.just. The recipes run
# for real, with `just`, in a scratch git repository: its Justfile imports
# the real recipe files and stubs the recipes that build (`fullcycle` and
# `bundle`), the tools of `tools/` and the commands that need Apple, the
# network or GitHub
# (`codesign`, `spctl`, `xcrun`, `security`, `cargo`, `curl`, `gh`,
# `diskutil`, which "mounts" a copy of the bundle). The
# remote is a bare repository next to the scratch repository. Nothing
# reaches a real keychain, key, notary service or release; the credential
# file is one the test writes with made-up values.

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

from support import scratch_git, write_executable

MACOS_ONLY = "the release and bundle recipes are macOS-only ([macos] in just/)"

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
RELEASE_JUST = REPO / "just/release.just"
GADGETS_JUST = REPO / "just/gadgets.just"

BUILD = "release-build"
PUBLISH = "release-publish"
CHECK_VERSION = "release-check-version"

VERSION = "0.17.0"
IDENTITY = "Developer ID Application: Example (TEAM123456)"
PASSWORD = "made-up-password-7731"
KEY_TEXT = "MADE-UP-KEY-TEXT-5520"

REAL_RECIPE = "release-real-archive-tests"
REAL_ARCHIVE_URL = "https://github.com/jakobwesthoff/torchsnap/releases/download/v0.16.0/Torchsnap.app.tar.gz"
REAL_ARCHIVE_FEED = REPO / "crates/torchsnap-updates/tests/fixtures/updater/release-0.16.0.json"

# What the curl stub serves as the 0.16.0 archive, and its checksum, which
# the harness hands the recipe in place of the pin of the real archive.
STUB_ARCHIVE_BYTES = "fake archive"
STUB_ARCHIVE_SHA256 = hashlib.sha256(STUB_ARCHIVE_BYTES.encode()).hexdigest()


def today():
    return subprocess.run(["date", "+%F"], capture_output=True, text=True, check=True).stdout.strip()


# The signing, DMG and release recipes are the real ones. Only the steps
# that build something are stubbed, and the stubs come after the imports so
# that they replace the real recipes of the same name.
STUB_JUSTFILE = """\
set allow-duplicate-recipes

import 'just/release.just'
import 'just/gadgets.just'
import 'just/bundle.just'
import 'just/macos.just'

fullcycle:
    #!/usr/bin/env bash
    echo "fullcycle api_key=${APPLE_API_KEY:-unset} password=${TORCHSNAP_UPDATER_KEY_PASSWORD:-unset}" >> "$STUB_LOG"

test-tools:
    @echo "test-tools" >> "$STUB_LOG"

bundle:
    #!/usr/bin/env bash
    set -euo pipefail
    echo "bundle api_key=${APPLE_API_KEY:-unset}" >> "$STUB_LOG"
    app=target/bundle/Torchsnap.app
    rm -rf target/bundle
    mkdir -p "$app/Contents/MacOS"
    cat > "$app/Contents/Info.plist" <<PLIST
    <?xml version="1.0" encoding="UTF-8"?>
    <plist version="1.0"><dict>
    <key>CFBundleShortVersionString</key><string>${STUB_BUNDLE_VERSION:-0.17.0}</string>
    </dict></plist>
    PLIST
    cp "$STUB_BINARY" "$app/Contents/MacOS/torchsnap"
    chmod +x "$app/Contents/MacOS/torchsnap"
    if [ -n "${STUB_APPLEDOUBLE:-}" ]; then echo apple > "$app/Contents/MacOS/._stray"; fi
    if [ -n "${STUB_DIRTY:-}" ]; then echo changed >> CHANGELOG.md; fi
"""

# Executables of the scratch `tools/` directory.
TOOLS = {
    "list-helpers": """\
#!/usr/bin/env bash
echo "torchsnap-compile-helper app.torchsnap.compile-helper"
""",
    "build-dmg": """\
#!/usr/bin/env bash
echo "build-dmg $*" >> "$STUB_LOG"
while [ $# -gt 0 ]; do
    if [ "$1" = --out ]; then echo "stub dmg" > "$2"; fi
    shift
done
""",
    "notarize": """\
#!/usr/bin/env bash
echo "notarize $* api_key=${APPLE_API_KEY:-unset}" >> "$STUB_LOG"
case "$1" in *.zip) [ -z "${STUB_NOTARIZE_APP_FAIL:-}" ] || exit 1 ;; esac
exit "${STUB_NOTARIZE_EXIT:-0}"
""",
    "verify-bundle": """\
#!/usr/bin/env bash
echo "verify-bundle $*" >> "$STUB_LOG"
case "$1" in
    *torchsnap-dmg-mount*) [ -z "${STUB_VERIFY_BUNDLE_FAIL_MOUNTED:-}" ] || exit 1 ;;
esac
[ -z "${STUB_VERIFY_BUNDLE_FAIL:-}" ]
""",
    "linux-container": """\
#!/usr/bin/env bash
echo "linux-container $*" >> "$STUB_LOG"
[ -z "${STUB_CONTAINER_FAIL:-}" ] || exit 1
arch="$2"
mkdir -p target/bundle
printf 'built appimage %s' "$arch" > "target/bundle/Torchsnap-$arch.AppImage"
printf 'BUILT-LINUX-SIGNATURE\\n' > "target/bundle/Torchsnap-$arch.AppImage.sig"
printf 'built tarball %s' "$arch" > "target/bundle/Torchsnap-$arch.tar.gz"
""",
    "release-feed": """\
#!/usr/bin/env bash
echo "release-feed $*" >> "$STUB_LOG"
linux_signatures=()
while [ $# -gt 0 ]; do
    case "$1" in
        --version) version="$2" ;;
        --commit) commit="$2" ;;
        --dmg-sha256) sha="$2" ;;
        --signature) signature="$(tr -d '[:space:]' < "$2")" ;;
        --linux-signature) linux_signatures+=("$2") ;;
        --linux-receipt) receipt="$2" ;;
    esac
    shift
done
feed=$(jq -n --arg v "$version" --arg c "$commit" --arg s "$sha" --arg sig "$signature" \\
    '{version: $v, commit: $c, dmg_sha256: $s, notes: "notes", platforms: {"darwin-aarch64": {signature: $sig}}}')
for pair in "${linux_signatures[@]}"; do
    feed=$(jq --arg key "linux-${pair%%=*}" --arg sig "$(tr -d '[:space:]' < "${pair#*=}")" \\
        '.platforms[$key] = {signature: $sig}' <<<"$feed")
done
[ -z "${receipt:-}" ] || feed=$(jq --slurpfile r "$receipt" '.linux_sha256 = $r[0].sha256' <<<"$feed")
echo "$feed"
""",
}

# The binary inside the bundle: only `--verify-update` is of interest.
APP_BINARY = """\
#!/usr/bin/env bash
echo "verify-update $*" >> "$STUB_LOG"
exit "${STUB_VERIFY_UPDATE_EXIT:-0}"
"""

# Commands found through PATH.
COMMANDS = {
    "cargo": """\
#!/usr/bin/env bash
echo "cargo $*" >> "$STUB_LOG"
case "$1" in
    test)
        case "$*" in
            *"--test api_compatibility"*)
                echo "cargo-api-check released=${TORCHSNAP_RELEASED_API:-unset} schema=$(cat "$TORCHSNAP_RELEASED_API/manifest-schema.json" 2>/dev/null)" >> "$STUB_LOG"
                if [ -n "${STUB_API_CHECK_EXIT:-}" ]; then echo "error: api check failed" >&2; fi
                exit "${STUB_API_CHECK_EXIT:-0}"
                ;;
        esac
        echo "cargo-test archive=${TORCHSNAP_REAL_UPDATE_ARCHIVE:-unset} api_key=${APPLE_API_KEY:-unset}" >> "$STUB_LOG"
        echo "running 0 tests"
        echo "test result: ok. 0 passed; 0 failed; 0 ignored"
        echo "running ${STUB_REAL_TESTS_PASSED:-2} tests"
        echo "test result: ok. ${STUB_REAL_TESTS_PASSED:-2} passed; 0 failed; 0 ignored"
        echo "test result: ok. 0 passed; 0 failed; 0 ignored"
        if [ -n "${STUB_REAL_TESTS_EXIT:-}" ]; then echo "error: test failed" >&2; fi
        exit "${STUB_REAL_TESTS_EXIT:-0}"
        ;;
    metadata)
        printf '{"packages":[{"name":"torchsnap-app","version":"%s"}]}' "$STUB_APP_VERSION"
        ;;
    run)
        echo "cargo-run password=${TORCHSNAP_UPDATER_KEY_PASSWORD:+set} key_in_env=${KEY_MARKER:-no}" >> "$STUB_LOG"
        [ -z "${STUB_SIGN_FAIL:-}" ] || exit 1
        while [ $# -gt 0 ]; do
            case "$1" in
                --file) file="$2" ;;
                --version) version="$2" ;;
            esac
            shift
        done
        echo "SIGNATURE-FOR-$version" > "$file.sig"
        ;;
esac
""",
    "codesign": """\
#!/usr/bin/env bash
echo "codesign $*" >> "$STUB_LOG"
""",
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
    "diskutil": """\
#!/usr/bin/env bash
echo "diskutil $*" >> "$STUB_LOG"
case "$1" in
    image)
        [ -z "${STUB_ATTACH_FAIL:-}" ] || exit 1
        while [ $# -gt 0 ]; do
            case "$1" in
                --mountPoint) mountpoint="$2"; shift ;;
                -*) ;;
                *) image="$1" ;;
            esac
            shift
        done
        [ -f "$image" ] || exit 1
        cp -R target/bundle/Torchsnap.app "$mountpoint/"
        if [ -n "${STUB_MOUNTED_VERSION:-}" ]; then
            plutil -replace CFBundleShortVersionString -string "$STUB_MOUNTED_VERSION" \
                "$mountpoint/Torchsnap.app/Contents/Info.plist"
        fi
        ;;
    eject)
        [ -z "${STUB_DETACH_STUCK:-}" ] || exit 1
        [ "$2" = force ] || [ -z "${STUB_DETACH_BUSY:-}" ] || exit 1
        rm -rf "${!#}/Torchsnap.app"
        ;;
esac
""",
    "security": """\
#!/usr/bin/env bash
echo '  1) ABCDEF "Developer ID Application: Example (TEAM123456)"'
""",
    "curl": """\
#!/usr/bin/env bash
echo "curl $*" >> "$STUB_LOG"
case "$*" in
    *"releases/download/"*)
        [ -z "${STUB_ARCHIVE_FAIL:-}" ] || exit 22
        while [ $# -gt 0 ]; do
            if [ "$1" = -o ]; then printf '%s' "${STUB_ARCHIVE_BYTES:-fake archive}" > "$2"; fi
            shift
        done
        exit 0 ;;
    *"-w"*) printf 200; exit 0 ;;
esac
[ -n "${STUB_FEED_VERSION:-}" ] || exit 22
printf '{"version":"%s"}' "$STUB_FEED_VERSION"
""",
    "gh": """\
#!/usr/bin/env bash
echo "gh $*" >> "$STUB_LOG"
case "$*" in
    "release view"*) echo "${STUB_ASSETS:-Torchsnap-aarch64.AppImage,Torchsnap-aarch64.AppImage.sig,Torchsnap-aarch64.tar.gz,Torchsnap-x86_64.AppImage,Torchsnap-x86_64.AppImage.sig,Torchsnap-x86_64.tar.gz,Torchsnap.app.tar.gz,Torchsnap.app.tar.gz.sig,Torchsnap.dmg,release.json}" ;;
    "repo view --json nameWithOwner"*) echo "jakobwesthoff/torchsnap" ;;
    "repo view --json visibility"*) echo PRIVATE ;;
    "api "*) echo "${STUB_LATEST_TAG:-v0.17.0}" ;;
esac
""",
}


class ReleaseCase(unittest.TestCase):
    """A scratch repository on `main`, in sync with its bare remote."""

    def setUp(self):
        self.scratch = pathlib.Path(tempfile.mkdtemp(prefix="release-recipe-test-"))
        self.addCleanup(shutil.rmtree, self.scratch, ignore_errors=True)
        self.repo = self.scratch / "repo"
        self.origin = self.scratch / "origin.git"
        self.stubs = self.scratch / "stubs"
        self.home = self.scratch / "home"
        self.home.mkdir()
        self.log = self.scratch / "calls.log"
        self.log.touch()
        self.tmp = self.scratch / "tmp"
        self.tmp.mkdir()

        for name, text in COMMANDS.items():
            write_executable(self.stubs / name, text)
        for name, text in TOOLS.items():
            write_executable(self.repo / "tools" / name, text)
        # The real tools: `with-release-env` keeps the credentials out of the
        # build, and `check-notarized` runs the checks of a notarized app.
        for name in ("with-release-env", "check-notarized"):
            write_executable(self.repo / "tools" / name, (REPO / "tools" / name).read_text())
        binary = self.scratch / "binary"
        write_executable(binary, APP_BINARY)
        self.binary = binary

        (self.repo / "just").mkdir(exist_ok=True)
        for name in ("release", "bundle", "macos"):
            shutil.copy(REPO / f"just/{name}.just", self.repo / f"just/{name}.just")
        (self.repo / "Justfile").write_text(STUB_JUSTFILE)
        (self.repo / "packaging/updater").mkdir(parents=True)
        (self.repo / "packaging/updater/pubkey.txt").write_text("PUBKEY\n")
        (self.repo / "packaging/macos").mkdir(parents=True)
        (self.repo / "packaging/macos/min-macos").write_text("11.0\n")
        (self.repo / "Cargo.lock").write_text(
            f'[[package]]\nname = "other"\nversion = "9.9.9"\n\n'
            f'[[package]]\nname = "torchsnap-app"\nversion = "{VERSION}"\n'
        )
        (self.repo / ".gitignore").write_text("target/\n")
        self.write_changelog()
        shutil.copy(GADGETS_JUST, self.repo / "just/gadgets.just")
        self.write_contract()
        self.snapshot()

        scratch_git(self.scratch, "init", "--bare", "-b", "main", str(self.origin))
        scratch_git(self.repo, "init", "-b", "main")
        scratch_git(self.repo, "config", "user.email", "test@example.com")
        scratch_git(self.repo, "config", "user.name", "Test")
        scratch_git(self.repo, "add", "-A")
        scratch_git(self.repo, "commit", "-m", "release candidate")
        scratch_git(self.repo, "remote", "add", "origin", str(self.origin))
        scratch_git(self.repo, "push", "-u", "origin", "main")

        self.key_path = self.scratch / "updater.key"
        self.key_path.write_text(KEY_TEXT)
        self.api_key_path = self.scratch / "AuthKey.p8"
        self.api_key_path.write_text("api")
        self.env_file = self.scratch / "release.env"
        self.write_env_file()

    def write_contract(self, schema="{}"):
        """The files of the gadget API that `api-live-set` copies."""
        files = {
            "gadgets/gadget-sdk/wit/torchsnap-gadget.wit": "package torchsnap:gadget@0.10.0;\n",
            "gadgets/gadget-sdk/wit/deps/host/host.wit": "package torchsnap:host@0.10.0;\n",
            "gadgets/gadget-manifest/manifest-schema.json": schema,
            "gadgets/gadget-manifest/tests/all-keys.toml": "[gadget]\n",
            "gadgets/alpha/manifest.toml": "[gadget]\nid = \"alpha\"\n",
            "crates/torchsnap-gadget-runtime/tests/fixtures/beta-gadget/manifest.toml": "[gadget]\nid = \"beta\"\n",
            "gadgets/gadget-sdk/tests/fixtures/gamma/manifest.toml": "[gadget]\nid = \"gamma\"\n",
            "gadgets/gadget-sdk/tests/fixtures/manifest-prefixes/manifest.toml": "[gadget]\nprefixes = []\n",
        }
        for name, text in files.items():
            path = self.repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)

    def snapshot(self):
        """Make the released copy equal to the live contract, as `api-snapshot` leaves it."""
        copy = self.repo / "gadgets/released-api"
        copy.mkdir(parents=True, exist_ok=True)
        (copy / "accepted-breaks.toml").write_text("# none\n")
        (copy / "README.md").write_text("The released copy.\n")
        for name in ("wit", "manifests", "manifest-schema.json"):
            target = copy / name
            if target.is_dir():
                shutil.rmtree(target)
            elif target.exists():
                target.unlink()
        subprocess.run(["just", "api-live-set", str(copy)], cwd=self.repo, check=True, capture_output=True)

    def write_changelog(self, version=VERSION, date=None, link=True):
        date = date or today()
        text = f"## [Unreleased]\n\n## [{version}] - {date}\n\n### Added\n\n- Something.\n\n"
        if link:
            text += f"[{version}]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v{version}\n"
        (self.repo / "CHANGELOG.md").write_text(text)

    def commit_and_push(self, message="more"):
        scratch_git(self.repo, "add", "-A")
        scratch_git(self.repo, "commit", "-m", message)
        scratch_git(self.repo, "push", "origin", "main")

    def write_env_file(self, drop=(), **override):
        values = {
            "APPLE_SIGNING_IDENTITY": IDENTITY,
            "APPLE_API_ISSUER": "issuer-uuid",
            "APPLE_API_KEY": "KEYID",
            "APPLE_API_KEY_PATH": str(self.api_key_path),
            "TORCHSNAP_UPDATER_KEY_PATH": str(self.key_path),
            "TORCHSNAP_UPDATER_KEY_PASSWORD": PASSWORD,
            "KEY_MARKER": "leaked",
        }
        values.update(override)
        lines = [f'{k}="{v}"' for k, v in values.items() if k not in drop]
        self.env_file.write_text("\n".join(lines) + "\n")

    def env(self, **extra):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("APPLE_", "TORCHSNAP_", "TAURI_"))}
        env.update(
            PATH=f"{self.stubs}:{env['PATH']}",
            HOME=str(self.home),
            TMPDIR=str(self.tmp),
            STUB_LOG=str(self.log),
            STUB_BINARY=str(self.binary),
            STUB_APP_VERSION=VERSION,
            STUB_FEED_VERSION="0.16.0",
            TORCHSNAP_RELEASE_ENV=str(self.env_file),
        )
        env.update(extra)
        return env

    def run_recipe(self, recipe, version=VERSION, **env):
        return subprocess.run(
            ["just", "--set", "REAL_ARCHIVE_SHA256", STUB_ARCHIVE_SHA256, recipe, version],
            cwd=self.repo, capture_output=True, text=True, env=self.env(**env),
        )

    def run_plain(self, recipe, **env):
        """A recipe without a version argument."""
        return subprocess.run(
            ["just", "--set", "REAL_ARCHIVE_SHA256", STUB_ARCHIVE_SHA256, recipe],
            cwd=self.repo, capture_output=True, text=True, env=self.env(**env),
        )

    @property
    def cache_archive(self):
        return self.home / ".cache/torchsnap/release/real-archives/0.16.0/Torchsnap.app.tar.gz"

    LINUX_ARCHES = ("x86_64", "aarch64")
    LINUX_FILES = {
        name: text
        for arch in LINUX_ARCHES
        for name, text in (
            (f"Torchsnap-{arch}.AppImage", f"appimage bytes {arch}"),
            (f"Torchsnap-{arch}.AppImage.sig", "LINUX-SIGNATURE\n"),
            (f"Torchsnap-{arch}.tar.gz", f"tarball bytes {arch}"),
        )
    }

    def stage_linux(self, version=VERSION):
        """The files `release-build-linux` stages on the Linux machine and
        that are copied here, for the commit the repository is at now."""
        directory = self.repo / "target/release-dist-linux"
        shutil.rmtree(directory, ignore_errors=True)
        directory.mkdir(parents=True)
        for name, text in self.LINUX_FILES.items():
            (directory / name).write_text(text)
        (directory / "linux.json").write_text(json.dumps({
            "version": version,
            "commit": scratch_git(self.repo, "rev-parse", "HEAD").strip(),
            "sha256": {
                name: hashlib.sha256(text.encode()).hexdigest()
                for name, text in self.LINUX_FILES.items()
                if not name.endswith(".sig")
            },
        }))
        return directory

    def build(self, version=VERSION, linux=True, **env):
        if linux:
            self.stage_linux(version)
        return self.run_recipe(BUILD, version, **env)

    def calls(self):
        return self.log.read_text().splitlines()

    def calls_starting(self, prefix):
        return [c for c in self.calls() if c.startswith(prefix)]

    def index_of(self, prefix):
        for i, call in enumerate(self.calls()):
            if call.startswith(prefix):
                return i
        self.fail(f"no call starting with {prefix!r} in {self.calls()}")

    def attach_call(self):
        """The mount point and the image of the one `diskutil image attach` call."""
        [call] = self.calls_starting("diskutil image attach")
        words = call.split()
        return pathlib.Path(words[words.index("--mountPoint") + 1]), words[-1]

    @property
    def dist(self):
        return self.repo / "target/release-dist"

    def assert_build_fails(self, result, message):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(message, result.stderr)
        self.assertFalse((self.dist / "release.json").exists(), "a failed build must not stage a release.json")


# =========================================================
# release-build
# =========================================================


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BuildHappyPathTest(ReleaseCase):
    def test_a_release_is_staged(self):
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stderr)
        for name in ("Torchsnap.dmg", "Torchsnap.app.tar.gz", "Torchsnap.app.tar.gz.sig", "release.json"):
            self.assertTrue((self.dist / name).is_file(), name)
        self.assertIn(f"just release-publish {VERSION}", result.stdout)

    def test_the_steps_run_in_the_documented_order(self):
        self.build()
        order = [
            "cargo-api-check", "fullcycle", "test-tools", "bundle ", "codesign", "notarize ", "cargo-run",
            "verify-update", "build-dmg", "xcrun stapler validate -q target/bundle/Torchsnap.dmg",
            "diskutil image attach", "diskutil eject", "release-feed",
        ]
        positions = [self.index_of(step) for step in order]
        self.assertEqual(positions, sorted(positions), self.calls())

    def test_the_update_archive_is_checked_by_the_binary_it_contains(self):
        self.build()
        [call] = self.calls_starting("verify-update")
        archive = "target/bundle/Torchsnap.app.tar.gz"
        self.assertEqual(call, f"verify-update --verify-update {archive} {archive}.sig {VERSION}")

    def test_the_archive_has_one_top_level_directory(self):
        self.build()
        listing = subprocess.run(
            ["tar", "-tzf", str(self.dist / "Torchsnap.app.tar.gz")], capture_output=True, text=True, check=True
        ).stdout.splitlines()
        self.assertEqual(listing[0], "Torchsnap.app/")
        self.assertTrue(all(line.startswith("Torchsnap.app/") for line in listing), listing)

    def test_the_app_is_checked_in_the_bundle_the_archive_and_the_dmg(self):
        self.build()
        checks = self.calls_starting("verify-bundle")
        self.assertEqual(len(checks), 3, checks)
        # The signed bundle is checked as it is signed, before it has a ticket.
        self.assertEqual(checks[0], "verify-bundle target/bundle/Torchsnap.app --signed --check-helpers")
        self.assertTrue(all(c.endswith("--signed --stapled --check-helpers") for c in checks[1:]), checks)
        mountpoint, _ = self.attach_call()
        paths = [c.split()[1] for c in checks]
        self.assertTrue(paths[1].endswith("/Torchsnap.app") and not paths[1].startswith("target/"), paths)
        self.assertEqual(paths[2], f"{mountpoint}/Torchsnap.app")
        self.assertEqual(len(self.calls_starting("spctl -a -vv -t exec")), 2)
        self.assertEqual(len(self.calls_starting("spctl -a -vv -t open --context context:primary-signature")), 1)

    def test_the_dmg_is_mounted_read_only_and_detached_once(self):
        self.build()
        [attach] = self.calls_starting("diskutil image attach")
        self.assertIn(" --readOnly ", attach)
        self.assertIn(" --nobrowse ", attach)
        mountpoint, image = self.attach_call()
        self.assertEqual(image, "target/bundle/Torchsnap.dmg")
        self.assertEqual(mountpoint.parent, self.tmp)
        self.assertEqual(self.calls_starting("diskutil eject"), [f"diskutil eject {mountpoint}"])
        self.assertFalse(mountpoint.exists(), "the mount directory is removed")

    def test_the_dmg_is_signed_notarized_and_stapled(self):
        self.build()
        dmg = "target/bundle/Torchsnap.dmg"
        self.assertIn(f"build-dmg --app target/bundle/Torchsnap.app --out {dmg}", self.calls())
        [sign] = [c for c in self.calls_starting("codesign") if c.endswith(f" {dmg}") and "--verify" not in c]
        self.assertIn(f"--sign {IDENTITY} {dmg}", sign)
        self.assertIn("--timestamp", sign)
        [notarize] = [c for c in self.calls_starting("notarize ") if f" {dmg} " in c]
        self.assertTrue(notarize.startswith(f"notarize {dmg} --staple {dmg}"), notarize)
        # Signing after the notarization would replace the stapled image.
        self.assertLess(self.calls().index(sign), self.calls().index(notarize))
        self.assertEqual((self.dist / "Torchsnap.dmg").read_bytes(), (self.repo / dmg).read_bytes())

    def test_the_feed_gets_the_pubkey_file_and_the_minimum_macos(self):
        self.build()
        [call] = self.calls_starting("release-feed")
        self.assertIn("--pubkey-file packaging/updater/pubkey.txt", call)
        self.assertIn("--min-macos 11.0", call)
        self.assertIn("--signature target/release-dist/Torchsnap.app.tar.gz.sig", call)
        self.assertIn("--repo jakobwesthoff/torchsnap", call)

    def test_release_json_names_version_commit_and_checksum_of_the_staged_files(self):
        self.build()
        feed = subprocess.run(
            ["jq", "-r", ".version, .commit, .dmg_sha256", str(self.dist / "release.json")],
            capture_output=True, text=True, check=True,
        ).stdout.split()
        sha = subprocess.run(
            ["shasum", "-a", "256", str(self.dist / "Torchsnap.dmg")], capture_output=True, text=True, check=True
        ).stdout.split()[0]
        self.assertEqual(feed, [VERSION, scratch_git(self.repo, "rev-parse", "HEAD").strip(), sha])

    def test_a_prerelease_version_is_accepted(self):
        self.write_changelog(version="0.17.0-beta.1")
        (self.repo / "Cargo.lock").write_text(
            '[[package]]\nname = "torchsnap-app"\nversion = "0.17.0-beta.1"\n'
        )
        self.commit_and_push()
        result = self.build("0.17.0-beta.1", STUB_APP_VERSION="0.17.0-beta.1", STUB_BUNDLE_VERSION="0.17.0-beta.1")
        self.assertEqual(result.returncode, 0, result.stderr)


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class UpdateArchiveTest(ReleaseCase):
    """`update-archive` on its own, with its dependencies."""

    def make_archive(self, **env):
        self.assertEqual(self.run_plain("bundle", **env).returncode, 0)
        return self.run_plain("update-archive", **env)

    def test_the_archive_and_its_signature_are_left_in_the_bundle_directory(self):
        result = self.make_archive()
        self.assertEqual(result.returncode, 0, result.stderr)
        for name in ("Torchsnap.app.tar.gz", "Torchsnap.app.tar.gz.sig"):
            self.assertTrue((self.repo / "target/bundle" / name).is_file(), name)
        self.assertFalse(self.dist.exists(), "only release-build stages a release")

    def test_the_signer_is_built_before_the_notarization_and_the_credentials(self):
        self.make_archive()
        build = self.index_of("cargo build --release --quiet -p torchsnap-sign-update")
        self.assertLess(build, self.index_of("notarize "))
        self.assertLess(build, self.index_of("cargo run"))

    def test_a_failing_notarization_stops_before_the_archive(self):
        result = self.make_archive(STUB_NOTARIZE_APP_FAIL="1")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.calls_starting("cargo run"), [])


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BuildLinuxFilesTest(ReleaseCase):
    def test_the_linux_files_are_staged_with_the_macos_ones(self):
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stderr)
        for name in self.LINUX_FILES:
            self.assertEqual((self.dist / name).read_text(), self.LINUX_FILES[name], name)

    def test_the_feed_gets_the_signatures_and_the_receipt(self):
        self.build()
        [call] = self.calls_starting("release-feed")
        for arch in self.LINUX_ARCHES:
            self.assertIn(f"--linux-signature {arch}=target/release-dist/Torchsnap-{arch}.AppImage.sig", call)
        self.assertIn("--linux-receipt target/release-dist-linux/linux.json", call)
        feed = json.loads((self.dist / "release.json").read_text())
        self.assertEqual(feed["platforms"]["linux-aarch64"]["signature"], "LINUX-SIGNATURE")

    def container_calls(self):
        return self.calls_starting("linux-container")

    def test_fitting_staged_files_are_used_without_a_container_run(self):
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.container_calls(), [])
        self.assertIn("using the staged Linux files", result.stdout)

    def test_without_staged_files_the_container_builds_them_before_anything_else_builds(self):
        result = self.build(linux=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(self.container_calls()), 2)
        self.assertLess(self.index_of("linux-container"), self.index_of("fullcycle"))
        self.assertEqual((self.dist / "Torchsnap-aarch64.AppImage").read_text(), "built appimage aarch64")

    def test_the_built_files_end_up_in_the_feed(self):
        self.build(linux=False)
        feed = json.loads((self.dist / "release.json").read_text())
        self.assertEqual(feed["platforms"]["linux-x86_64"]["signature"], "BUILT-LINUX-SIGNATURE")

    def assert_rebuilt(self, result, reason):
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(reason, result.stdout)
        self.assertEqual(len(self.container_calls()), 2)

    def test_files_of_another_version_are_rebuilt(self):
        self.stage_linux("0.16.0")
        self.assert_rebuilt(self.run_recipe(BUILD), "are for 0.16.0")

    def test_files_of_another_commit_are_rebuilt(self):
        self.stage_linux()
        (self.repo / "later.txt").write_text("x")
        self.commit_and_push("later")
        self.assert_rebuilt(self.run_recipe(BUILD), "another commit")

    def test_a_changed_appimage_is_rebuilt(self):
        self.stage_linux()
        (self.repo / "target/release-dist-linux/Torchsnap-x86_64.AppImage").write_text("tampered")
        self.assert_rebuilt(self.run_recipe(BUILD), "changed since it was staged")

    def test_a_changed_tarball_is_rebuilt(self):
        self.stage_linux()
        (self.repo / "target/release-dist-linux/Torchsnap-x86_64.tar.gz").write_text("tampered")
        self.assert_rebuilt(self.run_recipe(BUILD), "changed since it was staged")

    def test_a_missing_appimage_signature_is_rebuilt(self):
        directory = self.stage_linux()
        (directory / "Torchsnap-x86_64.AppImage.sig").unlink()
        self.assert_rebuilt(self.run_recipe(BUILD), "AppImage.sig is missing")

    def test_a_failed_linux_build_stops_the_release_before_the_macos_build(self):
        result = self.build(linux=False, STUB_CONTAINER_FAIL="1")
        self.assert_build_fails(result, "")
        self.assertEqual(self.calls_starting("fullcycle"), [])


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BuildGadgetApiTest(ReleaseCase):
    """The released copy of the gadget API and the check against the last release."""

    def test_a_copy_equal_to_the_live_contract_passes_and_is_checked_once(self):
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stderr)
        [call] = self.calls_starting("cargo-api-check")
        self.assertNotIn("released=unset", call)

    def test_a_copy_that_differs_from_the_live_contract_fails_before_anything_builds(self):
        self.write_contract(schema='{"level": 2}')
        self.commit_and_push("a manifest schema the copy does not have")
        result = self.build()
        self.assert_build_fails(result, "run 'just api-snapshot' and commit it with the version bump")
        self.assertEqual(self.calls_starting("fullcycle"), [])
        self.assertEqual(self.calls_starting("cargo-api-check"), [])

    def test_a_file_only_the_copy_has_fails(self):
        (self.repo / "gadgets/released-api/wit/extra.wit").write_text("package x:y;\n")
        self.commit_and_push("a file only the copy has")
        self.assert_build_fails(self.build(), "differs from the live gadget API")

    def test_a_file_only_the_live_contract_has_fails(self):
        extra = self.repo / "gadgets/gadget-sdk/wit/extra.wit"
        extra.write_text("package x:y;\n")
        self.commit_and_push("a file only the live contract has")
        self.assert_build_fails(self.build(), "differs from the live gadget API")

    def test_the_list_and_the_readme_may_differ_from_anything(self):
        (self.repo / "gadgets/released-api/accepted-breaks.toml").write_text("# changed\n")
        (self.repo / "gadgets/released-api/README.md").write_text("changed\n")
        self.commit_and_push("the list and the README")
        self.assertEqual(self.build().returncode, 0)

    def test_the_check_runs_against_the_copy_of_the_previous_tag(self):
        scratch_git(self.repo, "tag", "v0.16.0")
        # A later commit changes the copy together with the live contract.
        self.write_contract(schema='{"level": 2}')
        self.snapshot()
        self.commit_and_push("a new manifest schema")
        self.assertEqual(self.build().returncode, 0)
        [call] = self.calls_starting("cargo-api-check")
        # The stub saw the tag's copy: its manifest schema is the old one.
        self.assertTrue(call.endswith(" schema={}"), call)

    def test_a_tag_without_a_copy_is_checked_against_the_copy_the_seed_commit_added(self):
        # The tag predates the copy, so the first commit that added the
        # list stands in; here the first commit of the repository did.
        self.write_contract(schema='{"level": 2}')
        self.snapshot()
        self.commit_and_push("the copy is overwritten together with a change")
        self.assertEqual(self.build().returncode, 0)
        [call] = self.calls_starting("cargo-api-check")
        self.assertTrue(call.endswith(" schema={}"), call)

    def test_a_failing_check_stops_the_build_before_anything_builds(self):
        result = self.build(STUB_API_CHECK_EXIT="1")
        self.assert_build_fails(result, "the gadget API breaks the copy of the first commit that held it")
        self.assertEqual(self.calls_starting("fullcycle"), [])

    def test_a_failing_check_names_the_tag_whose_copy_it_used(self):
        scratch_git(self.repo, "tag", "v0.16.0")
        result = self.build(STUB_API_CHECK_EXIT="1")
        self.assert_build_fails(result, "the gadget API breaks the copy of v0.16.0")

    def test_a_failed_gadget_api_step_leaves_no_temporary_directory(self):
        self.build(STUB_API_CHECK_EXIT="1")
        self.assertEqual(sorted(p.name for p in self.tmp.iterdir()), [])
        self.write_contract(schema='{"level": 2}')
        self.commit_and_push("a manifest schema the copy does not have")
        self.build()
        self.assertEqual(sorted(p.name for p in self.tmp.iterdir()), [])

    def test_a_tree_without_a_released_copy_skips_the_check_with_one_line(self):
        scratch_git(self.repo, "rm", "-q", "-r", "gadgets/released-api")
        self.commit_and_push("the copy is gone")
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stderr)
        skips = [line for line in result.stdout.splitlines() if "no gadgets/released-api in this tree" in line]
        self.assertEqual(len(skips), 1, result.stdout)
        self.assertEqual(self.calls_starting("cargo-api-check"), [])

    def test_a_copy_directory_without_its_list_of_breaks_is_not_skipped(self):
        scratch_git(self.repo, "rm", "-q", "gadgets/released-api/accepted-breaks.toml")
        self.commit_and_push("the list of accepted breaks is gone")
        result = self.build()
        self.assertNotIn("no gadgets/released-api in this tree", result.stdout)
        self.assertEqual(len(self.calls_starting("cargo-api-check")), 1)


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BuildRealArchiveTest(ReleaseCase):
    def downloads(self):
        return [c for c in self.calls_starting("curl") if "releases/download/" in c]

    def test_the_published_archive_is_downloaded_into_the_cache(self):
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stderr)
        [call] = self.downloads()
        self.assertIn(REAL_ARCHIVE_URL, call)
        target = pathlib.Path(call.split()[call.split().index("-o") + 1])
        self.assertEqual(target.parent, self.cache_archive.parent)
        self.assertNotEqual(target, self.cache_archive)
        self.assertEqual(self.cache_archive.read_text(), STUB_ARCHIVE_BYTES)

    def test_the_real_archive_tests_run_with_the_cached_archive(self):
        self.build()
        self.assertIn("cargo test -p torchsnap-updates real_0_16_0_archive -- --ignored", self.calls())
        [call] = self.calls_starting("cargo-test")
        self.assertTrue(call.startswith(f"cargo-test archive={self.cache_archive} "), call)

    def test_the_real_archive_tests_run_after_the_credential_check_and_before_the_build(self):
        self.build()
        self.assertLess(self.index_of("cargo-test"), self.index_of("fullcycle"))
        [call] = self.calls_starting("cargo-test")
        self.assertIn("api_key=unset", call)

    def test_a_missing_credential_file_fails_before_the_download(self):
        self.env_file.unlink()
        result = self.build()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.downloads(), [])
        self.assertEqual(self.calls_starting("cargo-test"), [])

    def test_a_cached_archive_is_not_downloaded_again(self):
        self.build()
        self.build()
        self.assertEqual(len(self.downloads()), 1)
        self.assertEqual(len(self.calls_starting("cargo-test")), 2)

    def test_a_corrupt_cached_archive_is_downloaded_again(self):
        self.cache_archive.parent.mkdir(parents=True)
        self.cache_archive.write_text("something else")
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(self.downloads()), 1)
        self.assertEqual(self.cache_archive.read_text(), STUB_ARCHIVE_BYTES)

    def test_the_cache_directory_can_be_moved(self):
        moved = self.scratch / "moved-cache"
        result = self.build(TORCHSNAP_RELEASE_CACHE=str(moved))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((moved / "real-archives/0.16.0/Torchsnap.app.tar.gz").is_file())
        self.assertFalse((self.home / ".cache").exists())

    def test_without_home_and_cache_variable_the_recipe_says_what_to_set(self):
        result = self.run_plain(REAL_RECIPE, HOME="")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("TORCHSNAP_RELEASE_CACHE", result.stderr)

    def test_a_failed_download_fails_the_build_before_it_starts(self):
        result = self.build(STUB_ARCHIVE_FAIL="1")
        self.assert_build_fails(result, REAL_ARCHIVE_URL)
        self.assertEqual(self.calls_starting("cargo-test"), [])
        self.assertEqual(self.calls_starting("fullcycle"), [])

    def test_a_download_with_another_checksum_fails_and_is_not_cached(self):
        result = self.build(STUB_ARCHIVE_BYTES="truncated")
        self.assert_build_fails(result, STUB_ARCHIVE_SHA256)
        self.assertEqual(self.calls_starting("cargo-test"), [])
        self.assertEqual(list(self.cache_archive.parent.iterdir()), [])

    def test_failing_real_archive_tests_fail_the_build(self):
        result = self.build(STUB_REAL_TESTS_EXIT="101")
        self.assert_build_fails(result, "error: test failed")
        self.assertEqual(self.calls_starting("fullcycle"), [])

    def test_a_filter_that_matches_no_test_fails(self):
        result = self.build(STUB_REAL_TESTS_PASSED="0")
        self.assert_build_fails(result, "expected 2")
        self.assertEqual(self.calls_starting("fullcycle"), [])

    def test_a_third_matching_test_fails_too(self):
        result = self.build(STUB_REAL_TESTS_PASSED="3")
        self.assert_build_fails(result, "expected 2")

    def test_the_recipe_leaves_nothing_in_the_temporary_directory(self):
        self.build()
        self.build(STUB_REAL_TESTS_EXIT="101")
        self.assertEqual([p.name for p in self.tmp.iterdir() if "torchsnap-dmg-mount" not in p.name], [])

    def test_the_recipe_runs_alone_without_git_state_or_credentials(self):
        self.env_file.unlink()
        (self.repo / "dirty").write_text("x")
        result = self.run_plain(REAL_RECIPE)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(self.calls_starting("cargo-test")), 1)


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BuildCredentialsTest(ReleaseCase):
    def test_the_build_and_the_tests_run_without_credentials(self):
        self.build()
        for step in ("fullcycle", "bundle"):
            [call] = self.calls_starting(f"{step} ")
            self.assertIn("api_key=unset", call)
        [fullcycle] = self.calls_starting("fullcycle")
        self.assertIn("password=unset", fullcycle)

    def test_signing_and_notarizing_run_with_credentials(self):
        self.build()
        # The signing identity reaches codesign, the notary key reaches the
        # tool that submits, and the build before them has neither.
        signings = [c for c in self.calls_starting("codesign") if "--force" in c]
        self.assertTrue(signings)
        self.assertTrue(all(f"--sign {IDENTITY}" in c for c in signings), signings)
        notarizations = self.calls_starting("notarize ")
        self.assertEqual(len(notarizations), 2, notarizations)
        self.assertTrue(all("api_key=KEYID" in c for c in notarizations), notarizations)

    def test_the_update_signer_gets_the_key_by_path_and_the_password_by_environment(self):
        self.build()
        [run] = [c for c in self.calls_starting("cargo run")]
        self.assertIn(f"--key-file {self.key_path}", run)
        self.assertIn("--pubkey-file packaging/updater/pubkey.txt", run)
        self.assertIn(f"--version {VERSION}", run)
        self.assertNotIn(PASSWORD, run)
        self.assertIn("password=set", self.calls_starting("cargo-run")[0])

    def test_no_secret_value_reaches_output_or_the_recorded_calls(self):
        result = self.build()
        everything = result.stdout + result.stderr + self.log.read_text()
        self.assertNotIn(PASSWORD, everything)
        self.assertNotIn(KEY_TEXT, everything)

    def test_the_sourced_file_does_not_leak_into_the_recipe_environment(self):
        # KEY_MARKER stands for any variable of the credential file: the
        # build steps run without it.
        self.build()
        for call in self.calls_starting("fullcycle") + self.calls_starting("bundle"):
            self.assertNotIn("leaked", call)

    def test_a_missing_credential_file_fails(self):
        self.env_file.unlink()
        self.assert_build_fails(self.build(), "APPLE_SIGNING_IDENTITY is set neither in the release file nor")

    def test_each_missing_variable_is_named(self):
        for var in (
            "APPLE_SIGNING_IDENTITY", "APPLE_API_ISSUER", "APPLE_API_KEY",
            "APPLE_API_KEY_PATH", "TORCHSNAP_UPDATER_KEY_PATH",
        ):
            with self.subTest(var=var):
                self.write_env_file(drop=(var,))
                self.assert_build_fails(self.build(), f"{var} is set neither in the release file nor")

    def test_a_missing_password_fails(self):
        self.write_env_file(drop=("TORCHSNAP_UPDATER_KEY_PASSWORD",))
        self.assert_build_fails(self.build(), "TORCHSNAP_UPDATER_KEY_PASSWORD is not set")

    def test_the_tauri_password_name_does_not_count(self):
        self.write_env_file(
            drop=("TORCHSNAP_UPDATER_KEY_PASSWORD",), TAURI_SIGNING_PRIVATE_KEY_PASSWORD=PASSWORD
        )
        self.assert_build_fails(self.build(), "TORCHSNAP_UPDATER_KEY_PASSWORD is not set")

    def test_ad_hoc_signing_is_refused(self):
        self.write_env_file(APPLE_SIGNING_IDENTITY="-")
        self.assert_build_fails(self.build(), "needs a Developer ID")

    def test_an_identity_missing_from_the_keychain_is_refused(self):
        self.write_env_file(APPLE_SIGNING_IDENTITY="Developer ID Application: Someone Else (XXXX)")
        self.assert_build_fails(self.build(), "is not in the keychain")

    def test_missing_key_files_are_refused(self):
        self.api_key_path.unlink()
        self.assert_build_fails(self.build(), "API key file")
        self.api_key_path.write_text("api")
        self.key_path.unlink()
        self.assert_build_fails(self.build(), "updater key")

    def test_a_failed_credential_check_runs_nothing_expensive(self):
        self.write_env_file(drop=("APPLE_API_KEY",))
        self.build()
        self.assertEqual(self.calls_starting("fullcycle"), [])


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BuildPreconditionsTest(ReleaseCase):
    def test_a_version_that_is_not_semver_fails(self):
        self.assert_build_fails(self.build("0.17"), "is not a semver version")

    def test_not_on_main_fails(self):
        scratch_git(self.repo, "checkout", "-b", "feature")
        self.assert_build_fails(self.build(), "not on main")

    def test_a_dirty_tree_fails(self):
        (self.repo / "untracked.txt").write_text("x")
        self.assert_build_fails(self.build(), "uncommitted or untracked")

    def test_a_main_that_differs_from_origin_fails(self):
        (self.repo / "more.txt").write_text("x")
        scratch_git(self.repo, "add", "-A")
        scratch_git(self.repo, "commit", "-m", "unpushed")
        self.assert_build_fails(self.build(), "main differs from origin/main")

    def test_an_existing_tag_fails(self):
        scratch_git(self.repo, "tag", f"v{VERSION}")
        self.assert_build_fails(self.build(), f"tag v{VERSION} already exists")

    def test_a_tag_only_on_the_remote_fails(self):
        scratch_git(self.repo, "tag", f"v{VERSION}")
        scratch_git(self.repo, "push", "origin", f"v{VERSION}")
        scratch_git(self.repo, "tag", "-d", f"v{VERSION}")
        self.assert_build_fails(self.build(), f"tag v{VERSION} already exists")

    def test_a_crate_version_other_than_the_requested_one_fails(self):
        self.assert_build_fails(self.build(STUB_APP_VERSION="0.16.0"), "has version '0.16.0'")

    def test_a_stale_lockfile_entry_fails(self):
        (self.repo / "Cargo.lock").write_text('[[package]]\nname = "torchsnap-app"\nversion = "0.16.0"\n')
        self.commit_and_push()
        self.assert_build_fails(self.build(), "Cargo.lock has version '0.16.0'")

    def test_a_changelog_section_of_another_day_fails(self):
        self.write_changelog(date="2020-01-01")
        self.commit_and_push()
        self.assert_build_fails(self.build(), "has no section")

    def test_a_missing_changelog_link_fails(self):
        self.write_changelog(link=False)
        self.commit_and_push()
        self.assert_build_fails(self.build(), "has no link definition")

    def test_a_failed_precondition_builds_nothing(self):
        self.build(STUB_APP_VERSION="0.16.0")
        self.assertEqual(self.calls_starting("fullcycle"), [])
        self.assertEqual(self.calls_starting("bundle"), [])


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BuildFeedCheckTest(ReleaseCase):
    def test_a_version_below_the_live_one_fails(self):
        self.assert_build_fails(self.build(STUB_FEED_VERSION="0.18.0"), "is not greater than 0.18.0")

    def test_the_live_version_itself_fails(self):
        self.assert_build_fails(self.build(STUB_FEED_VERSION=VERSION), "is not greater than")

    def test_numbers_compare_as_numbers_not_as_text(self):
        # 0.17.0 against 0.9.0 is greater numerically, smaller as text.
        self.assertEqual(self.build(STUB_FEED_VERSION="0.9.0").returncode, 0)

    def test_a_release_is_greater_than_its_own_prerelease(self):
        self.assertEqual(self.build(STUB_FEED_VERSION="0.17.0-beta.2").returncode, 0)

    def test_a_prerelease_is_smaller_than_its_release(self):
        self.write_changelog(version="0.17.0-beta.1")
        (self.repo / "Cargo.lock").write_text('[[package]]\nname = "torchsnap-app"\nversion = "0.17.0-beta.1"\n')
        self.commit_and_push()
        result = self.build("0.17.0-beta.1", STUB_APP_VERSION="0.17.0-beta.1", STUB_FEED_VERSION=VERSION)
        self.assert_build_fails(result, "is not greater than")

    def test_an_unreachable_feed_fails_by_default(self):
        self.assert_build_fails(self.build(STUB_FEED_VERSION=""), "could not fetch")

    def test_the_skip_variable_builds_without_the_feed(self):
        result = self.build(STUB_FEED_VERSION="", TORCHSNAP_RELEASE_SKIP_FEED_CHECK="1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("skipped the live feed check", result.stdout)

    def test_a_feed_without_a_version_fails(self):
        (self.stubs / "curl").write_text("#!/usr/bin/env bash\necho '{}'\n")
        self.assert_build_fails(self.build(), "has no version")


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BuildFailureTest(ReleaseCase):
    def test_a_failing_verify_update_stops_before_the_dmg(self):
        result = self.build(STUB_VERIFY_UPDATE_EXIT="1")
        self.assert_build_fails(result, "rejects its own update archive")
        self.assertEqual(self.calls_starting("build-dmg"), [])

    def test_a_failing_gatekeeper_check_fails(self):
        self.assert_build_fails(self.build(STUB_SPCTL_FAIL="1"), "does not accept")

    def test_a_missing_stapled_ticket_fails(self):
        self.assert_build_fails(self.build(STUB_STAPLE_FAIL="1"), "has no stapled ticket")

    def test_a_rejected_bundle_check_fails(self):
        self.assert_build_fails(self.build(STUB_VERIFY_BUNDLE_FAIL="1"), "recipe `signed-bundle` failed")

    def test_a_bundle_with_another_version_fails(self):
        self.assert_build_fails(self.build(STUB_BUNDLE_VERSION="0.16.0"), "reports version 0.16.0")

    def test_appledouble_entries_in_the_archive_fail(self):
        self.assert_build_fails(self.build(STUB_APPLEDOUBLE="1"), "AppleDouble")

    def test_a_failing_update_signer_fails(self):
        self.assert_build_fails(self.build(STUB_SIGN_FAIL="1"), "")

    def test_a_dmg_whose_app_fails_the_bundle_check_fails_and_is_detached(self):
        result = self.build(STUB_VERIFY_BUNDLE_FAIL_MOUNTED="1")
        self.assert_build_fails(result, "tools/verify-bundle rejects the app in")
        mountpoint, _ = self.attach_call()
        self.assertEqual(self.calls_starting("diskutil eject"), [f"diskutil eject {mountpoint}"])
        self.assertFalse(mountpoint.exists(), "the mount directory is removed")
        self.assertEqual(self.calls_starting("release-feed"), [])

    def test_a_dmg_whose_app_has_another_version_fails(self):
        self.assert_build_fails(self.build(STUB_MOUNTED_VERSION="0.16.0"), "reports version 0.16.0")

    def test_a_dmg_that_cannot_be_mounted_fails_without_detaching(self):
        self.assert_build_fails(self.build(STUB_ATTACH_FAIL="1"), "could not mount")
        mountpoint, _ = self.attach_call()
        self.assertEqual(self.calls_starting("diskutil eject"), [])
        self.assertFalse(mountpoint.exists(), "the mount directory is removed")

    def test_a_detach_that_stays_busy_is_retried_and_then_forced(self):
        write_executable(self.stubs / "sleep", "#!/usr/bin/env bash\necho \"sleep $*\" >> \"$STUB_LOG\"\n")
        result = self.build(STUB_DETACH_BUSY="1")
        self.assertEqual(result.returncode, 0, result.stderr)
        mountpoint, _ = self.attach_call()
        self.assertEqual(len(self.calls_starting("diskutil eject /")), 5, self.calls())
        self.assertEqual(self.calls_starting("diskutil eject force"), [f"diskutil eject force {mountpoint}"])
        self.assertFalse(mountpoint.exists(), "the mount directory is removed")

    def test_a_detach_that_cannot_be_forced_fails(self):
        write_executable(self.stubs / "sleep", "#!/usr/bin/env bash\n")
        self.assert_build_fails(self.build(STUB_DETACH_STUCK="1"), "could not detach")

    def test_a_failed_notarization_of_the_app_fails(self):
        self.assert_build_fails(self.build(STUB_NOTARIZE_APP_FAIL="1"), "")
        self.assertEqual(self.calls_starting("cargo run"), [])
        self.assertEqual(self.calls_starting("build-dmg"), [])

    def test_a_failed_notarization_of_the_dmg_fails(self):
        self.assert_build_fails(self.build(STUB_NOTARIZE_EXIT="1"), "")

    def test_a_build_that_changes_a_tracked_file_fails(self):
        self.assert_build_fails(self.build(STUB_DIRTY="1"), "the build changed tracked files")

    def test_a_stale_staging_directory_is_replaced(self):
        self.dist.mkdir(parents=True)
        (self.dist / "stale.txt").write_text("old")
        self.assertEqual(self.build().returncode, 0)
        self.assertFalse((self.dist / "stale.txt").exists())


# =========================================================
# release-check-version on the real tree
# =========================================================


def crate_version():
    text = (REPO / "crates/torchsnap-app/Cargo.toml").read_text()
    return re.search(r'(?m)^version = "([^"]+)"$', text).group(1)


class VersionCheckOnTheTreeTest(unittest.TestCase):
    """The recipe runs against this checkout with its real `cargo metadata`."""

    def check(self, version):
        if not shutil.which("just"):
            self.skipTest("needs just")
        return subprocess.run(
            ["just", CHECK_VERSION, version], cwd=REPO, capture_output=True, text=True,
        )

    def test_the_version_of_the_app_crate_passes(self):
        result = self.check(crate_version())
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_planted_mismatch_fails_and_names_the_carrier(self):
        result = self.check("99.0.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("crates/torchsnap-app/Cargo.toml has version", result.stderr)

    def test_the_lockfile_entry_of_the_app_crate_agrees_with_the_manifest(self):
        lock = (REPO / "Cargo.lock").read_text()
        match = re.search(r'name = "torchsnap-app"\nversion = "([^"]+)"', lock)
        self.assertEqual(match.group(1), crate_version())

    def test_the_plist_template_takes_the_version_from_the_bundle_tool(self):
        # No literal version lives in the template, so it cannot drift.
        plist = (REPO / "packaging/macos/Info.plist.in").read_text()
        for key in ("CFBundleShortVersionString", "CFBundleVersion"):
            self.assertRegex(plist, rf"<key>{key}</key>\s*<string>@VERSION@</string>")


# =========================================================
# release-publish
# =========================================================


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class PublishTest(ReleaseCase):
    def setUp(self):
        super().setUp()
        self.assertEqual(self.build().returncode, 0)
        self.log.write_text("")

    def publish(self, version=VERSION, **env):
        env.setdefault("STUB_FEED_VERSION", version)
        env.setdefault("TORCHSNAP_FEED_POLL_INTERVAL", "0")
        env.setdefault("TORCHSNAP_FEED_POLL_TIMEOUT", "0")
        return self.run_recipe(PUBLISH, version, **env)

    def test_the_staged_release_is_tagged_pushed_and_created(self):
        result = self.publish()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"v{VERSION}", scratch_git(self.origin, "tag"))
        [create] = self.calls_starting("gh release create")
        for asset in ("Torchsnap.dmg", "Torchsnap.app.tar.gz", "Torchsnap.app.tar.gz.sig", "release.json",
                      *self.LINUX_FILES):
            self.assertIn(f"target/release-dist/{asset}", create)
        self.assertIn("--latest", create)
        self.assertIn("--verify-tag", create)

    def test_the_notes_carry_the_changelog_section_and_the_checksum(self):
        self.publish()
        notes = (self.dist / "notes.md").read_text()
        self.assertTrue(notes.startswith("notes\n"))
        self.assertIn("SHA-256 of `Torchsnap.dmg`", notes)
        self.assertIn("SHA-256 of `Torchsnap-x86_64.AppImage`", notes)
        self.assertIn("SHA-256 of `Torchsnap-x86_64.tar.gz`", notes)
        self.assertIn("SHA-256 of `Torchsnap-aarch64.tar.gz`", notes)

    def test_the_website_deploy_starts_and_the_feed_is_polled_with_a_cache_buster(self):
        result = self.publish()
        self.assertTrue(any(c.startswith("gh workflow run deploy.yml") for c in self.calls()))
        polls = [c for c in self.calls_starting("curl") if "updates/latest.json?t=" in c]
        self.assertTrue(polls, self.calls())
        self.assertIn(f"serves v{VERSION}", result.stdout)

    def test_a_feed_that_never_updates_is_reported_and_does_not_fail_the_publish(self):
        result = self.publish(STUB_FEED_VERSION="0.16.0")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("still serves '0.16.0'", result.stdout)
        self.assertIn(f"Published https://github.com/jakobwesthoff/torchsnap/releases/tag/v{VERSION}", result.stdout)

    def test_nothing_staged_fails(self):
        shutil.rmtree(self.dist)
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("nothing staged", result.stderr)

    def test_another_version_than_the_staged_one_fails(self):
        result = self.publish("0.18.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("staged release is 0.17.0", result.stderr)
        self.assertEqual(self.calls_starting("gh release create"), [])

    def test_a_moved_head_fails(self):
        (self.repo / "later.txt").write_text("x")
        self.commit_and_push("later")
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("HEAD moved", result.stderr)
        self.assertEqual(scratch_git(self.origin, "tag").strip(), "")

    def test_a_changed_dmg_fails(self):
        (self.dist / "Torchsnap.dmg").write_text("tampered")
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("changed since release-build", result.stderr)

    def test_a_signature_that_does_not_match_the_feed_fails(self):
        (self.dist / "Torchsnap.app.tar.gz.sig").write_text("OTHER\n")
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not match release.json", result.stderr)

    def test_a_missing_archive_signature_fails(self):
        (self.dist / "Torchsnap.app.tar.gz.sig").unlink()
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("is missing", result.stderr)

    def test_a_changed_appimage_fails(self):
        (self.dist / "Torchsnap-x86_64.AppImage").write_text("tampered")
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("AppImage changed since release-build", result.stderr)
        self.assertEqual(self.calls_starting("gh release create"), [])

    def test_a_changed_tarball_fails(self):
        (self.dist / "Torchsnap-x86_64.tar.gz").write_text("tampered")
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("tar.gz changed since release-build", result.stderr)

    def test_an_appimage_signature_that_does_not_match_the_feed_fails(self):
        (self.dist / "Torchsnap-x86_64.AppImage.sig").write_text("OTHER\n")
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("AppImage.sig does not match release.json", result.stderr)

    def test_a_missing_linux_file_fails(self):
        (self.dist / "Torchsnap-x86_64.tar.gz").unlink()
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Torchsnap-x86_64.tar.gz is missing", result.stderr)

    def test_an_existing_tag_fails(self):
        scratch_git(self.repo, "tag", f"v{VERSION}")
        result = self.publish()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("already exists", result.stderr)

    def test_wrong_assets_on_the_release_fail(self):
        result = self.publish(STUB_ASSETS="Torchsnap.dmg")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("has assets 'Torchsnap.dmg'", result.stderr)

    def test_a_release_that_is_not_latest_fails(self):
        result = self.publish(STUB_LATEST_TAG="v0.16.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("latest release is v0.16.0", result.stderr)


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class PublishPrereleaseTest(ReleaseCase):
    def test_a_prerelease_is_not_latest_and_leaves_the_feed_and_the_website_alone(self):
        version = "0.17.0-beta.1"
        self.write_changelog(version=version)
        (self.repo / "Cargo.lock").write_text(f'[[package]]\nname = "torchsnap-app"\nversion = "{version}"\n')
        self.commit_and_push()
        built = self.build(version, STUB_APP_VERSION=version, STUB_BUNDLE_VERSION=version)
        self.assertEqual(built.returncode, 0, built.stderr)
        self.log.write_text("")
        result = self.run_recipe(PUBLISH, version)
        self.assertEqual(result.returncode, 0, result.stderr)
        [create] = self.calls_starting("gh release create")
        self.assertIn("--prerelease --latest=false", create)
        self.assertFalse(any("workflow run" in c for c in self.calls()))
        self.assertEqual(self.calls_starting("curl"), [])


# =========================================================
# The recipe text
# =========================================================


def recipe_body(name):
    """The shell body of a recipe, `{{ ... }}` replaced by a placeholder word."""
    text = RELEASE_JUST.read_text()
    match = re.search(rf"^{re.escape(name)}(?: [^:\n]*)?:[^\n]*\n((?:    [^\n]*\n|\n)+)", text, re.MULTILINE)
    assert match, name
    lines = [line[4:] if line.startswith("    ") else line for line in match.group(1).splitlines()]
    return re.sub(r"\{\{[^}]*\}\}", "placeholder", "\n".join(lines) + "\n")


class RecipeTextTest(unittest.TestCase):
    def test_the_pinned_archive_url_is_the_one_of_the_0_16_0_feed(self):
        feed = json.loads(REAL_ARCHIVE_FEED.read_text())
        self.assertEqual(feed["platforms"]["darwin-aarch64"]["url"], REAL_ARCHIVE_URL)
        self.assertRegex(RELEASE_JUST.read_text(), rf'(?m)^REAL_ARCHIVE_URL := "{re.escape(REAL_ARCHIVE_URL)}"$')

    def test_the_filter_selects_exactly_the_two_ignored_tests(self):
        filter_name = "real_0_16_0_archive"
        self.assertIn(f"{filter_name} -- --ignored", recipe_body(REAL_RECIPE))
        found = []
        for source in ("verify_tests.rs", "extract_tests.rs"):
            text = (REPO / "crates/torchsnap-updates/src" / source).read_text()
            found += re.findall(rf"#\[ignore[^\n]*\]\n\s*fn ({filter_name}\w*)\(", text)
        self.assertEqual(len(found), 2, found)

    def test_no_recipe_names_a_path_that_does_not_exist_in_the_tree(self):
        text = RELEASE_JUST.read_text()
        for path in sorted(set(re.findall(r"\b((?:tools|packaging|crates)/[A-Za-z0-9_./-]+)", text))):
            path = path.rstrip(".,")
            with self.subTest(path=path):
                self.assertTrue((REPO / path).exists(), f"just/release.just names {path}, which does not exist")

    def test_the_credential_file_is_never_read_out_loud(self):
        for name in (BUILD, PUBLISH, "update-archive", "release-check", "release-check-credentials",
                     "release-build-linux", "release-linux-files", "release-check-credentials-linux"):
            body = recipe_body(name)
            self.assertNotRegex(body, r"(cat|echo|printf)[^\n|]*\$\{?(env_file|TORCHSNAP_UPDATER_KEY_PATH|APPLE_API_KEY_PATH)")
            self.assertNotRegex(body, r"set -x|set -.*x\b")

    def test_the_rendered_scripts_pass_shellcheck(self):
        shellcheck = shutil.which("shellcheck")
        if not shellcheck:
            self.skipTest("needs shellcheck")
        for name in (BUILD, PUBLISH, REAL_RECIPE, "update-archive", "release-check",
                     "release-check-gadget-api", "release-check-credentials",
                     "release-build-linux", "release-linux-files", "release-check-credentials-linux"):
            with self.subTest(recipe=name):
                result = subprocess.run(
                    [shellcheck, "-s", "bash", "-"], input=recipe_body(name), capture_output=True, text=True
                )
                self.assertEqual(result.returncode, 0, result.stdout)


if __name__ == "__main__":
    unittest.main()
