---
title: "Let the tests of the built gadgets fail without a build instead of skipping behind a switch"
kind: chore
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, tooling]
---
# Let the tests of the built gadgets fail without a build instead of skipping behind a switch

The roughly two dozen tests that load the gadgets as built pass with a note on stderr when no build exists, and the environment variable `TORCHSNAP_REQUIRE_GADGET_BUILDS=1` turns that pass into a failure. Every recipe that counts sets the variable, two tests test the switch, a Python test checks that the recipes set it, and two places of the docs explain it. A plain failure that names the build command does the same job with none of that.

## Finding

- `crates/torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs`: `builds_required()` reads the variable, `skip_unbuilt(id, required)` asserts or prints "skipping", and the tests `a_gadget_without_a_build_fails_when_builds_are_required` and `a_gadget_without_a_build_skips_when_builds_are_not_required` test that helper. The gadget tests of the file go through it.
- `crates/torchsnap-gadget-runtime/src/interface_gate_tests.rs`, `every_built_workspace_gadget_loads_on_the_hosts_track`: reads the variable again and `continue`s over a gadget without a build.
- `crates/torchsnap-app/src/test_support/built_gadgets.rs`, `build_for_test` and `build_or_skip`: the app's tests that run a built gadget read the variable a third time and skip with a warning in the log.
- `crates/torchsnap-gadget-host/src/host_services_tests/built_gadget.rs`, `source_of`: reads the variable a fourth time and skips with a warning, so the host's tests of built gadgets pass without a build. It panics too once the variable is gone.
- `just/workspace.just` sets the variable on both lines of `test-workspace`, `just/quality.just` on `coverage-crates`; the lead's gate script exports it.
- `tools/tests/test_root_recipes.py`, `GadgetBuildGateTest` (about 60 lines): a stub cargo records the variable to prove the recipes set it.
- `docs/development.md`: a row of the environment table and the section "Gadget builds in the tests".

## Why it is worth less than it costs

The skip serves someone who runs plain `cargo test --workspace` on a checkout that never built a gadget and wants it green. That person gets two dozen passes that tested nothing. With the switch gone they get as many failures that say "run `just build-gadgets`", which is the truth, and `just test` builds the gadgets first anyway. A test that can pass without running is the riskier default: the variable exists only because the default is wrong for every run that matters.

## Proposal

Remove the variable. `skip_unbuilt` becomes a panic with today's message, `every_built_workspace_gadget_loads_on_the_hosts_track` asserts that each build exists, and `build_for_test` panics with the reason it logs today. Delete the two tests of the helper, `GadgetBuildGateTest.test_the_tests_require_the_gadget_builds`, the table row and the paragraph in `docs/development.md`, and the prefix on three recipe lines.

Keep the skip for `bang.json` (the bang list test in `bundled_gadget_wasm.rs`), which needs a download and is a different case, or make that one `#[ignore]` so the runner reports it as not run.

Alternative: mark these tests `#[ignore = "needs just build-gadgets"]` and let `test-workspace` pass `--run-ignored all`. Plain `cargo test` stays green and says "ignored" instead of "ok". That keeps a second mode, though one the runner shows.

What would be lost: a green plain `cargo test --workspace` on a checkout without gadget builds.

## Effort and risk

Small. Check `just test-affected` (it does not build gadgets first, its comment says so) and decide whether it should.

## To assess

- Does anybody rely on plain `cargo test --workspace` without `just build-gadgets`? `just test-affected` is the one recipe that runs these tests without building.

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Decide whether `just test-affected` builds the gadgets first.
