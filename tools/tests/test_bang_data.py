# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the bang data recipes of just/assets.just. The recipes run in
# a scratch directory against a local HTTP server, so no test needs the
# network. The server answers with whatever the test sets.

import http.server
import json
import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import threading
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
BANG = {"t": "w", "s": "Wikipedia", "u": "https://en.wikipedia.org/wiki/{{{s}}}", "d": "en.wikipedia.org"}
GOOD = json.dumps([BANG])


class Server:
    """Answers every GET with `status` and `body`; counts the requests."""

    def __init__(self):
        self.status, self.body, self.requests = 200, GOOD, 0
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                outer.requests += 1
                data = outer.body.encode()
                self.send_response(outer.status)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def log_message(self, *args):
                pass

        self.httpd = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.httpd.server_port}/bang.js"
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def close(self):
        self.httpd.shutdown()
        self.httpd.server_close()


class BangDataTest(unittest.TestCase):
    def setUp(self):
        for tool in ("just", "curl", "jq"):
            if shutil.which(tool) is None:
                self.skipTest(f"{tool} is not installed")
        self.server = Server()
        self.addCleanup(self.server.close)
        self.work = pathlib.Path(tempfile.mkdtemp(prefix="bang-data-"))
        self.addCleanup(shutil.rmtree, self.work, ignore_errors=True)
        self.assets = self.work / "gadgets/bangs/assets"
        self.target = self.assets / "bang.json"

    def recipe(self, name):
        env = {**os.environ, "TORCHSNAP_BANG_URL": self.server.url}
        return subprocess.run(
            ["just", "--justfile", str(REPO / "Justfile"), "--working-directory", str(self.work), name],
            capture_output=True, text=True, env=env,
        )

    def keep_old_file(self):
        self.assets.mkdir(parents=True, exist_ok=True)
        self.target.write_text('[{"t":"old","s":"Old","u":"https://old.example/{{{s}}}","d":"old.example"}]')
        return self.target.read_text()

    def assert_refused(self, result, old):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(self.target.read_text() if self.target.exists() else None, old)
        self.assertEqual(sorted(p.name for p in self.assets.iterdir()) if self.assets.exists() else [],
                         ["bang.json"] if old else [], "no temporary file is left behind")


class AssetBangDataTest(BangDataTest):
    def test_a_list_of_bangs_replaces_the_file_and_the_count_is_in_bangs(self):
        self.keep_old_file()
        self.server.body = json.dumps([BANG, {**BANG, "t": "g"}])
        result = self.recipe("asset-bang-data")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(json.loads(self.target.read_text())), 2)
        self.assertIn("done (2 bangs)", result.stdout)

    def test_an_http_error_with_a_valid_body_fails(self):
        # The body is a valid list, so only curl's --fail can refuse it.
        old = self.keep_old_file()
        self.server.status = 404
        self.assert_refused(self.recipe("asset-bang-data"), old)

    def test_an_error_page_with_status_200_fails(self):
        old = self.keep_old_file()
        self.server.body = "<html>Access denied</html>"
        self.assert_refused(self.recipe("asset-bang-data"), old)

    def test_data_that_is_no_list_of_bangs_fails(self):
        for body in ("[]", "{}", "[1]", '[{"t": "w"}]', '[{"t": 1, "s": "a", "u": "b", "d": "c"}]'):
            with self.subTest(body=body):
                old = self.keep_old_file()
                self.server.body = body
                self.assert_refused(self.recipe("asset-bang-data"), old)

    def test_a_failed_first_download_leaves_no_file(self):
        self.server.status = 500
        self.assert_refused(self.recipe("asset-bang-data"), None)


class EnsureBangDataTest(BangDataTest):
    def test_an_existing_file_is_kept_without_a_request(self):
        old = self.keep_old_file()
        result = self.recipe("ensure-bang-data")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.target.read_text(), old)
        self.assertEqual(self.server.requests, 0)

    def test_a_missing_file_is_downloaded(self):
        result = self.recipe("ensure-bang-data")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(self.target.read_text()), [BANG])

    def test_an_empty_file_is_downloaded_again(self):
        self.assets.mkdir(parents=True, exist_ok=True)
        self.target.write_text("")
        self.assertEqual(self.recipe("ensure-bang-data").returncode, 0)
        self.assertEqual(json.loads(self.target.read_text()), [BANG])

    def test_a_failed_download_fails_the_recipe(self):
        self.server.status = 500
        self.assertNotEqual(self.recipe("ensure-bang-data").returncode, 0)


class BuildGadgetTest(unittest.TestCase):
    def test_building_the_bangs_gadget_ensures_its_data_first(self):
        source = (REPO / "just/gadgets.just").read_text()
        match = re.search(r'if \[ "\{\{ name \}\}" = "bangs" \]; then\n\s+just ensure-bang-data\n\s+fi', source)
        self.assertIsNotNone(match)
        self.assertLess(match.start(), source.index("cargo build --manifest-path"))


if __name__ == "__main__":
    unittest.main()
