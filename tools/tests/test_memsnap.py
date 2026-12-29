# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/memsnap. The script is run for real with stub
# `footprint`, `lsappinfo` and `ps` programs on PATH, so the tests need
# neither macOS nor a running Torchsnap. It runs under `/bin/bash`, the
# bash 3.2 of macOS where that is what the system has, because that is
# the interpreter that rejects an empty array expanded under `set -u`.

import json
import os
import pathlib
import shutil
import signal
import subprocess
import tempfile
import unittest

MEMSNAP = pathlib.Path(__file__).resolve().parent.parent / "memsnap"

# Each stub records its arguments, one per line, in `<name>.args`.
STUB = """#!/bin/sh
printf '%s\\n' "$@" > "{dir}/{name}.args"
"""


# `footprint` writes one process entry per `-p` pid into the `-j` file.
# A pid listed in `<dir>/gone` stands for a process that has ended: asking
# for it fails with the message of the real tool, as soon as the stub has
# been called `<dir>/gone-after` times.
FOOTPRINT_STUB = """#!/bin/sh
printf '%s\\n' "$@" > "{dir}/footprint.args"
echo x >> "{dir}/footprint.calls"
calls=$(wc -l < "{dir}/footprint.calls")
out=""
pids=""
while [ $# -gt 0 ]; do
    case "$1" in
        -p) pids="$pids $2"; shift 2 ;;
        -j) out="$2"; shift 2 ;;
        *) shift ;;
    esac
done
json=""
for pid in $pids; do
    if [ -f "{dir}/gone" ] && [ "$pid" = "$(cat "{dir}/gone")" ] \\
        && [ "$calls" -gt "$(cat "{dir}/gone-after")" ]; then
        echo "footprint: Unable to analyze process with pid $pid (try as root?)" >&2
        exit 1
    fi
    json="$json{{\\"pid\\":$pid,\\"name\\":\\"p$pid\\"}},"
done
echo "{{\\"processes\\":[${{json%,}}]}}" > "$out"
"""


# A program that on its `{nth}` call sends SIGINT to its whole process
# group, as a Ctrl-C in a terminal does while that program runs. Its other
# calls run `{real}`.
INTERRUPTING_STUB = """#!/bin/sh
echo x >> "{dir}/{name}.calls"
if [ "$(wc -l < "{dir}/{name}.calls")" -eq {nth} ]; then
    kill -INT 0
fi
exec {real} "$@"
"""


class MemsnapSampleTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self._tmp.name)
        for name in ("footprint", "lsappinfo", "ps"):
            stub = self.dir / name
            template = FOOTPRINT_STUB if name == "footprint" else STUB
            stub.write_text(template.format(dir=self.dir, name=name))
            stub.chmod(0o755)

    def tearDown(self):
        self._tmp.cleanup()

    def sample(self, *args):
        """Runs `memsnap sample` for this process's PID; returns the completed process."""
        env = {"PATH": f"{self.dir}:/usr/bin:/bin"}
        return subprocess.run(
            ["/bin/bash", str(MEMSNAP), "sample", "-p", str(os.getpid()), *args],
            env=env,
            capture_output=True,
            text=True,
        )

    def footprint_args(self):
        return (self.dir / "footprint.args").read_text().splitlines()

    def test_sample_measures_once_per_interval_until_the_duration_ends(self):
        result = self.sample("-i", "0.2", "-d", "1", "-o", str(self.dir / "out.json"))
        self.assertEqual(result.returncode, 0, result.stderr)
        argv = self.footprint_args()
        self.assertNotIn("--sample", argv)
        samples = json.loads((self.dir / "out.json").read_text())["samples"]
        self.assertGreaterEqual(len(samples), 2)

    def test_ctrl_c_keeps_the_samples_whichever_command_it_ends(self):
        # Each call number is late enough for one complete sample before
        # it. `lsappinfo` also runs once before the loop starts.
        cases = (
            ("sleep", 1, shutil.which("sleep")),
            ("jq", 2, shutil.which("jq")),
            ("lsappinfo", 3, "true"),
        )
        for name, nth, real in cases:
            with self.subTest(interrupted=name):
                stub = self.dir / name
                stub.write_text(INTERRUPTING_STUB.format(dir=self.dir, name=name, nth=nth, real=real))
                stub.chmod(0o755)
                out = self.dir / f"{name}.json"
                # A process group of its own, so that the signal does not
                # reach the test runner. SIGINT is reset because a shell
                # cannot trap a signal that was ignored when it started.
                result = subprocess.run(
                    ["/bin/bash", str(MEMSNAP), "sample", "-p", str(os.getpid()),
                     "-i", "0.1", "-o", str(out)],
                    env={"PATH": f"{self.dir}:/usr/bin:/bin"},
                    capture_output=True,
                    text=True,
                    start_new_session=True,
                    preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_DFL),
                    timeout=30,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertGreaterEqual(len(json.loads(out.read_text())["samples"]), 1)
                stub.unlink()

    def read_samples(self):
        return json.loads((self.dir / "out.json").read_text())["samples"]


