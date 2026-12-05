# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/bench-speed. The script talks to a fake control
# server on a unix socket, so no Torchsnap build has to run.

import importlib.machinery
import importlib.util
import json
import os
import pathlib
import socketserver
import tempfile
import threading
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent.parent / "bench-speed"
loader = importlib.machinery.SourceFileLoader("bench_speed", str(SCRIPT))
spec = importlib.util.spec_from_loader("bench_speed", loader)
bench = importlib.util.module_from_spec(spec)
loader.exec_module(bench)


class FakeLauncher:
    """Answers control requests like an app whose launcher reacts at once."""

    def __init__(self):
        self.visible = False
        self.query = ""
        self.calls = []

    def handle(self, method, params):
        self.calls.append(method)
        if method == "show":
            self.visible = True
            return {"ok": True}
        if method == "dismiss":
            self.visible = False
            self.query = ""
            return {"ok": True}
        if method == "query":
            self.query = params["text"]
            return {"ok": True}
        if method == "snapshot":
            return {
                "query": self.query,
                "searching": False,
                "results": [{"id": "a"}] if self.query else [],
                "contentVisible": self.visible,
                "inputFocused": self.visible,
            }
        return {}


class BenchSpeedScenarioTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.path = os.path.join(self._tmp.name, "control.sock")
        launcher = self.launcher = FakeLauncher()

        class Handler(socketserver.StreamRequestHandler):
            def handle(self):
                request = json.loads(self.rfile.readline())
                result = launcher.handle(request["method"], request.get("params"))
                reply = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                self.wfile.write(json.dumps(reply).encode() + b"\n")

        self.server = socketserver.ThreadingUnixStreamServer(self.path, Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self._tmp.cleanup()

    def test_scenario_records_one_value_per_repetition_and_query(self):
        control = bench.Control(self.path)
        results = bench.run_scenario(control, 3, ["Safari", "term"], 1, 0)
        self.assertEqual(set(results), {"show_ack", "show_ready", "query:Safari", "query:term"})
        for values in results.values():
            self.assertEqual(len(values), 3)
            self.assertTrue(all(v is not None and v >= 0 for v in values))

    def test_query_without_results_is_recorded_as_failed(self):
        bench.POLL_TIMEOUT_S, saved = 0.2, bench.POLL_TIMEOUT_S
        self.addCleanup(setattr, bench, "POLL_TIMEOUT_S", saved)
        self.launcher.handle = lambda method, params: (
            {"query": "x", "searching": False, "results": [], "contentVisible": True, "inputFocused": True}
            if method == "snapshot" else {"ok": True}
        )
        control = bench.Control(self.path)
        self.assertIsNone(bench.measure_query(control, "x"))

    def test_control_error_response_raises(self):
        class Broken(socketserver.StreamRequestHandler):
            def handle(self):
                self.rfile.readline()
                self.wfile.write(b'{"jsonrpc":"2.0","id":1,"error":{"code":-1,"message":"nope"}}\n')

        path = os.path.join(self._tmp.name, "broken.sock")
        server = socketserver.ThreadingUnixStreamServer(path, Broken)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        with self.assertRaises(bench.ControlError):
            bench.Control(path).call("show")


class BenchSpeedStatisticsTest(unittest.TestCase):
    def test_summary_uses_nearest_rank_for_p90(self):
        values = list(range(1, 11))
        summary = bench.summarize(values)
        self.assertEqual(summary["min"], 1)
        self.assertEqual(summary["median"], 5.5)
        self.assertEqual(summary["p90"], 9)
        self.assertEqual(summary["max"], 10)

    def test_summary_skips_failed_values_and_counts_them(self):
        summary = bench.summarize([4.0, None, 2.0])
        self.assertEqual((summary["n"], summary["failed"]), (2, 1))

    def test_summary_of_only_failures_is_none(self):
        self.assertIsNone(bench.summarize([None, None]))

    def test_table_lists_every_measurement(self):
        table = bench.render_table({"show_ready": [1.0, 2.0], "query:a": [None]})
        self.assertIn("show_ready", table)
        self.assertIn("query:a", table)


if __name__ == "__main__":
    unittest.main()
