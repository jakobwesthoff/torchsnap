# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/release-feed. The tool has no `.py` suffix, so it is
# loaded by path.

import base64
import contextlib
import importlib.machinery
import importlib.util
import io
import json
import pathlib
import tempfile
import unittest

_path = pathlib.Path(__file__).resolve().parent.parent / "release-feed"
_loader = importlib.machinery.SourceFileLoader("release_feed", str(_path))
_spec = importlib.util.spec_from_loader("release_feed", _loader)
release_feed = importlib.util.module_from_spec(_spec)
_loader.exec_module(release_feed)

CHANGELOG = """# Changelog

Intro text.

## [Unreleased]

### Added

- Something not released yet.

## [0.12.0] - 2026-10-02

### Added

- Updates.

  With a second paragraph.

## [0.12.0-beta.1] - 2026-09-30

### Added

- Beta only.

## [0.11.1] - 2026-09-24

### Fixed

- A costume.

[0.12.0]: https://example.org/v0.12.0
[0.11.1]: https://example.org/v0.11.1
"""


def minisign_text(key_id, comment=None):
    """Base64 of a minisign-shaped text file with the given 8-byte key id."""
    lines = ["untrusted comment: test", base64.b64encode(b"Ed" + key_id + b"\0" * 32).decode()]
    if comment is not None:
        lines += [f"trusted comment: {comment}", base64.b64encode(b"\0" * 64).decode()]
    return base64.b64encode("\n".join(lines).encode()).decode()


KEY = b"\x01" * 8
PUBKEY = minisign_text(KEY)


def signature(version, key=KEY):
    return minisign_text(key, f"timestamp:1\tfile:Torchsnap.app.tar.gz\tversion:{version}")


FIXTURES = pathlib.Path(__file__).resolve().parent / "fixtures"


class ChangelogSections(unittest.TestCase):
    def test_dated_sections_newest_first_without_unreleased(self):
        versions = [v for v, _, _ in release_feed.changelog_sections(CHANGELOG)]
        self.assertEqual(versions, ["0.12.0", "0.12.0-beta.1", "0.11.1"])

    def test_notes_keep_inner_blank_lines_and_drop_outer_ones(self):
        notes = dict((v, n) for v, _, n in release_feed.changelog_sections(CHANGELOG))
        self.assertEqual(notes["0.12.0"], "### Added\n\n- Updates.\n\n  With a second paragraph.")

    def test_last_section_stops_at_link_definitions(self):
        notes = dict((v, n) for v, _, n in release_feed.changelog_sections(CHANGELOG))
        self.assertEqual(notes["0.11.1"], "### Fixed\n\n- A costume.")


class BuildFeed(unittest.TestCase):
    def feed(self, version="0.12.0"):
        return release_feed.build_feed(
            CHANGELOG, version, "2026-10-02T14:03:00Z", "abc123", "f00d", signature(version) + "\n", "owner/repo"
        )

    def test_plugin_fields(self):
        feed = self.feed()
        self.assertEqual(feed["version"], "0.12.0")
        self.assertEqual(feed["pub_date"], "2026-10-02T14:03:00Z")
        self.assertTrue(feed["notes"].startswith("### Added"))

    def test_archive_url_is_pinned_to_the_version(self):
        platform = self.feed()["platforms"]["darwin-aarch64"]
        self.assertEqual(
            platform["url"],
            "https://github.com/owner/repo/releases/download/v0.12.0/Torchsnap.app.tar.gz",
        )
        self.assertEqual(platform["signature"], signature("0.12.0"))

    def test_releases_leave_out_prereleases(self):
        releases = [r["version"] for r in self.feed()["releases"]]
        self.assertEqual(releases, ["0.12.0", "0.11.1"])

    def test_receipt_fields(self):
        feed = self.feed()
        self.assertEqual((feed["commit"], feed["dmg_sha256"]), ("abc123", "f00d"))

    def test_missing_section_is_an_error(self):
        with self.assertRaisesRegex(release_feed.FeedError, "no dated section for 0.13.0"):
            self.feed("0.13.0")

    def test_version_must_be_semver(self):
        with self.assertRaisesRegex(release_feed.FeedError, "not a semver"):
            self.feed("v0.12")


class CheckSignature(unittest.TestCase):
    def test_matching_key_and_version_pass(self):
        release_feed.check_signature(signature("0.12.0"), PUBKEY, "0.12.0")

    def test_other_version_fails(self):
        with self.assertRaisesRegex(release_feed.FeedError, "version:0.12.0"):
            release_feed.check_signature(signature("0.11.1"), PUBKEY, "0.12.0")

    def test_version_prefix_does_not_count(self):
        with self.assertRaisesRegex(release_feed.FeedError, "version:0.12.0"):
            release_feed.check_signature(signature("0.12.0-beta.1"), PUBKEY, "0.12.0")

    def test_signature_without_version_fails(self):
        unversioned = minisign_text(KEY, "timestamp:1\tfile:Torchsnap.app.tar.gz")
        with self.assertRaisesRegex(release_feed.FeedError, "version:0.12.0"):
            release_feed.check_signature(unversioned, PUBKEY, "0.12.0")

    def test_other_key_fails(self):
        with self.assertRaisesRegex(release_feed.FeedError, "another key"):
            release_feed.check_signature(signature("0.12.0", key=b"\x02" * 8), PUBKEY, "0.12.0")


