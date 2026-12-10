# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/with-lock. Every ordering is forced by what a process
# prints: a holder prints "held <pid>" once its command runs (so after the
# lock and its pid file exist) and then waits for its stdin to close, a
# waiter prints "waiting" before it blocks. No test sleeps.

import contextlib
import importlib.machinery
import importlib.util
import io
import os
import pathlib
import signal
import stat
import subprocess
import sys
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
WITH_LOCK = REPO / "tools/with-lock"

ME = os.geteuid()


def load():
    loader = importlib.machinery.SourceFileLoader("with_lock", str(WITH_LOCK))
    spec = importlib.util.spec_from_loader("with_lock", loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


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


class OpenTest(WithLockCase):
    """What `with-lock` refuses to open, and that it refuses before it touches the file.

    Every call that could wait carries --timeout, and none reads a terminal.
    """

    def run_refused(self, *options, cwd=None, lockfile=None):
        return subprocess.run(
            [str(WITH_LOCK), *options, str(lockfile or self.lock), "--", sys.executable, "-c", RAN],
            capture_output=True, text=True, timeout=30, stdin=subprocess.DEVNULL, cwd=cwd,
        )

    def assert_refused(self, result, phrase):
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertNotIn("ran", result.stdout)
        self.assertIn(phrase, result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def test_a_symlink_at_the_lock_path_is_refused_and_its_target_left_alone(self):
        target = self.lock.parent / "victim"
        target.write_text("keep\n")
        before = os.stat(target)
        self.lock.symlink_to(target)
        self.assert_refused(self.run_refused("--timeout", "5"), "cannot open")
        after = os.stat(target)
        self.assertEqual(target.read_text(), "keep\n")
        self.assertEqual(before.st_mtime_ns, after.st_mtime_ns)

    def test_a_dangling_symlink_is_refused_and_its_target_not_created(self):
        target = self.lock.parent / "nowhere"
        self.lock.symlink_to(target)
        self.assert_refused(self.run_refused("--timeout", "5"), "cannot open")
        self.assertFalse(target.exists())

    def test_a_new_lock_file_is_private_whatever_the_umask(self):
        result = subprocess.run(
            [str(WITH_LOCK), "--timeout", "5", str(self.lock), "--", sys.executable, "-c", RAN],
            capture_output=True, text=True, timeout=30, stdin=subprocess.DEVNULL,
            preexec_fn=lambda: os.umask(0),
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(stat.S_IMODE(os.stat(self.lock).st_mode), 0o600)

    def test_a_directory_at_the_lock_path_is_refused_without_a_traceback(self):
        self.lock.mkdir()
        self.assert_refused(self.run_refused("--timeout", "5"), "cannot open")

    def test_a_file_of_another_user_is_refused_and_not_truncated(self):
        self.lock.write_text("123\n")
        module = load()
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr), self.assertRaises(SystemExit) as raised:
            module.open_lock(str(self.lock), uid=ME + 1)
        self.assertEqual(raised.exception.code, 1)
        self.assertIn("owned by uid", stderr.getvalue())
        self.assertEqual(self.lock.read_text(), "123\n")

    def test_a_second_name_for_another_file_is_refused_and_the_file_left_alone(self):
        # A hard link passes the symlink, regular-file and owner checks; it is
        # how another account could point the lock at a file of ours.
        victim = self.lock.parent / "victim"
        victim.write_text("keep\n")
        os.link(victim, self.lock)
        self.assert_refused(self.run_refused("--timeout", "5"), "links")
        self.assertEqual(victim.read_text(), "keep\n")
        self.assertEqual(os.stat(victim).st_nlink, 2)

    def test_a_relative_lock_path_is_a_wrong_call(self):
        # An empty `getconf` answer would otherwise give every worktree a lock
        # of its own in its working directory.
        result = self.run_refused("--timeout", "5", cwd=self.lock.parent, lockfile="relative.lock")
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("absolute", result.stderr)
        self.assertNotIn("ran", result.stdout)
        self.assertFalse((self.lock.parent / "relative.lock").exists())

    def test_an_own_file_with_loose_mode_is_still_used(self):
        self.lock.write_text("123\n")
        os.chmod(self.lock, 0o666)
        result = self.run_refused("--timeout", "5")
        self.assertEqual((result.returncode, result.stdout.strip()), (0, "ran"))


class RecipeTest(unittest.TestCase):
    def body(self):
        source = (REPO / "just/workspace.just").read_text()
        return source[source.index("\ntest-control:"):]

    def test_test_control_runs_the_tests_under_the_lock_tool(self):
        self.assertIn(
            'tools/with-lock --timeout 900 "$(getconf DARWIN_USER_TEMP_DIR)torchsnap-test-control.flock" -- \\\n        cargo test',
            self.body(),
        )

    def test_the_app_and_its_compile_helper_are_built_by_one_cargo_call(self):
        # A test build compiles a `--bin` only as a test harness, so the
        # helper has to come in through one of its integration tests. A
        # second cargo call could resolve other wasmtime features and
        # build a helper whose engine hash the app refuses.
        helpers = subprocess.run(
            [str(REPO / "tools/list-helpers"), "--cargo-args"],
            check=True, capture_output=True, text=True,
        ).stdout.split()
        helper_packages = [helpers[i + 1] for i, word in enumerate(helpers) if word == "-p"]
        self.assertEqual(helper_packages, ["torchsnap-helper-compile"])
        recipe = " ".join(self.body().split("\n\n")[0].replace("\\\n", " ").split())
        self.assertEqual(recipe.count("cargo "), 1, recipe)
        self.assertIn("--package torchsnap-helper-compile --test helper_bin", recipe)
        self.assertTrue((REPO / "crates/torchsnap-helper-compile/tests/helper_bin.rs").is_file())

    def test_the_lock_is_not_in_the_shared_tmp(self):
        self.assertNotIn("/tmp/", self.body().split("\n\n")[0])

    def test_test_control_is_a_macos_recipe(self):
        source = (REPO / "just/workspace.just").read_text()
        self.assertRegex(source, r"\[macos\]\ntest-control:")

    def test_test_control_no_longer_decides_by_itself_that_an_owner_is_dead(self):
        self.assertNotIn("rm -rf", self.body())
        self.assertNotIn("kill -0", self.body())


if __name__ == "__main__":
    unittest.main()
