---
title: "Run the control tests in a CI job"
kind: chore
component: project
impact: high
status: needs-discussion
origin: review
tags: [gpui-rewrite, rewrite-review, testing, ci]
---
# Run the control tests in a CI job

The only tests of the real binary, the control-channel tests, are `#[ignore]`d and run only through `just test-control`. No recipe and no CI step calls it, so a change that breaks launcher show and hide, the control socket or opening the settings window passes `just fullcycle` and CI. Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-1, at `629b4af7`).

## Scope

- `crates/torchsnap-app/tests/control.rs`: tests with `#[ignore = "starts the app; run through just test-control"]` (single instance, show and hide, windows, status items). The recipe `test-control` in `just/workspace.just` exists on macOS only.
- GitHub's macOS runners have a logged-in desktop session. Whether these tests (windows, global shortcuts) run there is unverified until the first run.

## Open questions

- Do the control tests get a CI job of their own?

## Decisions

- 2026-11-17: the control tests stay a manual `just test-control` run when needed, with no VM and no local gate. This todo holds the CI job for later.
- 2026-12-22: the screenshot tests are not part of this todo. CI compares the Linux references as the general layout check, the detailed macOS comparison runs locally on a Mac (ADR 73).

## Done when

A CI job runs `just test-control` on a macOS runner and fails when it fails. Check: break show handling on a branch, and the job must go red while `just fullcycle` stays green.
