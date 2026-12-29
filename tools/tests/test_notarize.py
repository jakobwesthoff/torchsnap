# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Tests for tools/notarize and the signing recipes of just/macos.just. A stub
# `xcrun` first on PATH stands in for Apple: it records its arguments
# and answers `notarytool submit` with the verdict the test asks for, so
# the credential and status logic runs without the notary service.

import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

import bundle_fixtures as fx

REPO = fx.REPO
NOTARIZE = REPO / "tools/notarize"

# The stub prints a verdict from STUB_STATUS and logs every call.
STUB_XCRUN = """#!/usr/bin/env bash
echo "$*" >> "$STUB_LOG"
if [ "$1 $2" = "notarytool submit" ]; then
    printf '{"id":"abc-123","status":"%s","message":"stub"}\\n' "$STUB_STATUS"
    # notarytool exits 0 for an Invalid verdict as well.
    exit 0
fi
if [ "$1 $2" = "notarytool log" ]; then
    echo "STUB NOTARY LOG for $3"
fi
exit 0
"""

API_KEY = {
    "APPLE_API_KEY": "KEYID",
    "APPLE_API_ISSUER": "issuer-uuid",
    "APPLE_API_KEY_PATH": "/nonexistent/AuthKey.p8",
}
APPLE_ID = {
    "APPLE_ID": "dev@example.com",
    "APPLE_PASSWORD": "app-specific",
    "APPLE_TEAM_ID": "TEAM123456",
}
DEVELOPER_ID = {"APPLE_SIGNING_IDENTITY": "Developer ID Application: Example (TEAM123456)"}


class StubbedCase(unittest.TestCase):
    def setUp(self):
        self.scratch = pathlib.Path(tempfile.mkdtemp(prefix="notarize-test-"))
        self.addCleanup(shutil.rmtree, self.scratch, ignore_errors=True)
        stubs = self.scratch / "stubs"
        stubs.mkdir()
        xcrun = stubs / "xcrun"
        xcrun.write_text(STUB_XCRUN)
        xcrun.chmod(0o755)
        self.log = self.scratch / "xcrun.log"
        self.log.touch()
        self.stubs = stubs

    def env(self, status="Accepted", **extra):
        """A clean environment: no APPLE_* variable of the real one."""
        env = {k: v for k, v in os.environ.items() if not k.startswith("APPLE_")}
        env["PATH"] = f"{self.stubs}:{env['PATH']}"
        env["STUB_LOG"] = str(self.log)
        env["STUB_STATUS"] = status
        # A release file of the machine must not reach these tests.
        env["TORCHSNAP_RELEASE_ENV"] = str(self.scratch / "no-release.env")
        env.update(extra)
        return env

    def calls(self):
        return self.log.read_text().splitlines()


