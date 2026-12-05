# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Static checks of the recipes, the CI workflow and the benchmark tools
# after the Tauri host and bun left the repository. The recipes need a
# Mac, a toolchain and minutes to run, so the checks read their text and
# ask `just` whether the Justfile still parses.

import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent

# `just --summary` lists a recipe marked `[macos]` only on macOS.
MACOS_RECIPES = "the bundle recipes are macOS-only ([macos] in just/bundle.just)"


def text(relative):
    return (REPO / relative).read_text()


def recipe_body(source, name):
    """The indented lines of recipe `name`, without the recipe line itself."""
    match = re.search(rf"^{re.escape(name)}\b[^\n]*:[^\n]*\n((?:[ \t]+[^\n]*\n|\n)+)", source, re.MULTILINE)
    assert match, f"recipe {name} not found"
    return match.group(1)


def just_summary():
    if shutil.which("just") is None:
        raise unittest.SkipTest("just is not installed")
    return subprocess.run(["just", "--summary"], cwd=REPO, capture_output=True,
                          text=True, check=True).stdout.split()


class FullcycleTest(unittest.TestCase):
    def test_fullcycle_ends_in_the_bundle_smoke_test(self):
        lines = [line.strip() for line in recipe_body(text("just/quality.just"), "fullcycle").splitlines()
                 if line.strip()]
        self.assertEqual(lines, ["just fmt-check", "just lint", "just check", "just test",
                                 "just bundle-smoke"])

    @unittest.skipUnless(sys.platform == "darwin", MACOS_RECIPES)
    def test_the_recipe_exists(self):
        self.assertIn("bundle-smoke", just_summary())


class VisualTestsFeatureTest(unittest.TestCase):
    """The visual tests' feature goes on the one workspace-wide pass.

    A second pass with `--package torchsnap-app --package torchsnap-ui`
    resolves the features of those two packages alone, so cargo builds
    much of the dependency graph once more for it. Nothing in the crates
    is compiled only without `visual-tests`, so the workspace pass with
    the feature on covers what both passes did.
    """

    VISUAL = "--features torchsnap-app/visual-tests,torchsnap-ui/visual-tests"

    def cargo_calls(self, recipe):
        body = recipe_body(text("just/rewrite.just"), recipe)
        return [line.strip() for line in body.splitlines() if line.strip().startswith("cargo")]

    def test_clippy_lints_the_workspace_in_one_pass_with_the_visual_tests(self):
        self.assertEqual(self.cargo_calls("lint-workspace-clippy"),
                         [f"cargo clippy --workspace --all-targets {self.VISUAL} -- -D warnings"])

    def test_the_compile_check_covers_the_workspace_in_one_pass_with_the_visual_tests(self):
        self.assertEqual(self.cargo_calls("check-workspace"),
                         [f"cargo check --workspace --all-targets {self.VISUAL}"])


class ReleaseLintTest(unittest.TestCase):
    """Release builds warn about code and imports that debug builds use."""

    def setUp(self):
        self.source = text("just/rewrite.just")

    def test_lint_workspace_includes_the_release_lint(self):
        match = re.search(r"^lint-workspace:([^\n]*)$", self.source, re.MULTILINE)
        self.assertIn("lint-workspace-release", match.group(1).split())

    def test_the_release_lint_denies_warnings_of_the_release_profile(self):
        body = recipe_body(self.source, "lint-workspace-release")
        self.assertIn("cargo clippy --workspace --release -- -D warnings", body)


