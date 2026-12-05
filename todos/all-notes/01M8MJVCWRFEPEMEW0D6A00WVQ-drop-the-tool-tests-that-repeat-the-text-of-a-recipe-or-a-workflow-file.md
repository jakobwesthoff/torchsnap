---
title: "Drop the tool tests that repeat the text of a recipe or a workflow file"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, tooling]
---
# Drop the tool tests that repeat the text of a recipe or a workflow file

A good part of `tools/tests/` asserts that a `just` recipe, the CI workflow or a tool script contains a given line, or that a one-line recipe hands a given argument list to a stub `cargo`. The test then holds a second copy of the recipe. Every change of a recipe needs the same edit twice, and the copy proves nothing about whether the recipe works. The tests that run a tool or a recipe with logic against stubs are a different kind and stay.

## Finding

`tools/tests/` has 45 files, 9542 lines and about 750 tests (`Ran 746 tests in 28.8 s` in the logbook's fullcycle logs). The files that mirror text:

- `test_cutover_recipes.py` (618 lines, 66 tests, 19 commits on `gpui-rewrite`): its header says "the checks read their text". Examples:
  - `FullcycleTest.test_fullcycle_ends_in_the_bundle_smoke_test` asserts the five lines of `fullcycle` literally.
  - `VisualTestsFeatureTest`: `lint-workspace-clippy` equals `cargo clippy --workspace --all-targets --features ... -- -D warnings`, and the same for `check-workspace`.
  - `ReleaseLintTest`, `RustdocLintTest.test_the_gadget_clippy_recipe_keeps_its_command`, `InstallTest.test_install_makes_the_assets_and_fetches_both_workspaces`, `CleanTest`, `AssetsRecipesTest.test_the_assets_aggregate_holds_what_install_needs` (a regex for the whole dependency line), `BundleSmokeTest` (seven `assertIn`/`index` checks on the body of `bundle-smoke`, which `fullcycle` runs for real on every push).
  - `CiWorkflowTest` (nine tests): `ci.yml` contains `runs-on: macos-latest` once, `brew install` names three packages, the jobs are called `fullcycle` and `portable`.
- `test_bundle_recipe.py` (13 tests): "Static checks of just/bundle.just": the order of substrings in the recipe, `import 'just/bundle.just'` is in the Justfile, `just --summary` lists `bundle`.
- `test_test_selection_recipes.py` (12 tests): `just test-unit torchsnap-ui` calls `cargo test -p torchsnap-ui --lib`, for five recipes whose body is that one line, plus `test_just_lists_the_recipes` and `test_the_existing_test_recipes_stay`, which assert recipe names exist.
- `test_gadget_test_recipe.py`, `test_gadget_recipes.py` (the two build recipes), `test_release_recipe.py::RecipeTextTest` (14 tests, for example `hdiutil attach -readonly -nobrowse` is in the body, which `BuildHappyPathTest.test_the_dmg_is_mounted_read_only_and_detached_once` already checks by running the recipe against a stub).
- Smaller ones of the same kind: `test_generate_licences.py::test_both_bundle_recipes_generate_the_file_before_assembling`, `test_compose_acknowledgements.py::test_both_bundle_recipes_compose_it_after_the_crate_licences`, `test_nextest_tool.py`.

Not meant: `test_release_recipe.py` outside `RecipeTextTest` (about 100 tests that run `release-build` and `release-publish` in a scratch repository with stubs; the release is the one recipe that cannot be tried for real), `test_doctor_coverage.py` (walks the recipes to find tools `just doctor` misses), `test_api_snapshot_recipe.py`, and the tests of real tools (`verify-bundle`, `build-dmg`, `notarize`, `release-feed`, `with-lock`, `lint-shell`, `png-check`).

## Why it is worth less than it costs

The case a text mirror serves is an accidental edit of a recipe. A recipe is a few lines that a person changes on purpose, sees in the diff and runs. `fullcycle`, `lint`, `test`, `check` and `bundle-smoke` run on every push, so a broken one fails by itself; a mirror test of their text adds a second failure that says the text changed. For recipes that run rarely (`clean`, `install`, the selection recipes) the mirror cannot tell a correct change from a wrong one either, since it only knows the old text. The cost shows in the history: 19 commits of the branch had to edit `test_cutover_recipes.py` along with `just/`.

## Proposal

Delete the text-mirror tests listed above. Keep, per recipe, a test only where the recipe has logic worth a stub run: argument handling with spaces (`test-target`, `test-gadget`: one test each instead of four), an environment variable that must win (`RUSTDOCFLAGS`), an order that matters and that nothing else exercises.

For the one property many of these tests circle around, "the Justfile parses and every recipe a recipe calls exists", one test does it: `just --summary` succeeds and `just --dry-run fullcycle` (and the release recipes) resolves.

What would be lost: a red test when somebody removes `lint-workspace-release` from the `lint-workspace` line or `--locked` from `install-crates` without meaning to. Where such a line carries a decision (the release lint, `--locked`), the comment above the recipe already states it; a reviewer sees the diff.

## Effort and risk

Small to medium: deleting about 120 tests in six files and trimming three more. No product code. Risk is low; the recipes are untouched.

## To assess

- Which of the mirrored lines encode a decision Jakob wants guarded by more than a comment? `--locked` in `install-crates` and the release lint are the candidates; a stub run that checks the one flag is enough for those.
- `CiWorkflowTest`: is any of its nine checks (no secrets in the job, one macOS runner because of paid minutes) worth keeping as a guard on `ci.yml`?
- The lead's full gate (`tools/checks/lead-full.sh`) does not run `just test-tools` at all. If the tool tests matter, it should; if nobody missed them, that says something about the mirror tests too.

## The same pattern in the gadgets' own tests

Added by Fable after reading the gadget tests. Four tests grep the gadget's own `manifest.toml` as text:

- `gadgets/hello-world/src/tests.rs`: `the_manifest_asks_for_no_inline_view` (`!manifest.contains("inline-view")`, line 143) and `the_manifest_grants_the_one_origin_the_fetch_needs` (the literal line `origins = ["https://example.com"]`, line 208).
- `gadgets/calculator/src/tests.rs`: `the_manifest_asks_for_the_inline_view` (splits the text at `[permissions]` by hand, line 441).
- `gadgets/template/src/tests.rs`: `the_manifest_asks_for_no_permission_the_pattern_does_not_need` (line 222).

The SDK's test harness reads the manifest with the host's parser and limits the fakes by its `[permissions]` (`gadgets/gadget-sdk/src/testing/manifest.rs`), so a missing origin already fails the test that fetches, and the calculator's inline test needs the permission to get its inline answer. The absence checks pin a five-line file against itself. `template` and `hello-world` are what a gadget author copies; these tests teach grepping one's own manifest. Remove the four.

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium.
- Holds (733 test functions in 45 files; the lead's gate script is in the logbook, not the repository, and `just test` does run `test-tools`). Keep one stub test for `--locked` and the release lint if Jakob wants those decisions guarded by more than a comment. Remove the four gadget tests that grep their own manifest.
