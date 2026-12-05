# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/with-lock. Every ordering is forced by what a process
# prints: a holder prints "held <pid>" once its command runs (so after the
# lock and its pid file exist) and then waits for its stdin to close, a
# waiter prints "waiting" before it blocks. No test sleeps.

import os
import pathlib
import signal
import subprocess
import sys
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
WITH_LOCK = REPO / "tools/with-lock"

HOLD = "import os, sys; print('held', os.getpid(), flush=True); sys.stdin.read()"
RAN = "print('ran', flush=True)"


class WithLockCase(unittest.TestCase):
    def setUp(self):
        self._dir = tempfile.TemporaryDirectory()
        self.addCleanup(self._dir.cleanup)
        self.lock = pathlib.Path(self._dir.name) / "test.lock"
        self.procs = []
        self.addCleanup(self.reap)

    def reap(self):
        for proc in self.procs:
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            for stream in (proc.stdin, proc.stdout, proc.stderr):
                if stream:
                    stream.close()

    def start(self, script, *options, new_session=False):
        proc = subprocess.Popen(
            [str(WITH_LOCK), *options, str(self.lock), "--", sys.executable, "-c", script],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            text=True, start_new_session=new_session,
        )
        self.procs.append(proc)
        return proc

    def holder(self, **kwargs):
        """A holder that runs its command; returns it and the command's pid."""
        proc = self.start(HOLD, **kwargs)
        line = proc.stdout.readline()
        self.assertTrue(line.startswith("held "), line + proc.stderr.read() if proc.poll() is not None else line)
        return proc, int(line.split()[1])

    def release(self, holder):
        holder.stdin.close()
        holder.wait()

    def run_to_end(self, script, *options):
        return subprocess.run(
            [str(WITH_LOCK), *options, str(self.lock), "--", sys.executable, "-c", script],
            capture_output=True, text=True,
        )


class RunTest(WithLockCase):
    def test_the_exit_code_of_the_command_is_the_exit_code(self):
        self.assertEqual(self.run_to_end("raise SystemExit(7)").returncode, 7)

    def test_a_signalled_command_gives_128_plus_the_signal(self):
        result = self.run_to_end("import os, signal; os.kill(os.getpid(), signal.SIGTERM)")
        self.assertEqual(result.returncode, 128 + signal.SIGTERM)

    def test_the_lock_is_free_again_after_a_run(self):
        self.assertEqual(self.run_to_end(RAN).returncode, 0)
        self.assertEqual(self.run_to_end(RAN, "--timeout", "5").returncode, 0)

    def test_a_missing_command_is_a_usage_error(self):
        result = subprocess.run([str(WITH_LOCK), str(self.lock)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 2)


class ExclusionTest(WithLockCase):
    def test_a_second_run_waits_until_the_first_ends(self):
        first, command_pid = self.holder()
        second = self.start(RAN)
        waiting = second.stderr.readline()
        self.assertIn("waiting", waiting)
        self.assertIn(str(first.pid), waiting)
        self.assertIsNone(second.poll())
        self.release(first)
        out, _ = second.communicate()
        self.assertEqual(out.strip(), "ran")
        self.assertEqual(second.returncode, 0)

    def test_a_lock_file_that_names_a_dead_process_lets_only_one_run(self):
        # The case of the old mkdir lock: two waiters that both see a dead
        # owner each took the lock over.
        dead = subprocess.Popen([sys.executable, "-c", "pass"])
        dead.wait()
        self.lock.write_text(f"{dead.pid}\n")
        first, _ = self.holder()
        second = self.start(RAN)
        waiting = second.stderr.readline()
        self.assertIn("waiting", waiting)
        self.assertIn(str(first.pid), waiting)
        self.assertNotIn(str(dead.pid), waiting)
        self.assertIsNone(second.poll())
        self.release(first)
        self.assertEqual(second.communicate()[0].strip(), "ran")

    def test_a_waiter_that_gives_up_names_the_holder_and_keeps_its_pid_file(self):
        first, _ = self.holder()
        result = self.run_to_end(RAN, "--timeout", "0.2")
        self.assertEqual(result.returncode, 1)
        self.assertIn("gave up", result.stderr)
        self.assertIn(str(first.pid), result.stderr)
        self.assertEqual(self.lock.read_text().strip(), str(first.pid))
        self.release(first)


class DeathTest(WithLockCase):
    def test_killing_the_whole_run_releases_the_lock(self):
        first, _ = self.holder(new_session=True)
        os.killpg(first.pid, signal.SIGKILL)
        first.wait()
        self.assertEqual(self.run_to_end(RAN, "--timeout", "5").returncode, 0)

    def test_the_command_keeps_the_lock_when_only_the_wrapper_dies(self):
        # The tests that `with-lock` runs go on after their parent is gone;
        # they must stay alone on the screen until they end too.
        first, command_pid = self.holder()
        first.kill()
        first.wait()
        result = self.run_to_end(RAN, "--timeout", "0.2")
        self.assertEqual(result.returncode, 1, result.stdout)
        os.kill(command_pid, signal.SIGKILL)
        self.assertEqual(self.run_to_end(RAN, "--timeout", "5").returncode, 0)

    def test_sigterm_reaches_the_command(self):
        first, command_pid = self.holder()
        first.terminate()
        first.wait()
        self.assertEqual(first.returncode, 128 + signal.SIGTERM)
        with self.assertRaises(ProcessLookupError):
            os.kill(command_pid, 0)

    def test_sigint_reaches_the_command(self):
        first, command_pid = self.holder()
        first.send_signal(signal.SIGINT)
        first.wait()
        self.assertEqual(first.returncode, 128 + signal.SIGINT)
        with self.assertRaises(ProcessLookupError):
            os.kill(command_pid, 0)


class RecipeTest(unittest.TestCase):
    def body(self):
        source = (REPO / "just/rewrite.just").read_text()
        return source[source.index("\ntest-control:"):]

    def test_test_control_runs_the_tests_under_the_lock_tool(self):
        self.assertIn("tools/with-lock --timeout 900 /tmp/torchsnap-test-control.flock -- cargo test", self.body())

    def test_test_control_no_longer_decides_by_itself_that_an_owner_is_dead(self):
        self.assertNotIn("rm -rf", self.body())
        self.assertNotIn("kill -0", self.body())


if __name__ == "__main__":
    unittest.main()
