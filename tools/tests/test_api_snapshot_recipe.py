# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for `just api-snapshot` of just/gadgets.just. The recipe runs for
# real, with `just`, in a scratch directory that holds a made-up contract
# and a made-up released copy; `cargo`, which runs the compatibility check,
# is a stub that logs its call and exits as the test says.

import filecmp
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parent.parent.parent
GADGETS_JUST = REPO / "just/gadgets.just"

CARGO_STUB = """\
#!/usr/bin/env bash
echo "cargo $*" >> "$STUB_LOG"
echo "env released=${TORCHSNAP_RELEASED_API-unset}" >> "$STUB_LOG"
echo "running ${STUB_TESTS_RUN:-1} tests"
echo "test result: ok. ${STUB_TESTS_RUN:-1} passed; 0 failed; 0 ignored; 0 measured; 90 filtered out"
exit "${STUB_CHECK_EXIT:-0}"
"""

# The live contract of the scratch repository, by path.
LIVE = {
    "gadgets/gadget-sdk/wit/torchsnap-gadget.wit": "package torchsnap:gadget@0.11.0;\n",
    "gadgets/gadget-sdk/wit/deps/host/host.wit": "package torchsnap:host@0.11.0;\n",
    "gadgets/gadget-ui-host/vocabulary.json": '{"level": 1}',
    "gadgets/gadget-ui-host/corpus/view-text.json": '{"kind": {"ts.text": {"text": "x"}}}',
    "gadgets/gadget-manifest/manifest-schema.json": '{"tables": {}}',
    "gadgets/gadget-manifest/tests/all-keys.toml": "# every key\n",
    "gadgets/alpha/manifest.toml": "# alpha\n",
    "gadgets/gadget-sdk/Cargo.toml": "# not a gadget\n",
    "crates/torchsnap-gadget-runtime/tests/fixtures/beta-gadget/manifest.toml": "# beta\n",
    "gadgets/gadget-sdk/tests/fixtures/gamma/manifest.toml": "# gamma\n",
    "gadgets/gadget-sdk/tests/fixtures/bundled-prefixes/listed/manifest.toml": "# nested\n",
    "gadgets/gadget-sdk/tests/fixtures/manifest-prefixes/manifest.toml": "# refused by design\n",
}

# The released copy before the snapshot, by path.
RELEASED = {
    "wit/torchsnap-gadget.wit": "package torchsnap:gadget@0.10.0;\n",
    "wit/old.wit": "an interface that is gone\n",
    "vocabulary.json": '{"level": 0}',
    "manifest-schema.json": "{}",
    "manifests/gone.toml": "# a manifest that is gone\n",
    "trees/gone.json": "a tree that is gone\n",
    "accepted-breaks.toml": "# the list\n",
    "README.md": "The README.\n",
}


def tree(root):
    """Every file below `root` with its text, by relative path."""
    return {
        str(path.relative_to(root)): path.read_text()
        for path in sorted(root.rglob("*"))
        if path.is_file()
    }


