---
title: "Run the control and visual tests in a CI job"
kind: chore
component: project
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, testing, ci]
---
# Run the control and visual tests in a CI job

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-1, at `629b4af7`). The only tests of the real binary, the 15 control-channel tests, are `#[ignore]`d and run only through `just test-control`. No recipe and no CI step calls it, so a change that breaks launcher show and hide, the control socket or opening the settings window passes `just fullcycle` and CI. This todo is the later CI job that runs them. Nothing is built for it now.

## Scope

- `crates/torchsnap-app/tests/control.rs`: 15 tests (counted again 2026-11-20) with `#[ignore = "starts the app; run through just test-control"]` (single instance, show/hide, windows, status items). `tests/single_instance_processes.rs` is not ignored and runs normally.
- `just test-control` (`just/workspace.just`, around line 230) is called by no recipe and no CI step.
- `.github/workflows/ci.yml` runs `just fullcycle` with `NEXTEST_PROFILE: without-screenshots` (ADR 0055), which leaves the screenshot tests out and skips ignored tests. Once this job runs the screenshots, that profile goes from `ci.yml`.
- GitHub's macOS runners have a logged-in desktop session. Whether these tests (windows, global shortcuts) run there is unverified until the first run.

## Done when

A CI job runs `just test-control` and `just test-visual` on a macOS runner and fails when either fails. Check: break show handling, push, and the job must go red while `just fullcycle` stays green.

## Trial run first

Before the job is built, one manual run shows whether the references hold on GitHub's runners. A workflow with `workflow_dispatch` runs the visual tests without the `without-screenshots` profile on `macos-latest` and `ubuntu-latest` and uploads the diff images of failing screenshots as an artifact. The Linux runner needs a Vulkan driver for the offscreen renderer (`crates/torchsnap-ui/src/test_support/screenshot.rs:5-16`) and compares against `tests/references/linux/`. Starting the run needs a branch on GitHub, which needs Jakob's go to push.

## Open question

Whether CI runs the tests on a macOS runner belongs to the open CI decision with Jakob (2026-11-17 asqr topic "CI push").

## Decisions

- 2026-11-17, Jakob (asqr 01M7MW23TDSZK6C3JAMVJR3XS7): "mach ein todos für den ci-job und das andere rufen wir hier dann erstmal weiter manuell auf, wenn wir es brauchen". This todo holds the CI job for later; it is not part of the current work and nothing is built for it now. Locally the control tests stay a manual `just test-control` run when needed, no VM, and no gate is built, neither locally nor in the required checks.
- 2026-12-15, Jakob (asqr 01M9X5FW2EMKQ7MG1GMZBK5P0M): prepare the trial run of the visual tests on GitHub CI and try it the same evening.
