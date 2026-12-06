# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/bench-memory. The script runs as a subprocess against a
# stand-in app, with a temporary HOME and a PATH of shims, so a run that
# touched the real profile, built with `just`, started a bundle through
# `open` or signalled a process it did not start shows in the shim logs or
# in the files below HOME. The 60 second scenario runs with shortened
# sleeps, and `socat`, `memsnap` and `memsnap-report` are stubs. A run starts
# the stand-in app twice on one profile, a cold and a warm phase.

import json
import os
import pathlib
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import textwrap
import unittest

MACOS_ONLY = "tools/test-instance-socket asks getconf for DARWIN_USER_TEMP_DIR, which only macOS has"

TOOLS = pathlib.Path(__file__).resolve().parent.parent

# Records how it was started in $FAKE_MARKER, then creates the socket
# file where tools/test-instance-socket says it belongs. The stub `socat`
# answers for it. $FAKE_MODE `exit` ends the process at once, `nobind`
# never creates the socket, `exit-warm` ends every start after the first
# at once. Every start also appends its record to "$FAKE_MARKER.log".
FAKE_APP = textwrap.dedent("""\
    #!/usr/bin/env python3
    import json, os, socket, subprocess, sys, time

    mode = os.environ.get("FAKE_MODE", "serve")
    record = {
        "argv0": sys.argv[0],
        "pid": os.getpid(),
        "profile": os.environ.get("TORCHSNAP_PROFILE_DIR"),
        "test_instance": os.environ.get("TORCHSNAP_TEST_INSTANCE"),
    }
    with open(os.environ["FAKE_MARKER"], "w") as fh:
        json.dump(record, fh)
    with open(os.environ["FAKE_MARKER"] + ".log", "a") as fh:
        fh.write(json.dumps(record) + "\\n")
    with open(os.environ["FAKE_MARKER"] + ".log") as fh:
        start_number = len(fh.readlines())
    if mode == "exit" or (mode == "exit-warm" and start_number > 1):
        print("fake app refuses to start", file=sys.stderr)
        sys.exit(3)
    if mode == "nobind":
        time.sleep(300)
    path = subprocess.check_output(
        [os.environ["FAKE_SOCKET_TOOL"], os.environ["TORCHSNAP_PROFILE_DIR"]], text=True
    ).strip()
    os.makedirs(os.path.dirname(path), exist_ok=True)
    server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    server.bind(path)
    time.sleep(300)
""")

# Each shim logs its call to $SHIM_LOG_DIR and fails; `pgrep` also names the
# process the test announces as a running Torchsnap of the maintainer.
SHIM = '#!/bin/sh\necho "$0 $*" >> "$SHIM_LOG_DIR/$(basename "$0").log"\n{tail}'
SHIM_TAILS = {
    "open": "exit 1\n",
    "just": "exit 1\n",
    "pkill": "exit 1\n",
    "pgrep": '[ -n "$PREEXISTING_PID" ] && echo "$PREEXISTING_PID" && exit 0\nexit 1\n',
}

# Sleeps of half a second and more shrink, the 0.2 second polls stay real
# so the stand-in app has the time to start.
SLEEP_SHIM = """#!/bin/sh
case "$1" in
0.[0-4]*) exec /bin/sleep "$1" ;;
*) exec /bin/sleep 0.01 ;;
esac
"""

# Answers every request like a ready app. Not a shim of the harm kind: it
# is called all the time and logs to its own file.
SOCAT_STUB = """#!/bin/sh
cat >> "$STUB_DIR/socat-requests.log"
echo '{"jsonrpc":"2.0","id":0,"result":{"ready":true}}'
"""

# Records its arguments; a snapshot appends one line to the output file.
MEMSNAP_STUB = """#!/bin/bash
echo "$*" >> "$STUB_DIR/memsnap.args"
while [[ $# -gt 0 ]]; do
    [[ "$1" == "-o" ]] && out="$2"
    shift
done
echo '{"processes":[{"auxiliary":{"phys_footprint":104857600}}]}' >>"$out"
"""

# Prints its arguments, so a test sees which description and which data
# files each phase's report got.
REPORT_STUB = """#!/bin/sh
echo "stub report $*"
"""


def write_executable(path, text):
    path.write_text(text)
    path.chmod(path.stat().st_mode | stat.S_IXUSR)


