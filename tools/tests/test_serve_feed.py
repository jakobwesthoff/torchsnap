# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/serve-feed. The tool has no `.py` suffix, so it is
# loaded by path.

import importlib.machinery
import importlib.util
import pathlib
import tempfile
import threading
import unittest
import urllib.error
import urllib.request

_path = pathlib.Path(__file__).resolve().parent.parent / "serve-feed"
_loader = importlib.machinery.SourceFileLoader("serve_feed", str(_path))
_spec = importlib.util.spec_from_loader("serve_feed", _loader)
serve_feed = importlib.util.module_from_spec(_spec)
_loader.exec_module(serve_feed)


class ServeFeedTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = pathlib.Path(self.tmp.name)
        (self.root / "feed").mkdir()
        (self.root / "feed" / "latest.json").write_text('{"version": "9.0.1"}')
        self.log = self.root / "requests.log"
        self.server = serve_feed.make_server(self.root / "feed", 0, self.log)
        self.addCleanup(self.server.server_close)
        thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(self.server.shutdown)
        self.base = f"http://127.0.0.1:{self.server.server_address[1]}"

    def test_serves_a_file_and_logs_the_request(self):
        with urllib.request.urlopen(f"{self.base}/latest.json") as response:
            self.assertEqual(response.read(), b'{"version": "9.0.1"}')
        self.assertEqual(self.log.read_text().splitlines(), ["GET /latest.json 200"])

    def test_logs_a_missing_file_with_its_status(self):
        with self.assertRaises(urllib.error.HTTPError) as caught:
            urllib.request.urlopen(f"{self.base}/nope")
        self.assertEqual(caught.exception.code, 404)
        self.assertEqual(self.log.read_text().splitlines(), ["GET /nope 404"])

    def test_listens_on_loopback_only(self):
        self.assertEqual(self.server.server_address[0], "127.0.0.1")

    def test_request_lines_are_the_only_log_content(self):
        for name in ("latest.json", "latest.json"):
            urllib.request.urlopen(f"{self.base}/{name}").read()
        self.assertEqual(len(serve_feed.requests_in(self.log)), 2)

    def test_requests_in_a_missing_log_is_empty(self):
        self.assertEqual(serve_feed.requests_in(self.root / "none.log"), [])


if __name__ == "__main__":
    unittest.main()