class ApiSnapshotTest(unittest.TestCase):
    def setUp(self):
        self.scratch = pathlib.Path(tempfile.mkdtemp(prefix="api-snapshot-test-"))
        self.addCleanup(shutil.rmtree, self.scratch, ignore_errors=True)
        self.repo = self.scratch / "repo"
        (self.repo / "just").mkdir(parents=True)
        shutil.copy(GADGETS_JUST, self.repo / "just/gadgets.just")
        (self.repo / "Justfile").write_text("import 'just/gadgets.just'\n")
        for name, text in LIVE.items():
            self.write(self.repo / name, text)
        self.release = self.repo / "gadgets/released-api"
        for name, text in RELEASED.items():
            self.write(self.release / name, text)
        self.stubs = self.scratch / "stubs"
        self.write(self.stubs / "cargo", CARGO_STUB)
        (self.stubs / "cargo").chmod(0o755)
        self.log = self.scratch / "calls.log"
        self.log.touch()

    @staticmethod
    def write(path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def snapshot(self, **env):
        environment = {
            **os.environ,
            "PATH": f"{self.stubs}:{os.environ['PATH']}",
            "STUB_LOG": str(self.log),
            **env,
        }
        return subprocess.run(
            ["just", "api-snapshot"], cwd=self.repo, capture_output=True, text=True, env=environment
        )

    def test_a_failing_check_refuses_and_leaves_both_sides_untouched(self):
        live_before, released_before = tree(self.repo / "gadgets/gadget-sdk"), tree(self.release)
        result = self.snapshot(STUB_CHECK_EXIT="1")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(tree(self.release), released_before)
        self.assertEqual(tree(self.repo / "gadgets/gadget-sdk"), live_before)
        self.assertEqual(
            [path.name for path in self.repo.glob("gadgets/*.stage.*")], [], "no staging directory is left"
        )

    def test_the_check_is_the_repository_test_against_the_current_copy(self):
        self.assertEqual(self.snapshot().returncode, 0)
        self.assertEqual(
            self.log.read_text().splitlines()[0],
            "cargo test -p torchsnap-core --test api_compatibility -- --exact "
            "tests::the_contract_is_compatible_with_the_released_copy",
        )

    def test_a_check_that_ran_no_test_refuses_and_leaves_the_copy_untouched(self):
        released_before = tree(self.release)
        result = self.snapshot(STUB_TESTS_RUN="0")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("exactly one test", result.stdout + result.stderr)
        self.assertEqual(tree(self.release), released_before)

    def test_a_released_copy_named_in_the_environment_does_not_redirect_the_check(self):
        self.assertEqual(self.snapshot(TORCHSNAP_RELEASED_API="/elsewhere").returncode, 0)
        self.assertIn("env released=unset", self.log.read_text().splitlines())

    def test_the_live_contract_replaces_the_wit_both_json_files_and_the_corpus(self):
        result = self.snapshot()
        self.assertEqual(result.returncode, 0, result.stderr)
        copy = tree(self.release)
        self.assertEqual(copy["wit/torchsnap-gadget.wit"], LIVE["gadgets/gadget-sdk/wit/torchsnap-gadget.wit"])
        self.assertEqual(copy["wit/deps/host/host.wit"], LIVE["gadgets/gadget-sdk/wit/deps/host/host.wit"])
        self.assertEqual(copy["vocabulary.json"], LIVE["gadgets/gadget-ui-host/vocabulary.json"])
        self.assertEqual(copy["manifest-schema.json"], LIVE["gadgets/gadget-manifest/manifest-schema.json"])
        self.assertNotIn("wit/old.wit", copy)
        self.assertNotIn("manifests/gone.toml", copy)
        self.assertNotIn("trees/gone.json", copy)
        self.assertEqual(copy["trees/view-text.json"], LIVE["gadgets/gadget-ui-host/corpus/view-text.json"])

    def test_the_corpus_holds_each_manifest_once_under_its_name(self):
        self.snapshot()
        corpus = sorted(name for name in tree(self.release) if name.startswith("manifests/"))
        self.assertEqual(
            corpus,
            [
                "manifests/all-keys.toml",
                "manifests/fixtures/beta-gadget.toml",
                "manifests/gadgets/alpha.toml",
                "manifests/sdk-fixtures/bundled-prefixes-listed.toml",
                "manifests/sdk-fixtures/gamma.toml",
            ],
        )

    def test_the_list_and_the_readme_stay_and_nothing_else_appears(self):
        self.snapshot()
        copy = tree(self.release)
        self.assertEqual(copy["accepted-breaks.toml"], RELEASED["accepted-breaks.toml"])
        self.assertEqual(copy["README.md"], RELEASED["README.md"])
        top = sorted({name.split("/")[0] for name in copy})
        self.assertEqual(
            top, ["README.md", "accepted-breaks.toml", "manifest-schema.json", "manifests", "trees", "vocabulary.json", "wit"]
        )

    def test_the_live_contract_set_matches_the_copy_the_snapshot_leaves(self):
        self.snapshot()
        live = self.scratch / "live"
        live.mkdir()
        subprocess.run(["just", "api-live-set", str(live)], cwd=self.repo, check=True, capture_output=True)
        comparison = filecmp.dircmp(live, self.release)
        self.assertEqual(comparison.left_only, [])
        self.assertEqual(sorted(comparison.right_only), ["README.md", "accepted-breaks.toml"])
        self.assertEqual(comparison.diff_files, [])


if __name__ == "__main__":
    unittest.main()