class MinMacos(unittest.TestCase):
    def feed(self, **kwargs):
        return release_feed.build_feed(
            CHANGELOG,
            "0.12.0",
            "2026-10-02T14:03:00Z",
            "abc123",
            "f00d",
            signature("0.12.0"),
            "owner/repo",
            **kwargs,
        )

    def test_the_feed_carries_min_macos_at_the_top_level(self):
        self.assertEqual(self.feed(min_macos="14.0")["min_macos"], "14.0")

    def test_no_release_entry_carries_min_macos(self):
        for release in self.feed(min_macos="14.0")["releases"]:
            self.assertNotIn("min_macos", release)

    def test_the_platform_entry_does_not_carry_it_either(self):
        self.assertNotIn("min_macos", self.feed(min_macos="14.0")["platforms"]["darwin-aarch64"])

    def test_without_the_value_the_field_is_left_out(self):
        self.assertNotIn("min_macos", self.feed())

    def test_dotted_numeric_values_pass(self):
        for value in ["11", "11.0", "14.2.1"]:
            self.assertEqual(self.feed(min_macos=value)["min_macos"], value)

    def test_anything_else_is_an_error(self):
        for value in ["", "sonoma", "14.", ".14", "14.0.0.1", "14.0-beta", "v14"]:
            with self.assertRaisesRegex(release_feed.FeedError, "not a dotted"):
                self.feed(min_macos=value)


class GoldenFeed(unittest.TestCase):
    """The feed for fixed inputs equals `fixtures/release.json`.

    The Rust feed parser of the launcher parses the same file in its own
    tests, so a change to the feed shape fails on both sides.
    """

    def generated(self):
        return release_feed.build_feed(
            CHANGELOG,
            "0.12.0",
            "2026-10-02T14:03:00Z",
            "0123456789abcdef0123456789abcdef01234567",
            "d" * 64,
            signature("0.12.0"),
            "jakobwesthoff/torchsnap",
            min_macos="14.0",
        )

    def test_matches_the_golden_file(self):
        golden = json.loads((FIXTURES / "release.json").read_text(encoding="utf-8"))
        self.assertEqual(self.generated(), golden)

    def test_serialisation_matches_byte_for_byte(self):
        text = json.dumps(self.generated(), indent=2, ensure_ascii=False) + "\n"
        self.assertEqual(text, (FIXTURES / "release.json").read_text(encoding="utf-8"))


class CommandLine(unittest.TestCase):
    def run_tool(self, extra):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            (tmp / "CHANGELOG.md").write_text(CHANGELOG, encoding="utf-8")
            (tmp / "a.sig").write_text(signature("0.12.0"), encoding="utf-8")
            (tmp / "pubkey.txt").write_text(PUBKEY + "\n", encoding="utf-8")
            argv = [
                "--changelog", str(tmp / "CHANGELOG.md"),
                "--version", "0.12.0",
                "--pub-date", "2026-10-02T14:03:00Z",
                "--commit", "abc",
                "--dmg-sha256", "f00d",
                "--signature", str(tmp / "a.sig"),
                "--repo", "owner/repo",
            ]  # fmt: skip
            argv += [a.replace("{tmp}", str(tmp)) for a in extra]
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                try:
                    code = release_feed.main(argv)
                except SystemExit as exit_:
                    code = exit_.code
            return code, out.getvalue(), err.getvalue()

    def test_pubkey_file_is_read_and_min_macos_lands_in_the_feed(self):
        code, out, _ = self.run_tool(["--pubkey-file", "{tmp}/pubkey.txt", "--min-macos", "14.0"])
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(out)["min_macos"], "14.0")

    def test_inline_pubkey_still_works(self):
        code, _, _ = self.run_tool(["--pubkey", PUBKEY])
        self.assertEqual(code, 0)

    def test_a_pubkey_from_another_key_is_refused_through_the_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            other = pathlib.Path(tmp) / "other.txt"
            other.write_text(minisign_text(b"\x02" * 8), encoding="utf-8")
            code, out, err = self.run_tool(["--pubkey-file", str(other)])
        self.assertEqual(code, 1)
        self.assertEqual(out, "")
        self.assertIn("another key", err)

    def test_one_of_the_two_pubkey_flags_is_required(self):
        code, _, _ = self.run_tool([])
        self.assertEqual(code, 2)

    def test_both_pubkey_flags_together_are_refused(self):
        code, _, _ = self.run_tool(["--pubkey", PUBKEY, "--pubkey-file", "{tmp}/pubkey.txt"])
        self.assertEqual(code, 2)

    def test_a_bad_min_macos_is_a_feed_error(self):
        code, out, err = self.run_tool(["--pubkey", PUBKEY, "--min-macos", "sonoma"])
        self.assertEqual((code, out), (1, ""))
        self.assertIn("not a dotted", err)

    def test_a_missing_pubkey_file_is_a_feed_error(self):
        code, _, err = self.run_tool(["--pubkey-file", "{tmp}/absent.txt"])
        self.assertEqual(code, 1)
        self.assertIn("absent.txt", err)