@unittest.skipUnless(shutil.which("jq"), "needs jq")
@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)
class BenchMemoryTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = pathlib.Path(tmp.name)
        # The script finds memsnap, memsnap-report and test-instance-socket
        # next to itself.
        self.tools = self.dir / "tools"
        self.tools.mkdir()
        shutil.copy(TOOLS / "bench-memory", self.tools / "bench-memory")
        shutil.copy(TOOLS / "test-instance-socket", self.tools / "test-instance-socket")
        write_executable(self.tools / "memsnap", MEMSNAP_STUB)
        write_executable(self.tools / "memsnap-report", REPORT_STUB)
        self.home = self.dir / "home"
        self.home.mkdir()
        self.shims = self.dir / "shims"
        self.shims.mkdir()
        for name, tail in SHIM_TAILS.items():
            write_executable(self.shims / name, SHIM.format(tail=tail))
        write_executable(self.shims / "sleep", SLEEP_SHIM)
        write_executable(self.shims / "socat", SOCAT_STUB)
        # jq from where it is installed; python3 of the interpreter that runs
        # the tests, as the system python3 stub writes below $HOME.
        (self.shims / "jq").symlink_to(shutil.which("jq"))
        (self.shims / "python3").symlink_to(sys.executable)
        self.logs = self.dir / "shim-logs"
        self.logs.mkdir()
        self.stubs = self.dir / "stubs"
        self.stubs.mkdir()
        self.app = self.dir / "fake-app"
        write_executable(self.app, FAKE_APP)
        self.marker = self.dir / "marker.json"
        self.report = self.dir / "report.txt"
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
        for record in self.starts():
            try:
                os.kill(record["pid"], signal.SIGKILL)
            except ProcessLookupError:
                pass

    def run_tool(
        self, app=None, mode="serve", extra=(), announce_bystander=False, report_file=True
    ):
        env = {
            "PATH": f"{self.shims}:/usr/bin:/bin",
            "HOME": str(self.home),
            "SHIM_LOG_DIR": str(self.logs),
            "STUB_DIR": str(self.stubs),
            "PREEXISTING_PID": str(self.bystander.pid) if announce_bystander else "",
            "FAKE_MARKER": str(self.marker),
            "FAKE_MODE": mode,
            "FAKE_SOCKET_TOOL": str(self.tools / "test-instance-socket"),
        }
        return subprocess.run(
            [
                str(self.tools / "bench-memory"),
                "-d", "test run",
                "--skip-build",
                "--app", str(app or self.app),
                *(["--report-file", str(self.report)] if report_file else []),
                *extra,
            ],
            cwd=self.dir, env=env, capture_output=True, text=True, timeout=120, check=False,
        )

    def marked(self):
        return json.loads(self.marker.read_text())

    def starts(self):
        """One record per start of the stand-in app, in order."""
        log = pathlib.Path(str(self.marker) + ".log")
        if not log.exists():
            return []
        return [json.loads(line) for line in log.read_text().splitlines()]

    def memsnap_calls(self):
        """The memsnap calls as a list of (subcommand, option map)."""
        calls = []
        for line in (self.stubs / "memsnap.args").read_text().splitlines():
            words = line.split(" ")
            options = {}
            index = 1
            while index < len(words):
                if words[index].startswith("-"):
                    # Labels hold spaces: the value runs up to the next option.
                    end = index + 1
                    while end < len(words) and not (
                        words[end].startswith("-") and len(words[end]) == 2
                    ):
                        end += 1
                    options[words[index]] = " ".join(words[index + 1 : end])
                    index = end
                else:
                    index += 1
            calls.append((words[0], options))
        return calls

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
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        started = self.marked()
        self.assertTrue(started["profile"].startswith("/tmp/ts-bench."), started)
        self.assertEqual(started["test_instance"], "1")
        self.assertFalse(os.path.exists(started["profile"]), "profile not removed")
        self.assertFalse(os.path.exists(self.socket_dir_of(started["profile"])))
        self.assertTrue(self.report.read_text().startswith("stub report"))
        self.assert_no_harm()

    def test_a_run_starts_the_app_twice_on_the_same_profile(self):
        result = self.run_tool()
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        cold, warm = self.starts()
        self.assertEqual(cold["profile"], warm["profile"])
        self.assertNotEqual(cold["pid"], warm["pid"])
        self.assertEqual(warm["test_instance"], "1")
        self.assertFalse(os.path.exists(warm["profile"]), "profile not removed")
        for record in (cold, warm):
            with self.assertRaises(ProcessLookupError):
                os.kill(record["pid"], 0)
        self.assert_no_harm()

    def test_each_phase_measures_the_app_that_runs_in_it(self):
        self.assertEqual(self.run_tool().returncode, 0)
        cold, warm = self.starts()
        by_phase = {"cold": set(), "warm": set()}
        for _, options in self.memsnap_calls():
            phase = "cold" if "-cold." in options["-o"] else "warm"
            by_phase[phase].add(options["-p"])
        self.assertEqual(by_phase["cold"], {str(cold["pid"])})
        self.assertEqual(by_phase["warm"], {str(warm["pid"])})

    def test_the_cold_phase_takes_the_idle_snapshots_and_the_warm_phase_the_scenario(self):
        self.assertEqual(self.run_tool().returncode, 0)
        cold_labels, warm_labels = [], []
        for subcommand, options in self.memsnap_calls():
            if subcommand == "snapshot":
                target = cold_labels if "-cold." in options["-o"] else warm_labels
                target.append(options["-l"])
        self.assertEqual(cold_labels, ["cold idle at 10 s", "cold idle at 60 s"])
        self.assertEqual(warm_labels[0], "app started (idle)")
        self.assertIn("query: =12*7 (calculator)", warm_labels)
        self.assertEqual(warm_labels[-1], "final idle")

    def test_cold_data_is_taken_before_warm_data_and_every_phase_has_a_sampler(self):
        self.assertEqual(self.run_tool().returncode, 0)
        calls = self.memsnap_calls()
        samplers = [options for subcommand, options in calls if subcommand == "sample"]
        self.assertEqual(len(samplers), 2)
        self.assertIn("-cold.", samplers[0]["-o"])
        self.assertIn("-warm.", samplers[1]["-o"])
        phases = ["cold" if "-cold." in options["-o"] else "warm" for _, options in calls]
        self.assertEqual(phases, sorted(phases))

    def test_the_json_outputs_are_named_per_phase(self):
        self.assertEqual(self.run_tool().returncode, 0)
        names = sorted(p.name for p in self.dir.glob("bench-memory-*"))
        suffixes = sorted(n.split("-", 3)[3].split("-", 1)[1] for n in names)
        self.assertEqual(
            suffixes, ["cold.json", "cold.snapshots.jsonl", "warm.json", "warm.snapshots.jsonl"]
        )

    def test_the_report_shows_the_phases_separately_and_labelled_cold_first(self):
        self.assertEqual(self.run_tool().returncode, 0)
        cold_report, warm_report = [
            block for block in self.report.read_text().split("stub report") if block.strip()
        ]
        self.assertIn("test run", cold_report)
        self.assertIn("cold start", cold_report)
        self.assertIn("-cold.json", cold_report)
        self.assertNotIn("warm", cold_report)
        self.assertIn("test run", warm_report)
        self.assertIn("warm start", warm_report)
        self.assertIn("-warm.snapshots.jsonl", warm_report)
        self.assertNotIn("cold", warm_report)

    def test_the_log_entry_names_both_phases(self):
        result = self.run_tool(report_file=False)
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        entry = (self.dir / "memory-benchmark.log").read_text()
        self.assertIn("cold start", entry)
        self.assertIn("warm start", entry)
        self.assertLess(entry.index("cold start"), entry.index("warm start"))

    def test_a_second_run_appends_to_the_log(self):
        self.assertEqual(self.run_tool(report_file=False).returncode, 0)
        self.assertEqual(self.run_tool(report_file=False).returncode, 0)
        entry = (self.dir / "memory-benchmark.log").read_text()
        self.assertEqual(entry.count("cold start"), 2)
        self.assertEqual(entry.count("warm start"), 2)

    def test_warm_start_that_exits_at_once_fails_with_its_output_and_cleans_up(self):
        result = self.run_tool(mode="exit-warm")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("exited", result.stderr)
        self.assertIn("fake app refuses to start", result.stderr)
        cold, warm = self.starts()
        self.assertFalse(os.path.exists(warm["profile"]))
        with self.assertRaises(ProcessLookupError):
            os.kill(cold["pid"], 0)
        self.assertFalse(self.report.exists(), "a report was written for a failed run")
        self.assert_no_harm()

    def test_help_describes_the_cold_and_the_warm_phase(self):
        result = subprocess.run(
            [str(self.tools / "bench-memory"), "--help"],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 0)
        self.assertIn("cold", result.stdout)
        self.assertIn("warm", result.stdout)

    def test_the_app_it_started_is_stopped(self):
        self.assertEqual(self.run_tool().returncode, 0)
        with self.assertRaises(ProcessLookupError):
            os.kill(self.marked()["pid"], 0)

    def test_memory_is_measured_over_the_process_tree_of_the_started_app(self):
        self.assertEqual(self.run_tool().returncode, 0)
        pids = {str(record["pid"]) for record in self.starts()}
        calls = self.memsnap_calls()
        self.assertTrue(calls)
        for _, options in calls:
            self.assertEqual(options["-S"], "tree")
            self.assertIn(options["-p"], pids)

    def test_a_running_torchsnap_is_no_reason_to_refuse_and_is_never_signalled(self):
        result = self.run_tool(announce_bystander=True)
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        self.assert_no_harm()

    def test_bundle_starts_its_executable_directly(self):
        executable = self.dir / "Torchsnap.app/Contents/MacOS/torchsnap"
        executable.parent.mkdir(parents=True)
        shutil.copy(self.app, executable)
        executable.chmod(0o755)
        result = self.run_tool(app=self.dir / "Torchsnap.app")
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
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
