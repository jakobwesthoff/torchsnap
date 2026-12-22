# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks of `tools/nextest`, which runs `cargo nextest` without kache's
# test runner and, on Linux, with the software renderer. A stub `cargo`
# first on PATH records the runner variable of the host triple, its
# arguments or its environment, so nothing builds.

import os
import pathlib
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
TOOL = REPO / "tools/nextest"


def runner_variable():
    """`CARGO_TARGET_<HOST>_RUNNER` for the host rustc builds for."""
    output = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    host = next(line.split(": ", 1)[1] for line in output.splitlines() if line.startswith("host: "))
    return f"CARGO_TARGET_{host.upper().replace('-', '_')}_RUNNER"


class NextestToolTest(unittest.TestCase):
    def run_tool(self, runner, *arguments):
        """Run the tool with `runner` as the host's runner (None: unset).
        Returns the runner the stub saw (None: unset) and its arguments."""
        variable = runner_variable()
        with tempfile.TemporaryDirectory() as directory:
            log = pathlib.Path(directory) / "calls.log"
            stub = pathlib.Path(directory) / "cargo"
            stub.write_text(
                "#!/bin/sh\n"
                f'if [ -n "${{{variable}+set}}" ]; then echo "set:${variable}"; else echo unset; fi > "{log}"\n'
                f'printf \'%s\\n\' "$@" >> "{log}"\n'
            )
            stub.chmod(0o755)
            env = {key: value for key, value in os.environ.items() if key != variable}
            env["PATH"] = f"{directory}:{os.environ['PATH']}"
            if runner is not None:
                env[variable] = runner
            process = subprocess.run([str(TOOL), *arguments], cwd=REPO, env=env,
                                     capture_output=True, text=True)
            self.assertEqual(process.returncode, 0, process.stderr)
            seen, *called = log.read_text().splitlines()
            return (None if seen == "unset" else seen.removeprefix("set:")), called

    def test_kaches_test_runner_is_left_out(self):
        runner, arguments = self.run_tool("kache test-runner", "run", "--workspace")
        self.assertIsNone(runner)
        self.assertEqual(arguments, ["nextest", "run", "--workspace"])

    def test_another_runner_stays(self):
        runner, _ = self.run_tool("qemu-aarch64 -L /usr/aarch64-linux-gnu", "run")
        self.assertEqual(runner, "qemu-aarch64 -L /usr/aarch64-linux-gnu")

    def test_without_a_runner_nothing_is_set(self):
        runner, arguments = self.run_tool(None, "run", "-E", "rdeps(torchsnap-ui)")
        self.assertIsNone(runner)
        self.assertEqual(arguments, ["nextest", "run", "-E", "rdeps(torchsnap-ui)"])

    def renderer_variables(self, host, **preset):
        """`VK_LOADER_DRIVERS_SELECT` and `LIBGL_ALWAYS_SOFTWARE` as the
        stub `cargo` sees them, on a machine whose rustc names `host`."""
        names = ("VK_LOADER_DRIVERS_SELECT", "LIBGL_ALWAYS_SOFTWARE")
        with tempfile.TemporaryDirectory() as directory:
            log = pathlib.Path(directory) / "environment.log"
            stubs = {
                "rustc": f"#!/bin/sh\necho 'host: {host}'\n",
                "cargo": f'#!/bin/sh\nenv > "{log}"\n',
            }
            for name, text in stubs.items():
                stub = pathlib.Path(directory) / name
                stub.write_text(text)
                stub.chmod(0o755)
            env = {key: value for key, value in os.environ.items() if key not in names}
            env |= preset | {"PATH": f"{directory}:{os.environ['PATH']}"}
            process = subprocess.run([str(TOOL), "run"], cwd=REPO, env=env,
                                     capture_output=True, text=True)
            self.assertEqual(process.returncode, 0, process.stderr)
            seen = dict(line.split("=", 1) for line in log.read_text().splitlines() if "=" in line)
        return tuple(seen.get(name) for name in names)

    def test_linux_draws_with_the_software_renderer(self):
        self.assertEqual(self.renderer_variables("x86_64-unknown-linux-gnu"), ("*lvp*", "1"))

    def test_macos_keeps_its_renderer(self):
        self.assertEqual(self.renderer_variables("aarch64-apple-darwin"), (None, None))

    def test_a_chosen_renderer_stays_on_linux(self):
        seen = self.renderer_variables("x86_64-unknown-linux-gnu",
                                       VK_LOADER_DRIVERS_SELECT="*intel*",
                                       LIBGL_ALWAYS_SOFTWARE="0")
        self.assertEqual(seen, ("*intel*", "0"))


if __name__ == "__main__":
    unittest.main()
