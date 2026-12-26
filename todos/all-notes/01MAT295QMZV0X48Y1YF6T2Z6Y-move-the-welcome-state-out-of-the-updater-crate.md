---
title: "Move the welcome state out of the updater crate"
kind: refactor
component: backend
status: needs-discussion
impact: low
origin: review
tags: [cleanup]
---
# Move the welcome state out of the updater crate

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

## Changes a decision

ADR 0033, crate table: `torchsnap-updates` holds "the updater and the welcome state". ADR 0039 says the welcome window's model holds `WelcomeState` of `torchsnap-updates`. An amending ADR would say that the welcome state lives in `torchsnap-app`.

`crates/torchsnap-updates/src/welcome.rs` (147 lines, 236 of tests) holds the first run welcome: its revision, the seen key, whether it may close and what finishing does. Its one tie to updates is that finishing writes `AUTOMATIC_CHECKS_KEY`. Only `torchsnap-app` uses it, and it has `src/welcome.rs` for the same subject. Nobody who looks for the welcome opens the updater.

## To decide

1. Move it into `torchsnap-app/src/welcome.rs` (or a module beside it) and import `torchsnap_updates::state::AUTOMATIC_CHECKS_KEY`. Its tests then build with GPUI, which is slower.
2. Move it into `torchsnap-base::settings`, which keeps the fast tests and needs the key moved down too.
3. Leave it.

Recommendation: 1, next to its only user. No lines are saved; the gain is that the crate holds what its name says.

Option 1 also touches the crate description and module list of `torchsnap-updates`, `start.rs`, `adapters/core.rs` and `windows/welcome/`.

Effort: small.