class MemsnapTreeScopeTest(MemsnapSampleTest):
    def setUp(self):
        super().setUp()
        me = os.getpid()
        # The process table: this process, a child, a grandchild and an
        # unrelated process that must not be measured.
        table = f"{me} 1\n{me + 1} {me}\n{me + 2} {me + 1}\n{me + 3} 1\n"
        (self.dir / "ps").write_text(f"#!/bin/sh\ncat <<'EOF'\n{table}EOF\n")

    def test_tree_scope_measures_the_process_and_its_descendants(self):
        result = self.sample("-S", "tree", "-d", "1", "-o", str(self.dir / "out.json"))
        self.assertEqual(result.returncode, 0, result.stderr)
        argv = self.footprint_args()
        measured = {int(argv[i + 1]) for i, a in enumerate(argv) if a == "-p"}
        me = os.getpid()
        self.assertEqual(measured, {me, me + 1, me + 2})

    def test_a_process_that_ends_leaves_its_earlier_samples_and_no_errors(self):
        me = os.getpid()
        (self.dir / "gone").write_text(str(me + 2))
        (self.dir / "gone-after").write_text("2")
        # The process table loses the grandchild after the second
        # `footprint` call, as the compile helpers of the app do.
        (self.dir / "ps").write_text(
            "#!/bin/sh\n"
            f'calls=$(wc -l < "{self.dir}/footprint.calls" 2>/dev/null || echo 0)\n'
            f'echo "{me} 1"\n'
            f'echo "{me + 1} {me}"\n'
            f'[ "$calls" -le 2 ] && echo "{me + 2} {me + 1}"\n'
            "exit 0\n"
        )
        result = self.sample("-S", "tree", "-i", "0.2", "-d", "2", "-o", str(self.dir / "out.json"))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("Unable to analyze", result.stderr)
        pids = [[p["pid"] for p in s["processes"]] for s in self.read_samples()]
        self.assertTrue(all(pids), "a sample came out empty")
        self.assertEqual(pids[0], [me, me + 1, me + 2])
        self.assertEqual(pids[-1], [me, me + 1])

    def test_a_sample_lists_the_root_first_and_its_descendants_by_pid(self):
        # The descendants of a long-running process can have lower pids
        # than the root once pids wrap, and `ps` lists them in no
        # useful order.
        me = os.getpid()
        table = (
            f"{me} 1\n{me - 3} {me}\n{me - 1} {me - 3}\n{me - 2} {me}\n"
            f"{me - 4} {me - 1}\n{me + 9} 1\n"
        )
        (self.dir / "ps").write_text(f"#!/bin/sh\ncat <<'EOF'\n{table}EOF\n")
        result = self.sample("-S", "tree", "-d", "1", "-o", str(self.dir / "out.json"))
        self.assertEqual(result.returncode, 0, result.stderr)
        pids = [p["pid"] for p in self.read_samples()[0]["processes"]]
        self.assertEqual(pids, [me, me - 4, me - 3, me - 2, me - 1])

    def test_unknown_scope_is_rejected(self):
        result = self.sample("-S", "everything", "-d", "1", "-o", str(self.dir / "out.json"))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unknown scope", result.stderr)

    def test_process_name_is_used_for_the_lookup(self):
        env = {"PATH": f"{self.dir}:/usr/bin:/bin"}
        result = subprocess.run(
            ["/bin/bash", str(MEMSNAP), "snapshot", "-N", "no-such-binary-xyz",
             "-l", "x", "-o", "out.jsonl"],
            env=env, capture_output=True, text=True, cwd=self.dir,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("no-such-binary-xyz is not running", result.stderr)


if __name__ == "__main__":
    unittest.main()