class NotarizeTest(StubbedCase):
    def setUp(self):
        super().setUp()
        self.zip = self.scratch / "Torchsnap.zip"
        self.zip.write_bytes(b"zip")

    def notarize(self, *args, **env):
        return subprocess.run(
            [str(NOTARIZE), str(self.zip), *args],
            capture_output=True, text=True, env=self.env(**env),
        )

    def test_an_accepted_submission_succeeds(self):
        result = self.notarize(**DEVELOPER_ID, **API_KEY)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(self.calls()), 1)
        self.assertIn("notarytool submit", self.calls()[0])
        self.assertIn("--wait", self.calls()[0])
        self.assertIn("--output-format json", self.calls()[0])

    def test_the_api_key_is_passed_to_notarytool(self):
        self.notarize(**DEVELOPER_ID, **API_KEY)
        call = self.calls()[0]
        self.assertIn("--key /nonexistent/AuthKey.p8", call)
        self.assertIn("--key-id KEYID", call)
        self.assertIn("--issuer issuer-uuid", call)

    def test_an_apple_id_is_passed_to_notarytool(self):
        self.notarize(**DEVELOPER_ID, **APPLE_ID)
        call = self.calls()[0]
        self.assertIn("--apple-id dev@example.com", call)
        self.assertIn("--team-id TEAM123456", call)

    def test_the_api_key_wins_over_the_apple_id(self):
        self.notarize(**DEVELOPER_ID, **API_KEY, **APPLE_ID)
        self.assertNotIn("--apple-id", self.calls()[0])

    def test_a_rejected_submission_fails_and_prints_the_notary_log(self):
        result = self.notarize(status="Invalid", **DEVELOPER_ID, **API_KEY)
        self.assertEqual(result.returncode, 1)
        self.assertIn("was not accepted", result.stderr)
        self.assertIn("Invalid", result.stderr)
        self.assertIn("STUB NOTARY LOG for abc-123", result.stdout)
        self.assertTrue(any(c.startswith("notarytool log abc-123") for c in self.calls()))

    def test_a_rejected_submission_is_never_stapled(self):
        self.notarize("--staple", "Torchsnap.app", status="Invalid", **DEVELOPER_ID, **API_KEY)
        self.assertFalse(any("stapler" in c for c in self.calls()))

    def test_an_accepted_submission_staples_the_named_path(self):
        self.notarize("--staple", "Torchsnap.app", **DEVELOPER_ID, **API_KEY)
        self.assertEqual(self.calls()[-1], "stapler staple Torchsnap.app")

    def test_without_staple_nothing_is_stapled(self):
        self.notarize(**DEVELOPER_ID, **API_KEY)
        self.assertFalse(any("stapler" in c for c in self.calls()))

    def test_unparseable_output_counts_as_not_accepted(self):
        (self.stubs / "xcrun").write_text("#!/usr/bin/env bash\necho 'Error: no network'\nexit 1\n")
        result = self.notarize(**DEVELOPER_ID, **API_KEY)
        self.assertEqual(result.returncode, 1)
        self.assertIn("was not accepted", result.stderr)

    def test_no_credentials_skips_with_a_reason(self):
        result = self.notarize(**DEVELOPER_ID)
        self.assertEqual(result.returncode, 0)
        self.assertIn("no notarization credentials", result.stdout)
        self.assertEqual(self.calls(), [])

    def test_no_credentials_never_staples(self):
        self.notarize("--staple", "Torchsnap.app", **DEVELOPER_ID)
        self.assertEqual(self.calls(), [])

    def test_an_unset_identity_is_ad_hoc_and_skips(self):
        result = self.notarize(**API_KEY)
        self.assertEqual(result.returncode, 0)
        self.assertIn("ad-hoc", result.stdout)
        self.assertEqual(self.calls(), [])

    def test_an_explicit_ad_hoc_identity_skips(self):
        result = self.notarize(APPLE_SIGNING_IDENTITY="-", **API_KEY)
        self.assertEqual(result.returncode, 0)
        self.assertIn("ad-hoc", result.stdout)
        self.assertEqual(self.calls(), [])

    def test_a_half_set_api_key_fails_naming_the_missing_variable(self):
        partial = {"APPLE_API_KEY": "KEYID", "APPLE_API_ISSUER": "x"}
        result = self.notarize(**DEVELOPER_ID, **partial)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("APPLE_API_KEY_PATH", result.stderr)
        self.assertEqual(self.calls(), [])

    def test_a_half_set_apple_id_fails_naming_the_missing_variable(self):
        result = self.notarize(**DEVELOPER_ID, APPLE_ID="dev@example.com", APPLE_TEAM_ID="T")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("APPLE_PASSWORD", result.stderr)

    def test_a_missing_file_fails(self):
        self.zip.unlink()
        result = self.notarize(**DEVELOPER_ID, **API_KEY)
        self.assertEqual(result.returncode, 1)
        self.assertIn("does not exist", result.stderr)

    def test_no_file_argument_fails_with_usage(self):
        result = subprocess.run([str(NOTARIZE)], capture_output=True, text=True, env=self.env())
        self.assertEqual(result.returncode, 1)
        self.assertIn("usage", result.stderr)

    def test_two_files_are_refused(self):
        result = subprocess.run(
            [str(NOTARIZE), "a.zip", "b.zip"], capture_output=True, text=True, env=self.env()
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("only one file", result.stderr)

    def test_an_unknown_option_is_refused(self):
        result = self.notarize("--bogus")
        self.assertEqual(result.returncode, 1)
        self.assertIn("unknown option", result.stderr)

    def test_staple_without_a_path_is_refused(self):
        result = subprocess.run(
            [str(NOTARIZE), str(self.zip), "--staple"],
            capture_output=True, text=True, env=self.env(),
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("--staple needs a path", result.stderr)

    def test_the_credentials_never_reach_stdout_of_a_skipped_run(self):
        result = self.notarize(**API_KEY)
        self.assertNotIn("KEYID", result.stdout + result.stderr)


class EntitlementsTest(unittest.TestCase):
    def test_the_entitlements_are_the_two_of_adr_0017(self):
        import plistlib

        plist = plistlib.loads((REPO / "packaging/macos/Entitlements.plist").read_bytes())
        self.assertEqual(
            plist,
            {
                "com.apple.security.cs.disable-library-validation": True,
                "com.apple.security.cs.allow-unsigned-executable-memory": True,
            },
        )


@unittest.skipUnless(shutil.which("just") and shutil.which("codesign"), "needs just and codesign")
class SignRecipesTest(StubbedCase, fx.BundleCase):
    """Run the signing recipes of just/macos.just on a bundle of a stub binary."""

    def setUp(self):
        fx.BundleCase.setUp(self)
        StubbedCase.setUp(self)
        # `signed-bundle` ends in the app's `--check-helpers` mode, which a
        # stub passes by exiting 0.
        self.assemble_ok(binary=fx.compile_stub(self.scratch, exit_code=0))

    def just(self, recipe, *args, **env):
        # `--no-deps` keeps the recipe from building the real bundle.
        return subprocess.run(
            ["just", "--no-deps", "--set", "BUNDLE_OUT", str(self.out), recipe, *args],
            cwd=REPO, capture_output=True, text=True, env=self.env(**env),
        )

    def test_just_lists_the_two_recipes(self):
        summary = subprocess.run(
            ["just", "--summary"], cwd=REPO, capture_output=True, text=True, check=True
        ).stdout.split()
        for recipe in ("signed-bundle", "notarized-bundle"):
            self.assertIn(recipe, summary)

    def test_an_ad_hoc_signature_passes_the_signed_verification(self):
        signed = self.just("signed-bundle")
        self.assertEqual(signed.returncode, 0, signed.stderr)

    def test_the_signed_verification_runs_the_helper_check(self):
        self.assemble_ok(binary=fx.compile_stub(self.scratch, exit_code=1))
        signed = self.just("signed-bundle")
        self.assertNotEqual(signed.returncode, 0)
        self.assertIn("--check-helpers mode exits 1", signed.stdout + signed.stderr)

    def test_signing_carries_the_hardened_runtime_flag(self):
        self.just("signed-bundle")
        details = subprocess.run(
            ["codesign", "-d", "--verbose=2", str(self.app)], capture_output=True, text=True
        ).stderr
        self.assertIn("runtime", details)

    def test_notarized_bundle_skips_an_ad_hoc_bundle(self):
        self.just("signed-bundle")
        result = self.just("notarized-bundle", **API_KEY)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("ad-hoc", result.stdout)
        self.assertEqual(self.calls(), [])

    def test_notarized_bundle_submits_a_zip_and_staples_the_app(self):
        result = self.just("notarized-bundle", **DEVELOPER_ID, **API_KEY)
        self.assertEqual(result.returncode, 0, result.stderr)
        submit, staple = self.calls()
        self.assertRegex(submit, r"^notarytool submit \S+/Torchsnap\.zip ")
        self.assertEqual(staple, f"stapler staple {self.app}")

    def test_notarized_bundle_takes_the_notary_key_from_the_release_file(self):
        release_file = self.scratch / "release.env"
        release_file.write_text(
            "".join(f'{name}="{value}"\n' for name, value in {**DEVELOPER_ID, **API_KEY}.items())
        )
        result = self.just("notarized-bundle", TORCHSNAP_RELEASE_ENV=str(release_file))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("--key-id KEYID", self.calls()[0])

    def test_notarized_bundle_fails_on_a_rejection(self):
        result = self.just("notarized-bundle", status="Invalid", **DEVELOPER_ID, **API_KEY)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(any("stapler" in c for c in self.calls()))


@unittest.skipUnless(shutil.which("just") and sys.platform == "darwin", "needs just on macOS")
class DeveloperIdTest(StubbedCase):
    """`signed-dmg` fails before its build starts when no Developer ID is set.

    The recipe that does the signing and notarizing of the image is tested
    with the release recipes (`test_release_recipe.py`), which have the
    stand-ins for the tools it calls.
    """

    def just(self, recipe, **env):
        return subprocess.run(
            ["just", recipe], cwd=REPO, capture_output=True, text=True, env=self.env(**env),
        )

    def test_just_lists_the_dmg_recipes(self):
        summary = subprocess.run(
            ["just", "--summary"], cwd=REPO, capture_output=True, text=True, check=True
        ).stdout.split()
        for recipe in ("dmg", "signed-dmg"):
            self.assertIn(recipe, summary)

    def test_an_ad_hoc_identity_is_refused(self):
        result = self.just("require-developer-id")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("needs a Developer ID", result.stderr)

    def test_an_identity_of_the_environment_is_accepted(self):
        result = self.just("require-developer-id", **DEVELOPER_ID)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_an_identity_of_the_release_file_is_accepted(self):
        release_file = self.scratch / "release.env"
        release_file.write_text('APPLE_SIGNING_IDENTITY="Developer ID Application: Example (TEAM123456)"\n')
        result = self.just("require-developer-id", TORCHSNAP_RELEASE_ENV=str(release_file))
        self.assertEqual(result.returncode, 0, result.stderr)


class SignedDmgDependenciesTest(unittest.TestCase):
    def test_the_developer_id_is_checked_before_anything_is_built(self):
        recipes = (REPO / "just/macos.just").read_text()
        self.assertEqual(fx.recipe_dependencies(recipes, "signed-dmg")[0], "require-developer-id")


if __name__ == "__main__":
    unittest.main()
