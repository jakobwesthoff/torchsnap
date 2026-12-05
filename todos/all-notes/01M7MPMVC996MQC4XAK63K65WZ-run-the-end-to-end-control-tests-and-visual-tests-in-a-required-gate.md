---
title: "Run the end-to-end control tests and visual tests in a required gate"
kind: chore
component: project
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, testing, ci]
---
# Run the end-to-end control tests and visual tests in a required gate

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-1, at `542da996`). The only tests of the real binary, the 15 control-channel tests, are `#[ignore]`d and run only through `just test-control`, which no gate, CI step or written rule calls. A change that breaks launcher show and hide, the control socket or opening the settings window passes `just fullcycle` and CI.

## Scope

- `crates/torchsnap-app/tests/control.rs`: 15 tests with `#[ignore = "starts the app; run through just test-control"]` (single instance, show/hide, windows, status items). `tests/single_instance_processes.rs` is not ignored and runs normally.
- `just fullcycle` (`just/quality.just`, around line 189) is fmt-check, lint, check, test, bundle-smoke; `test` runs `cargo test --workspace`, which skips ignored tests.
- `test-control` (`just/rewrite.just`, around line 94) is called by no recipe and no CI step (`.github/workflows/ci.yml` runs `just fullcycle`). The relaxed gate decision of 2026-11-16 in the rewrite logbook names workspace tests, `just test-visual` and the tools unittest as the full list; test-control is in no written rule, and no merge-check log of the rewrite mentions it.
- How it already bit: the shown-count todo filed in the same review (control.rs expects `shownCount == 3` after hide/show cycles; the fade of ADR 0097 likely broke it) went unnoticed because nothing runs this suite.

## Done when

A named gate recipe (for example `just e2e` = `test-control` + `test-visual`) exists, CLAUDE.md and `docs/development.md` require it before every merge into the main line and before `release-build`, and `release-build` (or a rehearse recipe it depends on) runs it. Whether CI runs it on a macOS runner belongs to the open CI decision with Jakob (2026-11-17 asqr topic "CI push"). Check: break show handling, run `just fullcycle`: green today; the new gate must fail.
## Decisions

- 2026-11-17, Jakob (asqr 01M7MW23TDSZK6C3JAMVJR3XS7): "mach ein todos für den ci-job und das andere rufen wir hier dann erstmal weiter manuell auf, wenn wir es brauchen". This todo holds the CI job for later; it is not part of the current work and nothing is built for it now. Locally the control tests stay a manual `just test-control` run when needed, no VM. GitHub's macOS runners have a logged-in desktop session, but whether these tests (windows, global shortcuts) run there is unverified until the first run.

