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
import shutil
import signal
import socketserver
import stat
import subprocess
import sys
import tempfile
import textwrap
import threading
import unittest

MACOS_ONLY = "tools/test-instance-socket asks getconf for DARWIN_USER_TEMP_DIR, which only macOS has"

TOOLS = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = TOOLS / "bench-speed"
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
                "content_visible": self.visible,
                "input_focused": self.visible,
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
            {"query": "x", "searching": False, "results": [], "content_visible": True, "input_focused": True}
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


# =========================================================
# The whole tool against a stand-in app
#
# The tool runs as a subprocess with a temporary HOME and a PATH of
# shims, so a run that touched the real profile, started a bundle through
# `open`, built with `just` or signalled a process it did not start would
# show in the logs of the shims or in the files below HOME.
# =========================================================

# Records how it was started in $FAKE_MARKER, then serves the control
# socket where tools/test-instance-socket says it belongs. $FAKE_MODE
# `exit` ends the process at once, `nobind` never opens the socket.
FAKE_APP = textwrap.dedent("""\
    #!/usr/bin/env python3
    import json, os, subprocess, sys, socketserver, time

    mode = os.environ.get("FAKE_MODE", "serve")
    with open(os.environ["FAKE_MARKER"], "w") as fh:
        json.dump({
            "argv0": sys.argv[0],
            "pid": os.getpid(),
            "profile": os.environ.get("TORCHSNAP_PROFILE_DIR"),
            "test_instance": os.environ.get("TORCHSNAP_TEST_INSTANCE"),
        }, fh)
    if mode == "exit":
        print("fake app refuses to start", file=sys.stderr)
        sys.exit(3)
    if mode == "nobind":
        time.sleep(300)
    sock = subprocess.check_output(
        [os.environ["FAKE_SOCKET_TOOL"], os.environ["TORCHSNAP_PROFILE_DIR"]], text=True
    ).strip()
    os.makedirs(os.path.dirname(sock), exist_ok=True)
    state = {"visible": False, "query": ""}

    class Handler(socketserver.StreamRequestHandler):
        def handle(self):
            request = json.loads(self.rfile.readline())
            method, params = request["method"], request.get("params") or {}
            result = {"ok": True}
            if method == "status":
                result = {"ready": True}
            elif method == "show":
                state["visible"] = True
            elif method == "dismiss":
                state["visible"], state["query"] = False, ""
            elif method == "query":
                state["query"] = params["text"]
            elif method == "snapshot":
                result = {
                    "query": state["query"],
                    "searching": False,
                    "results": [{"id": "a"}] if state["query"] else [],
                    "content_visible": state["visible"],
                    "input_focused": state["visible"],
                }
            reply = {"jsonrpc": "2.0", "id": request["id"], "result": result}
            self.wfile.write(json.dumps(reply).encode() + b"\\n")

    class Server(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
        daemon_threads = True

    Server(sock, Handler).serve_forever()
""")

# Each shim logs its call and fails; `pgrep` also names the process the
# test announces as a running Torchsnap of the maintainer.
SHIM = '#!/bin/sh\necho "$0 $*" >> "$SHIM_LOG_DIR/$(basename "$0").log"\n{tail}'
SHIM_TAILS = {
    "open": "exit 1\n",
    "just": "exit 1\n",
    "pkill": "exit 1\n",
    "pgrep": '[ -n "$PREEXISTING_PID" ] && echo "$PREEXISTING_PID" && exit 0\nexit 1\n',
}