class RustdocLintTest(unittest.TestCase):
    """`just lint` runs rustdoc over both Cargo workspaces with warnings denied.

    A stub `cargo` first on PATH records its working directory, its
    `RUSTDOCFLAGS` and its arguments, so the recipes run in a second
    without building anything. `rustc` stays the real one, since the
    gadget recipe asks it for the host triple.
    """

    def run_with_stub_cargo(self, recipe, extra_env=None):
        if shutil.which("just") is None:
            self.skipTest("just is not installed")
        with tempfile.TemporaryDirectory() as directory:
            log = pathlib.Path(directory) / "calls.log"
            stub = pathlib.Path(directory) / "cargo"
            stub.write_text(f'#!/bin/sh\necho "$PWD|$RUSTDOCFLAGS|$*" >> "{log}"\n')
            stub.chmod(0o755)
            env = {**os.environ, "PATH": f"{directory}:{os.environ['PATH']}", **(extra_env or {})}
            subprocess.run(["just", recipe], cwd=REPO, env=env, check=True, capture_output=True)
            return [line.split("|") for line in log.read_text().splitlines()]

    def host_triple(self):
        output = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
        return re.search(r"^host: (\S+)$", output, re.MULTILINE).group(1)

    def test_the_lint_aggregates_include_the_doc_recipes(self):
        workspace = re.search(r"^lint-workspace:([^\n]*)$", text("just/rewrite.just"), re.MULTILINE)
        self.assertIn("lint-workspace-docs", workspace.group(1).split())
        gadgets = re.search(r"^lint-gadgets:([^\n]*)$", text("just/quality.just"), re.MULTILINE)
        self.assertEqual(gadgets.group(1).split(), ["lint-gadgets-clippy", "lint-gadgets-docs"])
        lint = re.search(r"^lint:([^\n]*)$", text("just/quality.just"), re.MULTILINE)
        self.assertLessEqual({"lint-workspace", "lint-gadgets"}, set(lint.group(1).split()))

    def test_the_root_workspace_docs_build_with_warnings_denied(self):
        calls = self.run_with_stub_cargo("lint-workspace-docs")
        self.assertEqual(calls, [[str(REPO), "-D warnings", "doc --workspace --no-deps --document-private-items"]])

    def test_the_gadget_docs_build_for_the_host_with_warnings_denied(self):
        # `gadgets/.cargo/config.toml` defaults to wasm32-wasip2, so the
        # recipe names the host triple itself.
        calls = self.run_with_stub_cargo("lint-gadgets-docs")
        self.assertEqual(calls, [[str(REPO / "gadgets"), "-D warnings",
                                  f"doc --workspace --no-deps --document-private-items --target {self.host_triple()}"]])

    def test_rustdocflags_of_the_caller_do_not_weaken_the_gate(self):
        for recipe in ("lint-workspace-docs", "lint-gadgets-docs"):
            with self.subTest(recipe=recipe):
                calls = self.run_with_stub_cargo(recipe, {"RUSTDOCFLAGS": "--cap-lints allow"})
                self.assertEqual(calls[0][1], "-D warnings")

    def test_the_gadget_clippy_recipe_keeps_its_command(self):
        body = recipe_body(text("just/quality.just"), "lint-gadgets-clippy")
        self.assertIn("""cd gadgets && cargo clippy --workspace --all-targets --target "$(rustc -vV | sed -n 's|host: ||p')" -- -D warnings""",
                      body)

    def test_only_the_app_crates_allow_links_to_private_items(self):
        # The gadget SDK's public docs are what gadget authors read, so a
        # link there to a private item stays an error.
        # A crate that sets `workspace = true` takes the table of the root
        # manifest, `[workspace.lints.rustdoc]`.
        root = tomllib.loads(text("Cargo.toml"))
        for crate in ("core", "platform", "ui", "app"):
            with self.subTest(crate=crate):
                manifest = tomllib.loads(text(f"crates/torchsnap-{crate}/Cargo.toml"))
                lints = manifest["lints"]
                if lints.get("workspace"):
                    lints = root["workspace"]["lints"]
                self.assertEqual(lints["rustdoc"], {"private_intra_doc_links": "allow"})
        sdk = tomllib.loads(text("gadgets/gadget-sdk/Cargo.toml"))
        self.assertNotIn("rustdoc", sdk.get("lints", {}))


