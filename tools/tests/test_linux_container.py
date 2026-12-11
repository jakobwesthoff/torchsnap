# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/linux-container and the Containerfile it builds. The
# engine is a stub that records its command lines, so no image is built.

import json
import os
import pathlib
import stat
import subprocess
import sys
import tempfile
import tomllib
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
TOOL = REPO / "tools/linux-container"
CONTAINERFILE = (REPO / "packaging/linux/Containerfile").read_text()
JUSTFILE = (REPO / "Justfile").read_text()
RECIPE = (REPO / "just/linux-container.just").read_text()

STUB_ENGINE = """#!/usr/bin/env python3
import json, os, sys
with open(os.environ["STUB_LOG"], "a") as log:
    log.write(json.dumps(sys.argv[1:]) + "\\n")
sys.exit(int(os.environ.get("STUB_EXIT", "0")))
"""


class LinuxContainerToolTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = pathlib.Path(scratch.name)
        self.engine = self.scratch / "engine"
        self.engine.write_text(STUB_ENGINE)
        self.engine.chmod(self.engine.stat().st_mode | stat.S_IXUSR)
        self.log = self.scratch / "calls.jsonl"

    def run_tool(self, *arguments, **env):
        environment = {
            **os.environ,
            "TORCHSNAP_CONTAINER": str(self.engine),
            "STUB_LOG": str(self.log),
            **env,
        }
        result = subprocess.run(
            [sys.executable, str(TOOL), *arguments], capture_output=True, text=True, env=environment, timeout=30
        )
        calls = [json.loads(line) for line in self.log.read_text().splitlines()] if self.log.exists() else []
        return result, calls

    def test_the_image_is_built_before_the_recipe_runs(self):
        result, calls = self.run_tool("bundle")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([call[0] for call in calls], ["build", "run"])

    def test_the_build_gets_the_pins_of_the_repository(self):
        _, calls = self.run_tool("bundle")
        build = calls[0]
        with open(REPO / "rust-toolchain.toml", "rb") as handle:
            channel = tomllib.load(handle)["toolchain"]["channel"]
        about = (REPO / "packaging/licences/cargo-about-version").read_text().strip()
        self.assertIn(f"RUST_VERSION={channel}", build)
        self.assertIn(f"CARGO_ABOUT_VERSION={about}", build)
        self.assertIn("linux/amd64", build)

    def test_the_run_mounts_the_checkout_and_the_cache_volumes(self):
        _, calls = self.run_tool("bundle")
        run = calls[1]
        volumes = [run[i + 1] for i, word in enumerate(run) if word == "--volume"]
        self.assertIn(f"{REPO}:/src", volumes)
        self.assertIn("torchsnap-cargo-registry:/usr/local/cargo/registry", volumes)
        self.assertIn("torchsnap-cargo-target:/target", volumes)
        self.assertIn("TORCHSNAP_RELEASE_TARGET_DIR=/target", run)
        self.assertIn("label=disable", run)

    def test_the_run_gets_the_commit_time_for_equal_archives(self):
        _, calls = self.run_tool("tarball")
        head = subprocess.run(
            ["git", "log", "-1", "--format=%ct"], cwd=REPO, capture_output=True, text=True, check=True
        ).stdout.strip()
        self.assertIn(f"SOURCE_DATE_EPOCH={head}", calls[1])

    def test_the_recipes_follow_the_image_name(self):
        _, calls = self.run_tool("update-archive", "tarball")
        run = calls[1]
        self.assertEqual(run[-4:], ["torchsnap-linux-build", "just", "update-archive", "tarball"])

    def test_extra_mounts_and_variables_reach_the_run_only(self):
        _, calls = self.run_tool(
            "--mount", "/secret/release.env:/run/release.env:ro",
            "--env", "TORCHSNAP_RELEASE_ENV=/run/release.env",
            "bundle",
        )
        build, run = calls
        self.assertNotIn("/secret/release.env:/run/release.env:ro", build)
        self.assertIn("/secret/release.env:/run/release.env:ro", run)
        self.assertIn("TORCHSNAP_RELEASE_ENV=/run/release.env", run)

    def test_the_exit_status_of_the_recipe_is_passed_on(self):
        result, _ = self.run_tool("bundle", STUB_EXIT="3")
        self.assertNotEqual(result.returncode, 0)

    def test_a_missing_engine_is_reported(self):
        result, _ = self.run_tool("bundle", TORCHSNAP_CONTAINER="", PATH="/nonexistent")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("TORCHSNAP_CONTAINER", result.stderr)


class ContainerfileTest(unittest.TestCase):
    def test_the_pins_have_no_default_where_the_repository_holds_them(self):
        for name in ("RUST_VERSION", "CARGO_ABOUT_VERSION"):
            self.assertRegex(CONTAINERFILE, rf"(?m)^ARG {name}$")

    def test_every_downloaded_tool_is_checked_against_a_sha256(self):
        for name in ("APPIMAGETOOL", "TYPE2_RUNTIME"):
            self.assertRegex(CONTAINERFILE, rf"(?m)^ARG {name}_SHA256=[0-9a-f]{{64}}$")
            self.assertIn(f'"${{{name}_SHA256}}  ', CONTAINERFILE)
        self.assertEqual(CONTAINERFILE.count("sha256sum -c"), 2)

    def test_the_tools_the_recipes_call_are_installed(self):
        packages = CONTAINERFILE.split("apt-get install", 1)[1].split("&& rm", 1)[0]
        for package in ("jq", "file", "desktop-file-utils"):
            self.assertRegex(packages, rf"(?m)^\s+{package} \\$")
        self.assertIn("cargo install --locked cargo-about", CONTAINERFILE)


class LinuxContainerRecipeTest(unittest.TestCase):
    def test_the_recipe_is_imported_and_calls_the_tool(self):
        self.assertIn("import 'just/linux-container.just'", JUSTFILE)
        self.assertIn('tools/linux-container "$@"', RECIPE)

    def test_the_recipe_is_not_tied_to_an_operating_system(self):
        # A Mac runs it too, with Docker or podman.
        self.assertNotRegex(RECIPE, r"(?m)^\[(linux|macos)\]")


if __name__ == "__main__":
    unittest.main()
