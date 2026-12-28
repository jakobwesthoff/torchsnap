---
title: "Keep the checks of the cargo workspaces in one place and drop the ones a build already makes"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, tooling]
---
# Keep the checks of the cargo workspaces in one place and drop the ones a build already makes

Rules about the cargo workspaces are checked in two systems. `crates/torchsnap-architecture` reads `cargo metadata` and the manifests in Rust. Four Python files under `tools/tests/` call `cargo metadata` again for rules of the same kind. Three of the Python checks guard a case that the next build or audit reports by itself.

## Finding

- `tools/tests/test_host_crate_types.py` (ADR 0033): `test_every_root_library_is_a_plain_rust_library` fails on a `cdylib` or `staticlib` in the root workspace, with the comment "would only add build time". `test_the_root_workspace_holds_the_app_crates_and_the_tools` compares the workspace members with the directories under `crates/` plus two tool names.
- `tools/tests/test_fixture_crates.py`: runs `cargo metadata` once per fixture crate, one process each, to show each resolves outside the root workspace. Its comment says the failure it guards is "the same error the recipe's build hits". `test_the_fixture_crates_are_found` asserts there are at least seven.
- `tools/tests/test_workspace_licences.py`: every package of both workspaces declares a licence, plus `test_the_tools_are_in_the_root_workspace`, which its comment calls a guard of the test above.
- `tools/tests/test_evalexpr_pin.py` (ADR 0036): the lock file holds exactly the pinned `evalexpr` and cargo reports MIT for it. This one guards a real licence risk.
- `crates/torchsnap-architecture/tests/architecture/dependencies.rs` and `manifests.rs` already load `cargo metadata` and every `Cargo.toml` of `gadgets/` for the dependency rules, with planted cases for each.

## Why it is worth less than it costs

A crate type other than `lib` in an app library is a one-line manifest change someone would make on purpose. A fixture crate that does not resolve fails `just build-test-fixtures` the first time it is built, which is the only time it matters. A package without a licence fails `just bundle-smoke`, whose licence collection (`cargo about`, ADR 0042) reads every crate. The checks cost little each, but they are a second home for workspace rules, in a second language, that a reader of the architecture crate does not know about.

## Proposal

- Drop `test_host_crate_types.py` and `test_fixture_crates.py`.
- Drop `test_workspace_licences.py` if `cargo about` in `bundle-smoke` fails on a package without a licence (check once by removing one); otherwise move the rule to `manifests.rs`.
- Move the `evalexpr` pin to `crates/torchsnap-architecture` next to the dependency rules, or keep it where it is and say in `docs/development.md` that workspace rules live in the architecture crate with this one exception.

What would be lost: the early, named failure for a `cdylib` and for an unresolvable fixture. Both then show as a build problem.

## Effort and risk

Small. If the fixtures move into one workspace (todo `01M8MJKY64E6PTHKVG2XJG0DAY`), `test_fixture_crates.py` loses its subject anyway.

## To assess

- Does `cargo about` (or `cargo deny`, if it is used) fail on a workspace package without a licence?
- Is a general rule wanted: repository rules about Rust code and manifests go to the architecture crate, `tools/tests/` tests tools?

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Keep the `evalexpr` licence pin (a real licence risk). Check once whether `cargo about` in `bundle-smoke` fails on a package without a licence before dropping `test_workspace_licences.py`.