class GadgetBuildGateTest(unittest.TestCase):
    """The workspace tests run against a current build of every gadget.

    `torchsnap-core`'s interface gate and `tests/bundled_gadget_wasm.rs`
    load the components in `gadgets/target/wasm32-wasip2/release/` and
    `target/bundled-gadgets/`. A build from before a WIT change fails them,
    and with no build they skip, so the recipes that run them build and
    stage first and set `TORCHSNAP_REQUIRE_GADGET_BUILDS=1`.
    """

    # Each recipe, the command of its test run as the recipe names it, and
    # the arguments cargo gets for it.
    RECIPES = {"test-workspace": ("tools/nextest run --workspace",
                                  "nextest run --workspace --no-fail-fast"),
               "coverage-crates": ("cargo llvm-cov --workspace --no-report",
                                   "llvm-cov --workspace --no-report")}

    def dry_run(self, recipe):
        if shutil.which("just") is None:
            self.skipTest("just is not installed")
        result = subprocess.run(["just", "--dry-run", recipe], cwd=REPO, capture_output=True,
                                text=True, check=True)
        return result.stdout + result.stderr

    def env_seen_by_cargo(self, recipe):
        """Pairs of `TORCHSNAP_REQUIRE_GADGET_BUILDS` and the arguments of each cargo call of `recipe`.

        `--no-deps` leaves the gadget build out, so a stub `cargo` first on
        PATH answers every call without building anything.
        """
        if shutil.which("just") is None:
            self.skipTest("just is not installed")
        with tempfile.TemporaryDirectory() as directory:
            log = pathlib.Path(directory) / "calls.log"
            stub = pathlib.Path(directory) / "cargo"
            stub.write_text(f'#!/bin/sh\necho "$TORCHSNAP_REQUIRE_GADGET_BUILDS|$*" >> "{log}"\n')
            stub.chmod(0o755)
            env = {key: value for key, value in os.environ.items()
                   if key != "TORCHSNAP_REQUIRE_GADGET_BUILDS"}
            env["PATH"] = f"{directory}:{os.environ['PATH']}"
            subprocess.run(["just", "--no-deps", recipe], cwd=REPO, env=env, check=True,
                           capture_output=True)
            return [tuple(line.split("|", 1)) for line in log.read_text().splitlines()]

    def test_the_tests_build_and_stage_the_gadgets_first(self):
        build = 'just build-gadget "$name"'
        stage = 'tools/stage-bundled-archives "$stage" "${archives[@]}"'
        for recipe, (command, _) in self.RECIPES.items():
            with self.subTest(recipe=recipe):
                output = self.dry_run(recipe)
                self.assertIn(build, output)
                self.assertIn(stage, output)
                self.assertLess(output.index(build), output.index(command))
                self.assertLess(output.index(stage), output.index(command))

    def test_the_tests_require_the_gadget_builds(self):
        for recipe, (_, arguments) in self.RECIPES.items():
            with self.subTest(recipe=recipe):
                calls = self.env_seen_by_cargo(recipe)
                self.assertIn(("1", arguments), calls)

    # nextest runs no doctests, so the recipe runs them with cargo after it.
    def test_the_workspace_tests_run_the_doctests_after_nextest(self):
        calls = [arguments for _, arguments in self.env_seen_by_cargo("test-workspace")]
        self.assertEqual(calls, ["nextest run --workspace --no-fail-fast", "test --workspace --doc"])

    def test_just_test_runs_the_workspace_tests(self):
        aggregate = re.search(r"^test:([^\n]*)$", text("just/quality.just"), re.MULTILINE)
        self.assertIn("test-workspace", aggregate.group(1).split())


