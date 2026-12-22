# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/update-emojibase. A fake npm registry on 127.0.0.1
# serves the version metadata and the tarball, so no test reaches the
# network. Each test starts from a small copy of the repository's files
# that the tool edits.

import base64
import hashlib
import http.server
import io
import json
import pathlib
import subprocess
import sys
import tarfile
import tempfile
import threading
import unittest

TOOL = pathlib.Path(__file__).resolve().parent.parent / "update-emojibase"

LICENSE_TEXT = "MIT License\n\nCopyright (c) 2017-2019 Miles Johnson\n"

PACKAGE_FILES = {
    "package/en/data.json": b'[{"label": "new data"}]\n',
    "package/en/shortcodes/github.json": b'{"1F600": "grinning"}\n',
    "package/en/shortcodes/emojibase.json": b'{"1F600": "grin"}\n',
    "package/LICENSE": LICENSE_TEXT.encode(),
    "package/package.json": b"{}\n",
}

README = (
    "# Emojibase data\n\n"
    "They are copies, unchanged, of the npm package\n"
    "`emojibase-data` 18.0.0 (MIT, Miles Johnson, `LICENSE` here):\n"
)

NOTICES = (
    "gadgets/app-torchsnap-emoji-picker/src/emojibase/\n"
    "  The emoji data and shortcodes are copies of the npm package\n"
    "  emojibase-data 18.0.0 (https://github.com/milesj/emojibase).\n"
    "  Copyright (c) 2017-2019 Miles Johnson\n"
)

OLD_FILES = {
    "data.json": b"old data\n",
    "shortcodes/github.json": b"old github\n",
    "shortcodes/emojibase.json": b"old emojibase\n",
    "LICENSE": b"old licence\n",
}


def make_tarball(files):
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
        for name, content in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(content)
            archive.addfile(info, io.BytesIO(content))
    return buffer.getvalue()


def sha512_integrity(data):
    return "sha512-" + base64.b64encode(hashlib.sha512(data).digest()).decode()


class FakeRegistry:
    """Serves `/emojibase-data/<version>` metadata and the tarballs."""

    def __init__(self):
        self.versions = {}
        self.tarballs = {}
        self.requests = []
        registry = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                registry.requests.append(self.path)
                if self.path.startswith("/emojibase-data/-/"):
                    body = registry.tarballs.get(self.path)
                else:
                    version = self.path.rsplit("/", 1)[-1]
                    metadata = registry.versions.get(version)
                    body = None if metadata is None else json.dumps(metadata).encode()
                if body is None:
                    self.send_response(404)
                    self.end_headers()
                    return
                self.send_response(200)
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        self.server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def publish(self, version, files=None, license="MIT", integrity=None, tarball=None):
        tarball = tarball if tarball is not None else make_tarball(files or PACKAGE_FILES)
        path = f"/emojibase-data/-/emojibase-data-{version}.tgz"
        self.tarballs[path] = tarball
        dist = {"tarball": self.url + path, "shasum": "0" * 40}
        if integrity != "absent":
            dist["integrity"] = integrity or sha512_integrity(tarball)
        self.versions[version] = {"name": "emojibase-data", "version": version, "license": license, "dist": dist}

    def close(self):
        self.server.shutdown()
        self.server.server_close()


