# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/bench-view. The script talks to a fake control server
# on a unix socket that keeps a ring of steps like the app's `view.trace`,
# so no Torchsnap build has to run.

import contextlib
import importlib.machinery
import importlib.util
import io
import json
import os
import pathlib
import socketserver
import tempfile
import threading
import unittest

TOOLS = pathlib.Path(__file__).resolve().parent.parent
loader = importlib.machinery.SourceFileLoader("bench_view", str(TOOLS / "bench-view"))
spec = importlib.util.spec_from_loader("bench_view", loader)
view = importlib.util.module_from_spec(spec)
loader.exec_module(view)


def step(seq, at_us, name, **detail):
    return {"seq": seq, "at_us": at_us, "step": name, **detail}


# One key of the emoji picker as the app records it: the first tree has no
# cells, the frame that shows it asks for them, the second tree has them.
KEY = [
    step(1, 1000, "text_changed", query=":k"),
    step(2, 1500, "query_sent", query="k"),
    step(3, 21500, "lane_replied", version=5),
    step(4, 22000, "tree_received", version=5, total=300, sent=0),
    step(5, 24000, "panel_started"),
    step(6, 26000, "prepainted", version=5, total=300, sent=0),
    step(7, 26100, "excerpt_asked", first=0, count=60),
    step(8, 40000, "lane_replied", version=6),
    step(9, 41000, "tree_received", version=6, total=300, sent=60),
    step(10, 43000, "panel_started"),
    step(11, 47000, "prepainted", version=6, total=300, sent=60),
]


class IntervalsTest(unittest.TestCase):
    def test_a_key_with_two_trees_is_split_at_the_tree_with_cells(self):
        got = view.intervals(KEY, ":k")
        self.assertEqual(
            got,
            {
                "text_to_send": 0.5,
                "send_to_reply": 20.0,
                "reply_to_tree": 0.5,
                "tree_to_frame": 4.0,
                "frame_build": 2.0,
                "to_cells_tree": 40.0,
                "to_cells_frame": 46.0,
            },
        )

    def test_the_tree_with_cells_is_the_first_one_that_has_sent_or_no_total(self):
        self.assertEqual(view.cells_tree(KEY, ":k")["version"], 6)
        empty = [
            step(1, 0, "text_changed", query=":zzzz"),
            step(2, 10, "tree_received", version=2, total=0, sent=0),
        ]
        self.assertEqual(view.cells_tree(empty, ":zzzz")["version"], 2)

    def test_a_key_with_no_tree_has_no_cells(self):
        self.assertIsNone(view.cells_tree(KEY[:3], ":k"))

    def test_a_step_that_was_not_recorded_leaves_its_intervals_none(self):
        got = view.intervals(KEY[:4], ":k")
        self.assertEqual(got["reply_to_tree"], 0.5)
        self.assertIsNone(got["tree_to_frame"])
        self.assertIsNone(got["frame_build"])
        self.assertIsNone(got["to_cells_tree"])
        self.assertIsNone(got["to_cells_frame"])

    def test_steps_of_another_key_are_not_taken(self):
        got = view.intervals(KEY, ":ki")
        self.assertEqual(set(got.values()), {None})

    def test_the_first_key_of_a_view_is_sent_as_an_open(self):
        events = [
            step(1, 0, "text_changed", query=":"),
            step(2, 300, "open_sent", query=""),
            step(3, 5300, "lane_replied", version=1),
            step(4, 5400, "tree_received", version=1, total=0),
        ]
        got = view.intervals(events, ":")
        self.assertEqual(got["text_to_send"], 0.3)
        self.assertEqual(got["send_to_reply"], 5.0)

    def test_a_frame_of_an_older_version_is_not_the_frame_of_the_tree(self):
        events = [
            step(1, 0, "text_changed", query=":k"),
            step(2, 10, "query_sent", query="k"),
            step(3, 20, "lane_replied", version=7),
            step(4, 30, "tree_received", version=7, total=0),
            step(5, 40, "prepainted", version=6),
            step(6, 90, "prepainted", version=7),
        ]
        self.assertEqual(view.intervals(events, ":k")["tree_to_frame"], 0.06)


class FakeApp:
    """Answers `query` and `view.trace` like an app whose gadget answers at once."""

    def __init__(self):
        self.events = []
        self.dropped_next = 0

    def record(self, name, **detail):
        seq = len(self.events) + 1
        self.events.append(step(seq, seq * 1000, name, **detail))

    def handle(self, method, params):
        if method == "query":
            text = params["text"]
            if text:
                self.record("text_changed", query=text)
                self.record("query_sent", query=text[1:])
                version = len(self.events)
                self.record("lane_replied", version=version)
                self.record("tree_received", version=version, total=10, sent=10)
                self.record("prepainted", version=version, total=10, sent=10)
            return {"ok": True}
        if method == "view.trace":
            since = (params or {}).get("since", 0)
            events = [e for e in self.events if e["seq"] > since]
            dropped = 0
            if events:
                dropped, self.dropped_next = self.dropped_next, 0
            return {"events": events, "next": len(self.events), "dropped": dropped}
        return {}


class ScenarioTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.path = os.path.join(self._tmp.name, "control.sock")
        app = self.app = FakeApp()

        class Handler(socketserver.StreamRequestHandler):
            def handle(self):
                request = json.loads(self.rfile.readline())
                result = app.handle(request["method"], request.get("params"))
                reply = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                self.wfile.write(json.dumps(reply).encode() + b"\n")

        self.server = socketserver.ThreadingUnixStreamServer(self.path, Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.control = view.bench.Control(self.path)

    def test_every_key_of_every_repetition_is_one_record(self):
        records = view.run_scenario(self.control, ":ki", 2, 1, 0)
        self.assertEqual([r["key"] for r in records], [":", ":k", ":ki"] * 3)
        self.assertEqual([r["warm"] for r in records], [True] * 3 + [False] * 6)
        for record in records:
            self.assertEqual([e["step"] for e in record["events"]][:2], ["text_changed", "query_sent"])
            self.assertIsNotNone(record["intervals"]["to_cells_frame"])

    def test_a_key_reads_only_the_steps_after_the_previous_one(self):
        records = view.run_scenario(self.control, ":k", 1, 0, 0)
        first, second = records
        self.assertTrue(set(e["seq"] for e in first["events"]).isdisjoint(e["seq"] for e in second["events"]))

    def test_a_key_the_gadget_never_answers_is_failed_after_the_timeout(self):
        view.SETTLE_TIMEOUT_S, saved = 0.2, view.SETTLE_TIMEOUT_S
        self.addCleanup(setattr, view, "SETTLE_TIMEOUT_S", saved)
        self.app.handle = lambda method, params: (
            {"events": [], "next": 0, "dropped": 0} if method == "view.trace" else {"ok": True}
        )
        records = view.run_scenario(self.control, ":", 1, 0, 0)
        self.assertEqual(set(records[0]["intervals"].values()), {None})

    def test_dropped_steps_are_counted_per_key(self):
        self.app.dropped_next = 4
        records = view.run_scenario(self.control, ":k", 1, 0, 0)
        self.assertEqual(sum(r["dropped"] for r in records), 4)

    def test_the_table_counts_only_the_repetitions_after_the_warm_up(self):
        records = view.run_scenario(self.control, ":k", 2, 1, 0)
        values = view.tabulate(records, ":k")
        self.assertEqual(len(values["to_cells_frame :k"]), 2)
        self.assertEqual(len(values), 2 * len(view.INTERVALS))


class FakeInstance:
    """Stands in for the app: records whether it was stopped."""

    stopped = []

    def __init__(self, executable):
        self.executable = executable
        self.socket = None

    def start(self):
        self.socket = "/nowhere/control.sock"

    def stop(self):
        FakeInstance.stopped.append(self.executable)


class FakeControl:
    def __init__(self, path):
        self.path = path

    def call(self, method, params=None):
        return None


class MainCleanupTest(unittest.TestCase):
    """The instance is stopped, and so its profile removed, in every case."""

    def setUp(self):
        FakeInstance.stopped = []
        patched = {
            "Instance": FakeInstance,
            "Control": FakeControl,
            "wait_for_control": lambda control, instance, timeout: None,
            "show_and_wait": lambda control: (1.0, 2.0),
        }
        for name, value in patched.items():
            self.addCleanup(setattr, view.bench, name, getattr(view.bench, name))
            setattr(view.bench, name, value)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = os.path.join(tmp.name, "out.json")

    def run_main(self):
        with contextlib.redirect_stdout(io.StringIO()):
            view.main(["--app", "/fake/torchsnap", "--json", self.out, "--settle-ms", "0"])

    def test_a_scenario_that_fails_still_stops_the_instance(self):
        def broken(*args):
            raise RuntimeError("the scenario broke")

        self.addCleanup(setattr, view, "run_scenario", view.run_scenario)
        view.run_scenario = broken
        with self.assertRaises(RuntimeError):
            self.run_main()
        self.assertEqual(FakeInstance.stopped, ["/fake/torchsnap"])

    def test_a_launcher_that_does_not_show_still_stops_the_instance(self):
        view.bench.show_and_wait = lambda control: (1.0, None)
        with self.assertRaises(SystemExit):
            self.run_main()
        self.assertEqual(FakeInstance.stopped, ["/fake/torchsnap"])

    def test_a_run_that_ends_well_stops_the_instance_and_writes_the_steps(self):
        self.addCleanup(setattr, view, "run_scenario", view.run_scenario)
        view.run_scenario = lambda control, text, reps, warmup, settle: [
            {"key": ":", "rep": 0, "warm": False, "dropped": 0, "events": [],
             "intervals": dict.fromkeys(view.INTERVALS, 1.5)},
        ]
        with contextlib.redirect_stdout(io.StringIO()):
            view.main(
                ["--app", "/fake/torchsnap", "--json", self.out, "--settle-ms", "0", "--text", ":"]
            )
        self.assertEqual(FakeInstance.stopped, ["/fake/torchsnap"])
        written = json.loads(pathlib.Path(self.out).read_text())
        self.assertEqual(written["summary"]["to_cells_tree :"]["median"], 1.5)


if __name__ == "__main__":
    unittest.main()