class BundleSmokeTest(unittest.TestCase):
    def setUp(self):
        self.body = recipe_body(text("just/bundle.just"), "bundle-smoke")

    def test_it_builds_the_debug_binary(self):
        self.assertRegex(self.body, r"cargo build -p torchsnap-app --bin torchsnap")
        self.assertNotIn("--release", self.body)

    def test_it_stages_the_gadgets_before_the_build(self):
        # The gadget archives are compiled into the resources the bundle
        # tool copies, and the binary build does not need them.
        self.assertLess(self.body.index("just stage-bundled-gadgets"),
                        self.body.index("tools/bundle-app"))

    def test_it_assembles_below_target_without_touching_the_release_bundle(self):
        self.assertIn("target/bundle-smoke", self.body)
        self.assertNotIn("{{ BUNDLE_OUT }}", self.body)

    def test_it_verifies_the_bundle_unsigned(self):
        verify = self.body[self.body.index("tools/verify-bundle"):]
        self.assertNotIn("--signed", verify)
        self.assertNotIn("--stapled", verify)

    def test_it_runs_after_assembly(self):
        self.assertLess(self.body.index("tools/bundle-app"), self.body.index("tools/verify-bundle"))

    def test_the_version_comes_from_the_app_crate(self):
        self.assertRegex(self.body, r'select\(\.name == "torchsnap-app"\)')

    def test_the_deployment_target_comes_from_the_min_macos_file(self):
        # verify-bundle compares the binary's minos with this file.
        self.assertRegex(self.body, r"MACOSX_DEPLOYMENT_TARGET=.*packaging/macos/min-macos")


class NoDeletedToolingTest(unittest.TestCase):
    def test_no_recipe_file_names_tauri_bun_or_a_gpui_twin(self):
        # release.just keeps TAURI_SIGNING_PRIVATE_KEY_PASSWORD as an
        # accepted name of the password variable of existing release.env files.
        for path in sorted((REPO / "just").glob("*.just")) + [REPO / "Justfile"]:
            source = path.read_text()
            if path.name == "release.just":
                source = source.replace("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", "")
            with self.subTest(path=path.name):
                self.assertNotRegex(source, r"(?i)tauri|\bbun\b|src-tauri|node_modules")
                self.assertNotRegex(source, r"-gpui\b")

    def test_no_tool_is_a_bun_script(self):
        for path in sorted((REPO / "tools").iterdir()):
            if path.is_file():
                first = path.read_bytes().split(b"\n", 1)[0]
                with self.subTest(path=path.name):
                    self.assertNotIn(b"bun", first)


class RemovedToolsTest(unittest.TestCase):
    """The Tauri bundle's plist check is replaced by `check_plist` in `tools/verify-bundle`."""

    def test_the_tauri_plist_check_is_gone(self):
        self.assertFalse((REPO / "tools/verify-bundle-plist").exists())

    def test_nothing_names_it(self):
        for relative in ("tools/verify-bundle", "docs/adr/0018-distribute-gadgets-as-archives-bundled-or-installed-through-a-review-queue.md"):
            with self.subTest(file=relative):
                self.assertNotIn("verify-bundle-plist", text(relative))

    @unittest.skipUnless(sys.platform == "darwin", MACOS_RECIPES)
    def test_adr_18_names_the_recipe_that_exists(self):
        adr = text("docs/adr/0018-distribute-gadgets-as-archives-bundled-or-installed-through-a-review-queue.md")
        self.assertNotIn("just verify-bundle", adr)
        self.assertIn("bundle-verify", just_summary())


