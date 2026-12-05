# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for the parts of tools/update-rehearsal that need no app: the
# socket location, the feed edits of each variant, the control client
# and the phase polling. The tool has no `.py` suffix, so it is loaded
# by path. The full rehearsal itself is `just rehearse-update`.

import importlib.machinery
import importlib.util
import json
import pathlib
import socket
import socketserver
import tempfile
import threading
import unittest

_path = pathlib.Path(__file__).resolve().parent.parent / "update-rehearsal"
_loader = importlib.machinery.SourceFileLoader("update_rehearsal", str(_path))
_spec = importlib.util.spec_from_loader("update_rehearsal", _loader)
rehearsal = importlib.util.module_from_spec(_spec)
_loader.exec_module(rehearsal)

FEED = {
    "version": "9.0.1",
    "platforms": {
        "darwin-aarch64": {
            "url": "https://github.com/o/r/releases/download/v9.0.1/Torchsnap.app.tar.gz",
            "signature": "c2ln",
        }
    },
}


class SocketLocationTest(unittest.TestCase):
    def test_fnv1a_matches_the_published_vectors(self):
        # Vectors of the FNV-1a 32 bit reference: the app hashes the
        # profile path with the same function.
        self.assertEqual(rehearsal.short_hash(b""), 0x811C9DC5)
        self.assertEqual(rehearsal.short_hash(b"a"), 0xE40C292C)
        self.assertEqual(rehearsal.short_hash(b"foobar"), 0xBF9CF968)

    def test_the_control_socket_is_in_the_short_directory_of_the_profile(self):
        socket_path = rehearsal.control_socket("/tmp/ts-rehearsal.abc/profile", 501)
        self.assertEqual(
            socket_path,
            f"/tmp/torchsnap-501-{rehearsal.short_hash(b'/tmp/ts-rehearsal.abc/profile'):08x}/control.sock",
        )


class ScratchPathTest(unittest.TestCase):
    def test_a_scratch_directory_that_fits_passes(self):
        rehearsal.check_scratch_path("/tmp/ts-rehearsal.AbCdEf")

    def test_a_long_scratch_directory_is_refused_with_the_reason(self):
        with self.assertRaises(rehearsal.RehearsalError) as caught:
            rehearsal.check_scratch_path("/tmp/" + "x" * 100)
        self.assertIn("socket", str(caught.exception))


class FeedEditTest(unittest.TestCase):
    def edit(self, variant):
        return rehearsal.edit_feed(json.loads(json.dumps(FEED)), 4242, variant)

    def test_the_default_points_the_archive_at_the_local_server(self):
        feed = self.edit(None)
        target = feed["platforms"]["darwin-aarch64"]
        self.assertEqual(target["url"], "http://127.0.0.1:4242/Torchsnap.app.tar.gz")
        self.assertEqual(target["signature"], "c2ln")
        self.assertEqual(feed["version"], "9.0.1")
        self.assertNotIn("min_macos", feed)

    def test_old_os_asks_for_a_macos_no_mac_has(self):
        self.assertEqual(self.edit("old-os")["min_macos"], "99.0")

    def test_wrong_version_keeps_the_feed_version_apart_from_the_signed_one(self):
        # The archive is signed as 9.0.2; the feed announces 9.0.1.
        self.assertEqual(self.edit("wrong-version")["version"], "9.0.1")

    def test_an_unknown_variant_is_refused(self):
        with self.assertRaises(rehearsal.RehearsalError):
            self.edit("nonsense")


class VariantTest(unittest.TestCase):
    def test_the_signed_version_is_the_feed_version_except_for_wrong_version(self):
        self.assertEqual(rehearsal.signed_version(None), "9.0.1")
        self.assertEqual(rehearsal.signed_version("bad-signature"), "9.0.1")
        self.assertEqual(rehearsal.signed_version("wrong-version"), "9.0.2")

    def test_the_default_expects_the_update_to_install(self):
        self.assertTrue(rehearsal.expects_install(None))
        for variant in ("bad-signature", "wrong-version", "old-os"):
            self.assertFalse(rehearsal.expects_install(variant))


class OpenCommandTest(unittest.TestCase):
    def test_each_variable_travels_as_its_own_env_option(self):
        command = rehearsal.open_command("/s/Torchsnap.app", {"A": "1", "B": "x y"})
        self.assertEqual(
            command,
            ["/usr/bin/open", "-n", "/s/Torchsnap.app", "--env", "A=1", "--env", "B=x y"],
        )


class FakeControl(socketserver.StreamRequestHandler):
    def handle(self):
        for line in self.rfile:
            request = json.loads(line)
            reply = self.server.answer(request)
            self.wfile.write(json.dumps(reply).encode() + b"\n")


class ControlClientTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(dir="/tmp", prefix="ts-t.")
        self.addCleanup(self.tmp.cleanup)
        self.path = f"{self.tmp.name}/c.sock"
        self.server = socketserver.ThreadingUnixStreamServer(self.path, FakeControl)
        self.server.answer = lambda r: {"jsonrpc": "2.0", "id": r["id"], "result": {"echo": r["method"]}}
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)

    def test_a_call_returns_the_result(self):
        self.assertEqual(rehearsal.control_call(self.path, "info"), {"echo": "info"})

    def test_an_error_reply_raises_with_its_message(self):
        self.server.answer = lambda r: {"jsonrpc": "2.0", "id": r["id"], "error": {"code": -1, "message": "not ready"}}
        with self.assertRaises(rehearsal.RehearsalError) as caught:
            rehearsal.control_call(self.path, "status")
        self.assertIn("not ready", str(caught.exception))

    def test_a_missing_socket_raises_a_rehearsal_error(self):
        with self.assertRaises(rehearsal.RehearsalError):
            rehearsal.control_call(f"{self.tmp.name}/none.sock", "info")


class WaitForTest(unittest.TestCase):
    def clock(self):
        now = [0.0]
        return (lambda: now[0]), (lambda seconds: now.__setitem__(0, now[0] + seconds))

    def test_returns_the_first_value_that_satisfies_the_condition(self):
        answers = iter([{"state": "checking"}, {"state": "checking"}, {"state": "available"}])
        now, sleep = self.clock()
        found = rehearsal.wait_for(
            lambda: next(answers), lambda p: p["state"] == "available", 10, now=now, sleep=sleep
        )
        self.assertEqual(found, {"state": "available"})

    def test_times_out_with_the_last_value_in_the_message(self):
        now, sleep = self.clock()
        with self.assertRaises(rehearsal.RehearsalError) as caught:
            rehearsal.wait_for(
                lambda: {"state": "checking"}, lambda p: False, 3, what="an offer", now=now, sleep=sleep
            )
        self.assertIn("an offer", str(caught.exception))
        self.assertIn("checking", str(caught.exception))

    def test_a_poll_that_raises_counts_as_not_yet(self):
        calls = []

        def poll():
            calls.append(1)
            if len(calls) < 3:
                raise rehearsal.RehearsalError("socket not there yet")
            return {"ok": True}

        now, sleep = self.clock()
        self.assertEqual(rehearsal.wait_for(poll, lambda v: v["ok"], 10, now=now, sleep=sleep), {"ok": True})


if __name__ == "__main__":
    unittest.main()