class LinuxPlatform(unittest.TestCase):
    LINUX = {
        "signatures": {"x86_64": signature("0.12.0") + "\n", "aarch64": signature("0.12.0") + "\n"},
        "sha256": {"Torchsnap-x86_64.AppImage": "a" * 64, "Torchsnap-aarch64.tar.gz": "b" * 64},
    }

    def feed(self, linux=LINUX):
        return release_feed.build_feed(
            CHANGELOG, "0.12.0", "2026-10-02T14:03:00Z", "abc123", "f00d", signature("0.12.0"),
            "owner/repo", linux=linux,
        )

    def test_each_linux_entry_names_the_appimage_of_its_architecture(self):
        for arch in ("x86_64", "aarch64"):
            entry = self.feed()["platforms"][f"linux-{arch}"]
            self.assertEqual(
                entry["url"],
                f"https://github.com/owner/repo/releases/download/v0.12.0/Torchsnap-{arch}.AppImage",
            )
            self.assertEqual(entry["signature"], signature("0.12.0"))

    def test_the_macos_entry_stays(self):
        self.assertEqual(
            set(self.feed()["platforms"]), {"darwin-aarch64", "linux-x86_64", "linux-aarch64"}
        )

    def test_the_feed_holds_the_checksums_of_the_receipt(self):
        self.assertEqual(self.feed()["linux_sha256"], self.LINUX["sha256"])

    def test_without_linux_files_the_feed_has_no_linux_entry(self):
        feed = self.feed(linux=None)
        self.assertEqual(set(feed["platforms"]), {"darwin-aarch64"})
        self.assertNotIn("linux_sha256", feed)


class LinuxCommandLine(unittest.TestCase):
    """The command line of `CommandLine` with the Linux flags."""

    run_tool = CommandLine.run_tool

    def run_linux(self, signature_text, extra=(), arch="aarch64", receipt=True):
        with tempfile.TemporaryDirectory() as tmp:
            sig = pathlib.Path(tmp) / "appimage.sig"
            sig.write_text(signature_text, encoding="utf-8")
            linux_json = pathlib.Path(tmp) / "linux.json"
            linux_json.write_text(json.dumps({"sha256": {"Torchsnap-aarch64.AppImage": "a" * 64}}))
            flags = ["--linux-signature", f"{arch}={sig}"]
            if receipt:
                flags += ["--linux-receipt", str(linux_json)]
            return self.run_tool(["--pubkey", PUBKEY, *flags, *extra])

    def test_the_linux_flags_add_the_entry_and_the_checksums(self):
        code, out, _ = self.run_linux(signature("0.12.0"))
        self.assertEqual(code, 0)
        feed = json.loads(out)
        self.assertIn("linux-aarch64", feed["platforms"])
        self.assertEqual(feed["linux_sha256"], {"Torchsnap-aarch64.AppImage": "a" * 64})

    def test_a_signature_without_the_receipt_is_refused(self):
        code, out, _ = self.run_linux(signature("0.12.0"), receipt=False)
        self.assertEqual((code, out), (2, ""))

    def test_a_signature_for_an_unknown_architecture_is_refused(self):
        code, out, _ = self.run_linux(signature("0.12.0"), arch="riscv64")
        self.assertEqual((code, out), (2, ""))

    def test_a_linux_signature_for_another_version_is_refused(self):
        code, out, err = self.run_linux(signature("0.11.1"))
        self.assertEqual((code, out), (1, ""))
        self.assertIn("version:0.12.0", err)

    def test_a_linux_signature_from_another_key_is_refused(self):
        code, out, err = self.run_linux(signature("0.12.0", key=b"\x02" * 8))
        self.assertEqual((code, out), (1, ""))
        self.assertIn("another key", err)

    def test_a_receipt_without_a_signature_is_refused(self):
        code, _, _ = self.run_tool(["--pubkey", PUBKEY, "--linux-receipt", "{tmp}/pubkey.txt"])
        self.assertEqual(code, 2)


if __name__ == "__main__":
    unittest.main()