class InstallTest(unittest.TestCase):
    def setUp(self):
        self.source = text("just/install.just")

    def test_install_makes_the_assets_and_fetches_both_workspaces(self):
        self.assertRegex(self.source,
                         r"(?m)^install: assets install-crates install-cargo-about install-nextest$")
        body = recipe_body(self.source, "install-crates")
        self.assertIn("cargo fetch --locked --manifest-path Cargo.toml", body)
        self.assertIn("cargo fetch --locked --manifest-path gadgets/Cargo.toml", body)


    def test_install_crates_fetches_with_the_lock_so_drift_fails_the_setup(self):
        # A `Cargo.toml` change committed without its `Cargo.lock` change
        # must fail `just install`, in CI and locally, instead of cargo
        # rewriting the lock on the runner. A stub `cargo` records its
        # arguments; the real one would need the network.
        if shutil.which("just") is None:
            self.skipTest("just is not installed")
        with tempfile.TemporaryDirectory() as directory:
            log = pathlib.Path(directory) / "calls.log"
            stub = pathlib.Path(directory) / "cargo"
            stub.write_text(f'#!/bin/sh\necho "$@" >> "{log}"\n')
            stub.chmod(0o755)
            env = {**os.environ, "PATH": f"{directory}:{os.environ['PATH']}"}
            subprocess.run(["just", "install-crates"], cwd=REPO, env=env, check=True, capture_output=True)
            calls = log.read_text().splitlines()
        self.assertEqual(calls, ["fetch --locked --manifest-path Cargo.toml",
                                 "fetch --locked --manifest-path gadgets/Cargo.toml"])

    def install_nextest_calls(self, with_nextest):
        """The cargo calls of `just install-nextest`, on a PATH of only the
        system directories and a stub `cargo`, plus a stub
        `cargo-nextest` when `with_nextest` holds."""
        just = shutil.which("just")
        if just is None:
            self.skipTest("just is not installed")
        with tempfile.TemporaryDirectory() as directory:
            log = pathlib.Path(directory) / "calls.log"
            log.touch()
            names = ["cargo", "cargo-nextest"] if with_nextest else ["cargo"]
            for name in names:
                stub = pathlib.Path(directory) / name
                stub.write_text(f'#!/bin/sh\necho "{name} $*" >> "{log}"\n')
                stub.chmod(0o755)
            env = {**os.environ, "PATH": f"{directory}:/usr/bin:/bin"}
            subprocess.run([just, "install-nextest"], cwd=REPO, env=env, check=True, capture_output=True)
            return log.read_text().splitlines()

    def test_install_nextest_builds_cargo_nextest_when_none_is_on_path(self):
        self.assertEqual(self.install_nextest_calls(with_nextest=False),
                         ["cargo install --locked cargo-nextest"])

    def test_install_nextest_keeps_a_cargo_nextest_from_elsewhere(self):
        self.assertEqual(self.install_nextest_calls(with_nextest=True), [])