class UpdateEmojibaseTest(unittest.TestCase):
    def setUp(self):
        self.registry = FakeRegistry()
        self.addCleanup(self.registry.close)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = pathlib.Path(tmp.name)
        self.data = self.root / "gadgets/app-torchsnap-emoji-picker/src/emojibase"
        for name, content in OLD_FILES.items():
            path = self.data / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
        (self.data / "README.md").write_text(README)
        (self.root / "THIRD-PARTY-NOTICES").write_text(NOTICES)

    def run_tool(self, *args):
        return subprocess.run(
            [sys.executable, "-I", str(TOOL), "--root", str(self.root), "--registry", self.registry.url, *args],
            capture_output=True,
            text=True,
        )

    def assert_unchanged(self):
        for name, content in OLD_FILES.items():
            self.assertEqual((self.data / name).read_bytes(), content, name)
        self.assertEqual((self.data / "README.md").read_text(), README)
        self.assertEqual((self.root / "THIRD-PARTY-NOTICES").read_text(), NOTICES)

    def test_writes_the_three_data_files_and_the_licence(self):
        self.registry.publish("19.0.0")
        result = self.run_tool("19.0.0")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.data / "data.json").read_bytes(), PACKAGE_FILES["package/en/data.json"])
        self.assertEqual(
            (self.data / "shortcodes/github.json").read_bytes(),
            PACKAGE_FILES["package/en/shortcodes/github.json"],
        )
        self.assertEqual(
            (self.data / "shortcodes/emojibase.json").read_bytes(),
            PACKAGE_FILES["package/en/shortcodes/emojibase.json"],
        )
        self.assertEqual((self.data / "LICENSE").read_bytes(), PACKAGE_FILES["package/LICENSE"])

    def test_writes_only_the_files_the_picker_embeds(self):
        self.registry.publish("19.0.0")
        self.run_tool("19.0.0")
        written = sorted(p.relative_to(self.data).as_posix() for p in self.data.rglob("*") if p.is_file())
        self.assertEqual(
            written,
            ["LICENSE", "README.md", "data.json", "shortcodes/emojibase.json", "shortcodes/github.json"],
        )

    def test_updates_both_version_mentions(self):
        self.registry.publish("19.0.0")
        self.run_tool("19.0.0")
        self.assertEqual(
            (self.data / "README.md").read_text(),
            README.replace("18.0.0", "19.0.0"),
        )
        self.assertEqual(
            (self.root / "THIRD-PARTY-NOTICES").read_text(),
            NOTICES.replace("18.0.0", "19.0.0"),
        )

    def test_the_same_version_again_changes_nothing(self):
        self.registry.publish("18.0.0")
        self.assertEqual(self.run_tool("18.0.0").returncode, 0)
        before = {p: p.read_bytes() for p in self.data.rglob("*") if p.is_file()}
        self.assertEqual(self.run_tool("18.0.0").returncode, 0)
        after = {p: p.read_bytes() for p in self.data.rglob("*") if p.is_file()}
        self.assertEqual(before, after)

    def test_a_tarball_that_does_not_match_the_integrity_changes_nothing(self):
        self.registry.publish("19.0.0", integrity=sha512_integrity(b"something else"))
        result = self.run_tool("19.0.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("integrity", result.stderr)
        self.assert_unchanged()

    def test_metadata_without_a_sha512_integrity_is_refused(self):
        self.registry.publish("19.0.0", integrity="absent")
        result = self.run_tool("19.0.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("sha512", result.stderr)
        self.assert_unchanged()

    def test_a_version_under_another_licence_is_refused(self):
        self.registry.publish("19.0.0", license="GPL-3.0-only")
        result = self.run_tool("19.0.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("GPL-3.0-only", result.stderr)
        self.assert_unchanged()

    def test_an_unknown_version_is_refused(self):
        result = self.run_tool("19.0.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("19.0.0", result.stderr)
        self.assert_unchanged()

    def test_a_tarball_without_one_of_the_files_changes_nothing(self):
        files = {k: v for k, v in PACKAGE_FILES.items() if k != "package/en/shortcodes/github.json"}
        self.registry.publish("19.0.0", files=files)
        result = self.run_tool("19.0.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("en/shortcodes/github.json", result.stderr)
        self.assert_unchanged()

    def test_a_missing_version_mention_changes_nothing(self):
        self.registry.publish("19.0.0")
        (self.root / "THIRD-PARTY-NOTICES").write_text("no mention here\n")
        result = self.run_tool("19.0.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("THIRD-PARTY-NOTICES", result.stderr)
        for name, content in OLD_FILES.items():
            self.assertEqual((self.data / name).read_bytes(), content, name)
        self.assertEqual((self.data / "README.md").read_text(), README)

    def test_a_malformed_version_is_refused_before_any_request(self):
        for version in ["latest", "19", "../19.0.0", "19.0.0/x"]:
            result = self.run_tool(version)
            self.assertNotEqual(result.returncode, 0, version)
        self.assertEqual(self.registry.requests, [])
        self.assert_unchanged()

    def test_a_licence_file_that_is_not_mit_is_refused(self):
        files = dict(PACKAGE_FILES)
        files["package/LICENSE"] = b"Some other licence\n"
        self.registry.publish("19.0.0", files=files)
        result = self.run_tool("19.0.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("LICENSE", result.stderr)
        self.assert_unchanged()


if __name__ == "__main__":
    unittest.main()