@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BenchSpeedWholeToolTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = pathlib.Path(tmp.name)
        # The tool finds test-instance-socket next to itself.
        self.tools = self.dir / "tools"
        self.tools.mkdir()
        for name in ("bench-speed", "test-instance-socket"):
            shutil.copy(TOOLS / name, self.tools / name)
        self.home = self.dir / "home"
        self.home.mkdir()
        self.shims = self.dir / "shims"
        self.shims.mkdir()
        for name, tail in SHIM_TAILS.items():
            shim = self.shims / name
            shim.write_text(SHIM.format(tail=tail))
            shim.chmod(shim.stat().st_mode | stat.S_IXUSR)
        # The python3 of the system PATH is a stub that writes below $HOME
        # (Library/Caches); the tests run with the interpreter that runs them.
        (self.shims / "python3").symlink_to(sys.executable)
        self.logs = self.dir / "shim-logs"
        self.logs.mkdir()
        self.app = self.dir / "fake-app"
        self.app.write_text(FAKE_APP)
        self.app.chmod(self.app.stat().st_mode | stat.S_IXUSR)
        self.marker = self.dir / "marker.json"
        self.json_out = self.dir / "out.json"
        # The pid of a process the tool did not start. It stands for the
        # Torchsnap the maintainer is using.
        self.bystander = subprocess.Popen(["/bin/sleep", "300"])
        self.addCleanup(self._reap, self.bystander)
        self.addCleanup(self._kill_fake_app)

    @staticmethod
    def _reap(proc):
        if proc.poll() is None:
            proc.kill()
        proc.wait()

    def _kill_fake_app(self):
        if self.marker.exists():
            try:
                os.kill(json.loads(self.marker.read_text())["pid"], signal.SIGKILL)
            except (ProcessLookupError, ValueError, KeyError):
                pass

    def run_tool(self, app=None, mode="serve", extra=(), announce_bystander=False):
        env = {
            "PATH": f"{self.shims}:/usr/bin:/bin",
            "HOME": str(self.home),
            "SHIM_LOG_DIR": str(self.logs),
            "PREEXISTING_PID": str(self.bystander.pid) if announce_bystander else "",
            "FAKE_MARKER": str(self.marker),
            "FAKE_MODE": mode,
            "FAKE_SOCKET_TOOL": str(self.tools / "test-instance-socket"),
        }
        return subprocess.run(
            [
                sys.executable, "-I", str(self.tools / "bench-speed"),
                "--app", str(app or self.app),
                "-n", "1", "--warmup", "0", "--settle-ms", "0",
                "--query", "term",
                "--json", str(self.json_out),
                *extra,
            ],
            cwd=self.dir, env=env, capture_output=True, text=True, timeout=60, check=False,
        )

    def marked(self):
        return json.loads(self.marker.read_text())

    def socket_dir_of(self, profile):
        socket_path = subprocess.check_output(
            [str(TOOLS / "test-instance-socket"), profile], text=True
        ).strip()
        return os.path.dirname(socket_path)

    def assert_no_harm(self):
        self.assertEqual(os.listdir(self.home), [], "the real profile was touched")
        self.assertEqual(os.listdir(self.logs), [], "a shimmed command was called")
        self.assertIsNone(self.bystander.poll(), "a process the tool did not start was signalled")

    def test_run_uses_a_throw_away_profile_and_leaves_nothing_behind(self):
        result = self.run_tool()
        self.assertEqual(result.returncode, 0, result.stderr)
        started = self.marked()
        self.assertTrue(started["profile"].startswith("/tmp/ts-bench."), started)
        self.assertEqual(started["test_instance"], "1")
        self.assertFalse(os.path.exists(started["profile"]), "profile not removed")
        self.assertFalse(os.path.exists(self.socket_dir_of(started["profile"])))
        self.assert_no_harm()
        values = json.loads(self.json_out.read_text())["values"]
        self.assertEqual(len(values["show_ready"]), 1)
        self.assertIsNotNone(values["query:term"][0])

    def test_a_running_torchsnap_is_no_reason_to_refuse_and_is_never_signalled(self):
        result = self.run_tool(announce_bystander=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_no_harm()

    def test_the_app_it_started_is_stopped(self):
        self.assertEqual(self.run_tool().returncode, 0)
        with self.assertRaises(ProcessLookupError):
            os.kill(self.marked()["pid"], 0)

    def test_bundle_starts_its_executable_directly(self):
        executable = self.dir / "Torchsnap.app/Contents/MacOS/torchsnap"
        executable.parent.mkdir(parents=True)
        shutil.copy(self.app, executable)
        executable.chmod(0o755)
        result = self.run_tool(app=self.dir / "Torchsnap.app")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.marked()["argv0"], str(executable))
        self.assert_no_harm()

    def test_app_that_exits_at_once_fails_with_its_output(self):
        result = self.run_tool(mode="exit")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("exited", result.stderr)
        self.assertIn("fake app refuses to start", result.stderr)
        self.assertFalse(os.path.exists(self.marked()["profile"]))
        self.assert_no_harm()

    def test_app_that_never_opens_its_socket_is_stopped_and_cleaned_up(self):
        result = self.run_tool(mode="nobind", extra=["--start-timeout", "1"])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("did not become ready", result.stderr)
        started = self.marked()
        self.assertFalse(os.path.exists(started["profile"]))
        with self.assertRaises(ProcessLookupError):
            os.kill(started["pid"], 0)
        self.assert_no_harm()


if __name__ == "__main__":
    unittest.main()