class DoctorTest(unittest.TestCase):
    def setUp(self):
        self.source = text("just/doctor.just")

    def test_cargo_about_is_not_filed_under_release_only(self):
        # `just fullcycle` ends in `bundle-smoke`, which needs the pinned cargo-about.
        release = self.source.index('echo "Release')
        self.assertNotIn("check cargo-about", self.source[release:])
        self.assertRegex(self.source, r"check cargo-about\s")

    def doctor_with_cargo_about(self, version_line):
        """The output of `just doctor` with a stub `cargo-about` first on PATH."""
        if shutil.which("just") is None:
            self.skipTest("just is not installed")
        with tempfile.TemporaryDirectory() as directory:
            stub = pathlib.Path(directory) / "cargo-about"
            stub.write_text(f"#!/bin/sh\necho '{version_line}'\n")
            stub.chmod(0o755)
            env = {**os.environ, "PATH": f"{directory}:{os.environ['PATH']}"}
            return subprocess.run(["just", "doctor"], cwd=REPO, capture_output=True,
                                  text=True, env=env)

    def test_it_fails_on_a_cargo_about_other_than_the_pinned_one(self):
        pin = text("packaging/licences/cargo-about-version").strip()
        result = self.doctor_with_cargo_about("cargo-about 0.0.1")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(f"need {pin}", result.stdout)
        self.assertIn("just install-cargo-about", result.stdout)

    def test_it_accepts_the_pinned_cargo_about(self):
        pin = text("packaging/licences/cargo-about-version").strip()
        result = self.doctor_with_cargo_about(f"cargo-about {pin}")
        self.assertNotIn(f", need {pin}", result.stdout)

    def bash_major(self, path):
        """The major version of the bash at `path`, from its own variable."""
        result = subprocess.run([path, "-c", "echo ${BASH_VERSINFO[0]}"],
                                capture_output=True, text=True)
        return int(result.stdout.strip()) if result.returncode == 0 else None

    def doctor_with_bash(self, bash_path):
        """The output of `just doctor` with `bash_path` as the bash first on PATH.

        The recipe starts with `#!/usr/bin/env bash`, so it runs under the
        bash that PATH finds first and reads its own `BASH_VERSINFO`. A
        symlink named `bash` in a directory at the front of PATH puts a
        real bash there.
        """
        if shutil.which("just") is None:
            self.skipTest("just is not installed")
        with tempfile.TemporaryDirectory() as directory:
            (pathlib.Path(directory) / "bash").symlink_to(bash_path)
            env = {**os.environ, "PATH": f"{directory}:{os.environ['PATH']}"}
            return subprocess.run(["just", "doctor"], cwd=REPO, capture_output=True,
                                  text=True, env=env)

    def find_bash(self, wanted):
        """A bash on this machine for which `wanted(major)` holds, or a skip."""
        candidates = ["/bin/bash", "/usr/bin/bash", shutil.which("bash")]
        for candidate in candidates:
            if candidate and os.path.exists(candidate):
                major = self.bash_major(candidate)
                if major is not None and wanted(major):
                    return candidate
        self.skipTest("no bash of the needed version on this machine")

    def test_it_fails_on_a_bash_older_than_5(self):
        result = self.doctor_with_bash(self.find_bash(lambda major: major < 5))
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertRegex(result.stdout, r"✗\x1b\[0m\s+bash\s")
        self.assertNotRegex(result.stdout, r"✓\x1b\[0m\s+bash\s")
        self.assertRegex(result.stdout, r"found bash [0-9.]+\S*, need bash 5 or newer")
        self.assertIn("brew install bash", result.stdout)

    def test_it_accepts_bash_5_and_newer(self):
        result = self.doctor_with_bash(self.find_bash(lambda major: major >= 5))
        self.assertRegex(result.stdout, r"✓\x1b\[0m\s+bash\s+bash [0-9]")
        self.assertNotRegex(result.stdout, r"✗\x1b\[0m\s+bash\s")

    def test_it_checks_what_the_release_needs(self):
        for tool in ("uv", "shellcheck", "python3"):
            with self.subTest(tool=tool):
                self.assertRegex(self.source, rf"check {tool}\s")
        self.assertIn("xcodebuild -version", self.source)

    def test_it_checks_the_metal_toolchain(self):
        self.assertIn("xcrun metal", self.source)
        self.assertIn("xcodebuild -downloadComponent MetalToolchain", self.source)

    def test_it_checks_no_deleted_tool(self):
        self.assertNotRegex(self.source, r"(?i)tauri|check bun\b|pnpm|node")


class CleanTest(unittest.TestCase):
    def setUp(self):
        self.body = recipe_body(text("just/maintenance.just"), "clean")

    def test_it_removes_both_workspaces_and_the_release_outputs(self):
        self.assertIn("cargo clean\n", self.body)
        self.assertIn("rm -rf gadgets/target", self.body)
        for path in ("target/bundle", "target/bundle-smoke", "target/release-dist", "target/bundled-gadgets"):
            with self.subTest(path=path):
                self.assertIn(path, self.body)

    def test_it_leaves_no_frontend_outputs(self):
        self.assertNotRegex(self.body, r"node_modules|src-tauri|(?<!-)\bdist\b")


