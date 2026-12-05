---
title: "State the crate dependency rules as one table of allowed edges instead of ban lists, allow lists and a gap check"
kind: refactor
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, testing, tooling]
---
# State the crate dependency rules as one table of allowed edges instead of ban lists, allow lists and a gap check

The architecture test that guards which crate may depend on which holds the same rule in three forms. Six leaf crates each carry a list of every other `torchsnap-*` crate as banned, a short "may use" list says the opposite for the same crates, and a gap check fails when a new crate is in neither. The crates of the core family have a fourth form, a table of allowed direct dependencies. That last form alone can carry every rule.

## Finding

`crates/torchsnap-architecture/tests/architecture/dependencies.rs` (1 092 lines):

- `CRATE_RULES` (lines 128-450): a `CrateRule { name, transitive_bans, direct_bans }` per crate. For `torchsnap-ui`, `torchsnap-gadget-ui`, `torchsnap-gadget-ui-host`, `torchsnap-gadget-sql`, `torchsnap-gadget-manifest`, `torchsnap-gadget-tool` and the kit, `transitive_bans` names 20 to 27 crates one by one. The file holds 321 lines that are a single `"torchsnap-...",` string.
- `UI_MAY_USE`, `MODEL_MAY_USE`, `SQL_RULES_MAY_USE`, `UI_HOST_MAY_USE`, `GADGET_TOOL_MAY_USE` (lines 480-496): the crates each of them may use, one to two names each.
- `rule_gaps` (lines 502-525): "a new crate is sorted into one of the two lists when it is added", so adding a crate to the workspace means adding its name to up to seven ban lists.
- `CORE_FAMILY_LAYERS` (lines 588-758): for each crate of the core family the `torchsnap-*` crates it may depend on directly; "a dependency that is not listed is a new edge that needs a decision".
- `"tauri*"` is banned in 13 rules. No crate of the workspace is named `tauri` any more; the only match in `Cargo.lock` is `tauri-winrt-notification`, which GPUI pulls on Windows and which the test has to explain away (line 17).
- 22 tests at the end feed hand-made graphs to prove each list catches its case.

## Why it is worth less than it costs

An allow list and a ban list over the same closed set of crates say the same thing twice, and the gap check exists only to keep the two in step. The price shows when a crate is added or renamed: the split of core into 13 crates had to touch every list. The form that already works for the core family needs one entry per crate and nothing else.

The transitive bans add one thing an allowed-edge table does not: they would catch a banned crate reached through a third-party dependency. Inside the workspace that cannot happen without a direct edge somewhere, which the table sees. For crates outside it, two or three global rules remain worth keeping (`gpui*` nowhere below the ui crate and the app, `objc2*` never direct outside the platform crate).

## Proposal

One table for every crate of both workspaces: crate, the `torchsnap-*` crates it may depend on directly, and whether it may link GPUI. A dependency not in a crate's row fails. Keep the few global bans for outside crates. Delete `CRATE_RULES`' per-crate name lists, the `*_MAY_USE` constants, `rule_gaps`, and the `tauri*` bans. The synthetic-graph tests shrink to one per kind of rule.

What would be lost: nothing that a direct-edge rule over the whole workspace does not also catch. `docs/development.md` and ADR 0073 [build the UI in GPUI and split the host into crates with a fixed layering] print the ban table and would print the edge table instead, which is also the picture Jakob asked for when he said he no longer knows how the crates fit together.

## Effort and risk

Small to medium, in one test file and two documents. The check to make: run the new table against the resolved graph and against each case the 22 tests build today, so no rule is dropped by accident.

## To assess

- Is there a rule in the current lists that is not a direct-edge rule (a crate allowed to reach another only through a third)?
- Should this wait for the crate-count investigation, which may change the set of crates?

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium.
- Holds partly on counts (276 single-string lines, 21 tests; 15 core-family rules share `CORE_FAMILY_BANS`). The table is also the crate picture Jakob asked for.
- Order after the crate-count investigation and 01M8MJN4F1, since both may change the crate set; drop the `tauri*` bans in the same step (also asked by 01M8MJTA2S).

## Relations

- Relates to: [Find out whether the workspace has too many crates, and draw how they fit together](01M8E9EFW954WCE1TR7R8MKENV-find-out-whether-the-workspace-has-too-many-crates-and-draw-how-they.md)

Found by Fable in the review of 2026-11-29 (simplification).
