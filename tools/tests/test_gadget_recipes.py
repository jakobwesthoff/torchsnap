# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks of the gadget recipes of just/gadgets.just, which run the gadget
# author tool (`cargo torchsnap`, tools/cargo-torchsnap) for gadgets under
# `gadgets/`: `build-gadget` and `build-gadgets` build the components,
# `bundle-gadget` and `bundle-gadgets` also pack the archives. The recipes
# run in a scratch directory with a stub `cargo` first on PATH that records
# the tool's arguments, so no test compiles anything.

import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

from test_bang_data import BANG, Server

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
BANG_DATA = "gadgets/app-torchsnap-bangs/assets/bang.json"


class GadgetRecipesTest(unittest.TestCase):
    def setUp(self):
        if shutil.which("just") is None:
            self.skipTest("just is not installed")
        # The recipes name the folder without symlinks, and the temporary
        # directory of macOS lies behind one.
        self.root = pathlib.Path(tempfile.mkdtemp(prefix="gadget-recipes-")).resolve()
        self.addCleanup(shutil.rmtree, self.root, ignore_errors=True)
        self.calls = self.root / "calls.log"
        self.flags = self.root / "flags.log"
        self.exit_code = 0
        # A crate without a manifest, like the SDK, is no gadget.
        for gadget in ("alpha", "beta"):
            self.gadget(gadget)
        (self.root / "gadgets/gadget-sdk").mkdir(parents=True)
        (self.root / "gadgets/gadget-sdk/Cargo.toml").write_text("[package]\n")

    def gadget(self, name):
        directory = self.root / "gadgets" / name
        directory.mkdir(parents=True, exist_ok=True)
        (directory / "manifest.toml").write_text("[gadget]\n")

    def just(self, *arguments, env=None):
        stub = self.root / "bin/cargo"
        stub.parent.mkdir(exist_ok=True)
        # Each line: the arguments, then whether the bang data was there
        # when the tool ran.
        stub.write_text(
            "#!/bin/sh\n"
            f"if [ -s {BANG_DATA} ]; then data=present; else data=absent; fi\n"
            f'printf \'%s|%s\\n\' "$*" "$data" >> "{self.calls}"\n'
            f'printf \'%s|%s\' "$CARGO_TARGET_WASM32_WASIP2_RUSTFLAGS" "$RUSTFLAGS" > "{self.flags}"\n'
            f"exit {self.exit_code}\n")
        stub.chmod(0o755)
        environment = {**os.environ, **(env or {}), "PATH": f"{stub.parent}:{os.environ['PATH']}"}
        return subprocess.run(
            ["just", "--justfile", str(REPO / "Justfile"), "--working-directory", str(self.root),
             *arguments],
            capture_output=True, text=True, env=environment)

    def recorded(self):
        """Each cargo call as its full arguments and the bang data state."""
        if not self.calls.exists():
            return []
        return [tuple(line.split("|", 1)) for line in self.calls.read_text().splitlines()]

    def tool_calls(self):
        """The arguments the tool got in each cargo call, after `--`."""
        return [arguments.split(" -- ", 1)[1] for arguments, _ in self.recorded()]


class SingleGadgetTest(GadgetRecipesTest):
    def test_build_gadget_builds_the_named_gadget(self):
        result = self.just("build-gadget", "alpha")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.tool_calls(), ["build gadgets/alpha"])

    def test_bundle_gadget_bundles_the_named_gadget(self):
        result = self.just("bundle-gadget", "alpha")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.tool_calls(), ["bundle gadgets/alpha"])

    def test_the_tool_is_the_one_of_this_repository(self):
        for recipe in ("build-gadget", "bundle-gadget"):
            with self.subTest(recipe=recipe):
                self.calls.unlink(missing_ok=True)
                self.assertEqual(self.just(recipe, "alpha").returncode, 0)
                arguments, _ = self.recorded()[0]
                self.assertTrue(arguments.startswith(
                    f"run --quiet --manifest-path {REPO}/Cargo.toml -p cargo-torchsnap "
                    "--bin cargo-torchsnap -- "), arguments)

    def test_a_failing_tool_fails_the_recipe(self):
        self.exit_code = 1
        for recipe in ("build-gadget", "bundle-gadget"):
            with self.subTest(recipe=recipe):
                self.assertNotEqual(self.just(recipe, "alpha").returncode, 0)