class AssetsRecipesTest(unittest.TestCase):
    def setUp(self):
        self.source = text("just/assets.just")

    def test_no_recipe_refers_to_the_removed_icon_pipeline(self):
        self.assertNotIn("asset-app-icons", self.source)
        self.assertNotIn("icon.icns", self.source)

    def test_the_assets_aggregate_holds_what_install_needs(self):
        self.assertRegex(self.source, r"(?m)^assets: asset-timezone-data asset-tray-icon asset-bang-data$")


class BenchmarkToolsTest(unittest.TestCase):
    def test_bench_memory_builds_with_just_bundle_and_reads_the_bundle_of_target(self):
        source = text("tools/bench-memory")
        self.assertIn("just bundle", source)
        self.assertIn('APP_BUNDLE="$PROJECT_DIR/target/bundle/Torchsnap.app"', source)
        self.assertNotRegex(source, r"(?i)tauri|\bbun\b|src-tauri")

    def test_bench_memory_has_no_stage_gadgets_flag_since_the_build_stages(self):
        # `just bundle` always stages the bundled gadgets (ADR 31).
        self.assertNotIn("--stage-gadgets", text("tools/bench-memory"))

    def test_the_gadget_phase_queries_a_bundled_wasm_gadget(self):
        source = text("tools/bench-memory")
        self.assertNotIn("hello-world", source)
        self.assertNotIn('"uni"', source)
        self.assertIn("calculator", source)

    def test_bench_speed_defaults_to_the_bundle_of_target(self):
        source = text("tools/bench-speed")
        self.assertIn('"target/bundle/Torchsnap.app"', source)
        self.assertNotIn("src-tauri", source)

    def test_memsnap_describes_no_webkit_children(self):
        self.assertNotRegex(text("tools/memsnap"), r"(?i)webkit")


class CiWorkflowTest(unittest.TestCase):
    def setUp(self):
        self.source = text(".github/workflows/ci.yml")

    def test_there_is_no_bun_and_no_tauri(self):
        self.assertNotRegex(self.source, r"(?i)\bbun\b|tauri")

    def test_the_cache_covers_the_root_and_the_gadget_workspace(self):
        self.assertRegex(self.source, r"workspaces: \|\n\s+\.\n\s+gadgets\n")

    def test_the_job_uses_no_secrets(self):
        self.assertNotRegex(self.source, r"\$\{\{\s*secrets\.")

    def test_fullcycle_runs_in_one_job_on_one_macos_runner(self):
        self.assertEqual(self.source.count("runs-on: macos-latest"), 1)
        self.assertEqual(self.source.count("- run: just fullcycle"), 1)

    def test_the_jobs_are_fullcycle_and_the_cross_platform_check(self):
        jobs = re.findall(r"^  ([a-z-]+):\n    (?:#.*\n    )*(?:if|runs-on|strategy)", self.source, re.MULTILINE)
        self.assertEqual(jobs, ["fullcycle", "portable"])

    def test_the_cross_platform_check_compiles_core_and_platform_on_linux_and_windows(self):
        self.assertRegex(self.source, r"os: \[ubuntu-latest, windows-latest\]")
        match = re.search(r"cargo check --locked --tests ((?:-p [\w-]+ ?)+)", self.source)
        self.assertIsNotNone(match, "the portable job has no cargo check")
        packages = re.findall(r"-p ([\w-]+)", match.group(1))
        self.assertIn("torchsnap-core", packages)
        self.assertIn("torchsnap-platform", packages)
        # `just check-portable` checks the same crates from one machine.
        recipe = recipe_body(text("just/quality.just"), "check-portable")
        self.assertIn(match.group(1).strip(), recipe)

    def test_just_install_runs_before_fullcycle_and_installs_cargo_about(self):
        # `just install` runs `install-cargo-about`, so no step of its own is left.
        self.assertNotIn("install-cargo-about", self.source)
        self.assertLess(self.source.index("- run: just install"), self.source.index("- run: just fullcycle"))

    def test_it_installs_what_the_recipes_call(self):
        self.assertRegex(self.source, r"brew install .*imagemagick")
        self.assertRegex(self.source, r"brew install .*jq")
        self.assertRegex(self.source, r"brew install .*shellcheck")
        self.assertRegex(self.source, r"tool: .*uv")

    def test_no_release_step_runs_in_ci(self):
        self.assertNotRegex(self.source, r"release-build|release-publish|notarize|sign-bundle|APPLE_")


class FontLicenseTest(unittest.TestCase):
    def test_the_bundle_ships_the_ofl_text_of_the_embedded_fonts(self):
        manifest = text("packaging/macos/resources.manifest")
        self.assertRegex(manifest, r"(?m)^crates/torchsnap-ui/assets/fonts/LICENSE\.txt\s+licenses/Inter-OFL\.txt$")
        required = text("packaging/macos/required-resources.txt").split()
        self.assertIn("licenses/Inter-OFL.txt", required)

    def test_the_license_source_holds_the_ofl(self):
        self.assertIn("SIL OPEN FONT LICENSE Version 1.1", text("crates/torchsnap-ui/assets/fonts/LICENSE.txt"))


class GeistMonoLicenseTest(unittest.TestCase):
    def test_the_bundle_ships_the_ofl_text_of_geist_mono(self):
        manifest = text("packaging/macos/resources.manifest")
        self.assertRegex(manifest, r"(?m)^crates/torchsnap-ui/assets/fonts/GeistMono-OFL\.txt\s+licenses/GeistMono-OFL\.txt$")
        required = text("packaging/macos/required-resources.txt").split()
        self.assertIn("licenses/GeistMono-OFL.txt", required)

    def test_the_licence_source_is_the_ofl_of_the_geist_project(self):
        licence = text("crates/torchsnap-ui/assets/fonts/GeistMono-OFL.txt")
        self.assertIn("SIL OPEN FONT LICENSE Version 1.1", licence)
        self.assertIn("Copyright 2024 The Geist Project Authors", licence)

    def test_the_notices_name_geist_mono_with_version_source_and_licence(self):
        notices = text("THIRD-PARTY-NOTICES")
        self.assertIn("crates/torchsnap-ui/assets/fonts/GeistMono-", notices)
        self.assertIn("Geist Mono 1.9.0", notices)
        self.assertIn("https://github.com/vercel/geist-font", notices)
        self.assertIn("Copyright 2024 The Geist Project Authors", notices)


class HeroiconsLicenseTest(unittest.TestCase):
    def test_the_bundle_ships_the_mit_text_of_the_embedded_icons(self):
        manifest = text("packaging/macos/resources.manifest")
        self.assertRegex(manifest, r"(?m)^crates/torchsnap-ui/assets/heroicons/LICENSE\s+licenses/Heroicons-MIT\.txt$")
        required = text("packaging/macos/required-resources.txt").split()
        self.assertIn("licenses/Heroicons-MIT.txt", required)

    def test_the_notices_name_heroicons_with_version_source_and_full_licence(self):
        notices = text("THIRD-PARTY-NOTICES")
        self.assertIn("crates/torchsnap-ui/assets/heroicons/", notices)
        self.assertIn("Heroicons v2.2.0", notices)
        self.assertIn("https://github.com/tailwindlabs/heroicons", notices)
        licence = text("crates/torchsnap-ui/assets/heroicons/LICENSE")
        indented = "\n".join(f"  {line}" if line else "" for line in licence.strip().splitlines())
        self.assertIn(indented, notices)


class ThirdPartyNoticesTest(unittest.TestCase):
    def test_the_bundle_ships_the_notices_file(self):
        manifest = text("packaging/macos/resources.manifest")
        self.assertRegex(manifest, r"(?m)^THIRD-PARTY-NOTICES\s+THIRD-PARTY-NOTICES$")
        required = text("packaging/macos/required-resources.txt").split()
        self.assertIn("THIRD-PARTY-NOTICES", required)


if __name__ == "__main__":
    unittest.main()