class EveryGadgetTest(GadgetRecipesTest):
    def test_build_gadgets_builds_every_gadget_with_a_manifest(self):
        result = self.just("build-gadgets")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.tool_calls(), ["build gadgets/alpha", "build gadgets/beta"])

    def test_bundle_gadgets_bundles_every_gadget_with_a_manifest(self):
        result = self.just("bundle-gadgets")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.tool_calls(), ["bundle gadgets/alpha", "bundle gadgets/beta"])

    def test_the_first_failure_stops_the_loop(self):
        self.exit_code = 1
        for recipe, call in (("build-gadgets", "build gadgets/alpha"),
                             ("bundle-gadgets", "bundle gadgets/alpha")):
            with self.subTest(recipe=recipe):
                self.calls.unlink(missing_ok=True)
                self.assertNotEqual(self.just(recipe).returncode, 0)
                self.assertEqual(self.tool_calls(), [call])


class ReleaseGadgetsTest(GadgetRecipesTest):
    """A release ships the gadgets with the same neutral paths as the
    program (ADR 58)."""

    def setUp(self):
        super().setUp()
        (self.root / "tools").symlink_to(REPO / "tools")
        (self.root / "gadgets/bundled.toml").write_text('gadgets = ["alpha"]\n')
        (self.root / "gadgets/alpha.torchsnap").write_bytes(b"archive")

    def staged_with(self, recipe, **env):
        """What cargo sees as the flags of the gadget target and of every target."""
        environment = {"RUSTFLAGS": "", "CARGO_TARGET_WASM32_WASIP2_RUSTFLAGS": "", **env}
        result = self.just(recipe, env=environment)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.tool_calls(), ["bundle gadgets/alpha"])
        self.assertTrue((self.root / "target/bundled-gadgets/alpha.torchsnap").is_file())
        return self.flags.read_text().split("|")

    def test_the_gadgets_of_a_release_are_built_with_neutral_paths(self):
        gadget_flags, _ = self.staged_with("stage-release-gadgets", HOME="/home/builder")
        self.assertEqual(
            gadget_flags.split(),
            ["--remap-path-prefix=/home/builder=/home", f"--remap-path-prefix={self.root}=/torchsnap"])

    def test_flags_for_every_target_do_not_hide_those_of_the_gadgets(self):
        # Cargo takes RUSTFLAGS in place of the flags of a target.
        _, flags = self.staged_with("stage-release-gadgets", RUSTFLAGS="-C debuginfo=0")
        self.assertEqual(flags, "")

    def test_the_gadgets_of_every_other_build_get_no_flags(self):
        # Other flags would make cargo compile the gadgets again.
        self.assertEqual(self.staged_with("stage-bundled-gadgets"), ["", ""])


class BangDataTest(GadgetRecipesTest):
    """The bangs archive ships `bang.json` as the gadget's offline fallback,
    so bundling the gadget fetches a missing file first. The component
    does not need the file, so a build leaves it alone."""

    def setUp(self):
        super().setUp()
        for tool in ("curl", "jq"):
            if shutil.which(tool) is None:
                self.skipTest(f"{tool} is not installed")
        self.server = Server()
        self.addCleanup(self.server.close)
        self.gadget("app-torchsnap-bangs")
        self.bang_data = self.root / BANG_DATA

    def run_recipe(self, recipe):
        return self.just(recipe, "app-torchsnap-bangs", env={"TORCHSNAP_BANG_URL": self.server.url})

    def test_bundling_the_bangs_gadget_downloads_missing_bang_data_first(self):
        result = self.run_recipe("bundle-gadget")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(self.bang_data.read_text()), [BANG])
        self.assertEqual([state for _, state in self.recorded()], ["present"])
        self.assertEqual(self.tool_calls(), ["bundle gadgets/app-torchsnap-bangs"])

    def test_bundling_the_bangs_gadget_keeps_existing_bang_data(self):
        self.bang_data.parent.mkdir(parents=True)
        self.bang_data.write_text("[]")
        result = self.run_recipe("bundle-gadget")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.server.requests, 0)
        self.assertEqual(self.bang_data.read_text(), "[]")

    def test_a_failed_download_stops_the_bundle_before_the_tool_runs(self):
        self.server.status = 500
        self.assertNotEqual(self.run_recipe("bundle-gadget").returncode, 0)
        self.assertEqual(self.recorded(), [])

    def test_building_the_bangs_gadget_fetches_nothing(self):
        result = self.run_recipe("build-gadget")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.server.requests, 0)
        self.assertFalse(self.bang_data.exists())
        self.assertEqual(self.tool_calls(), ["build gadgets/app-torchsnap-bangs"])


if __name__ == "__main__":
    unittest.main()
