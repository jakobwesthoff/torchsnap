---
title: "Remove the JSON serialization the host types kept from the Tauri IPC"
kind: refactor
component: gadget-host
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Remove the JSON serialization the host types kept from the Tauri IPC

Found in the simplification review of 2026-11-29. Many host types still derive `Serialize` with `rename_all = "camelCase"`, one has a hand-written `Serialize` impl and the manifest has a dual naming scheme, all for the JSON the React front end read over the Tauri IPC. In the GPUI app no production code serializes them: only tests do, and those tests pin a JSON shape nobody reads. This also answers the open question of item 9 of the naming survey (JSON field casing): for these types the answer is removal, not a casing rule.

## Finding

Read in the code on 2026-11-29 (`rg 'serde_json::to_'` over `crates/` and `gadgets/` outside tests finds no call on any of these types; the control protocol serializes its own types in `crates/torchsnap-control/src/snapshot.rs`, `handlers/info.rs`, `handlers/status.rs`):

- `crates/torchsnap-install/src/`: `review.rs` (10 derives, lines 34, 76, 118, 127, 163, 171, 179, 493, 502, 519), `queue.rs` (128, 137), `lib.rs` (114, 129, 140, 153; the comment at 128 still says "breaking the IPC contract"), `provenance.rs:21`, `pending.rs:77`, `decision.rs:35`, `intake.rs:19` (also `Deserialize`).
- `crates/torchsnap-host-api/src/commands/types.rs`: derives at 113, 347, 371, 455, 595, 641, the helper struct `SlotLabel` (317) and the hand-written `impl Serialize for EntryActions` (324), whose comment says "What the launcher receives per action"; the launcher now gets the Rust value through a channel.
- `crates/torchsnap-host-api/src/shortcuts.rs:45` (`ShortcutProblem`, with the custom `serialize_chain` at 64) and `frecency/mod.rs:118` (`FrecencyStats`).
- `crates/torchsnap-gadget-source/src/source.rs:58` (`GadgetSourceKind`, "Serialized as lowercase strings ... across the Tauri IPC boundary").
- `gadgets/gadget-manifest/src/lib.rs` (the block comment at 65-83: "`serialize` = JSON output (camelCase keys)", the dual `rename(deserialize = ..., serialize = ...)` attribute, and the hand-written `impl Serialize` for `GadgetId` (207) and `GadgetIcon` (284)), plus `Serialize` in `storage.rs`, `schedules.rs` and `permissions/*.rs`.
- Tests that pin the dead JSON: `crates/torchsnap-host-api/src/commands/types_scored_entry_tests.rs` and `types_result_source_tests.rs` (whole files), `shortcuts_tests.rs:199,235`, `crates/torchsnap-install/src/review_tests.rs:706,907,950`, `pending_tests.rs:201`, `intake_tests.rs:87`, `tests.rs:645`, `crates/torchsnap-gadget-source/src/source_tests.rs:33,53`, `crates/torchsnap-gadget-runtime/src/manifest/tests.rs:89,92`, `crates/torchsnap-gadget-host/src/tests.rs:262`.

## Why it is worth less than it costs

The case it served, a web front end reading these types as JSON, is gone with Tauri (ADR 0078 (build gadget UI from layout primitives) and the rewrite). What is left costs about 30 derives with rename attributes, two hand-written `Serialize` impls and one custom field serializer, a two-direction naming rule in the manifest crate that every new field has to follow, and a dozen tests that keep the shape alive. A reader takes the camelCase derive as a contract and keeps it when changing a type.

## Proposal

Remove `Serialize` (and `Deserialize` where only a test reads it) and the `rename_all` attributes from the types above, delete `SlotLabel`, `impl Serialize for EntryActions`, `serialize_chain`, the manifest's serialize half (`impl Serialize for GadgetId` and `GadgetIcon` if nothing else needs them) and the block comment, and delete or rewrite the tests that only pin JSON. Fix the stale IPC comments in `install/src/lib.rs` and `gadget-source/src/source.rs`. The compiler finds any real user: a type that a serialized type contains, or a generic `Serialize` bound.

Keep what is really written somewhere: `Deserialize` on manifest types (TOML input), settings values, the control protocol's own types, and anything persisted to disk (check `pending.rs` and `provenance.rs`, which looked in-memory only).

What breaks: nothing at run time if the compiler agrees; the naming refactor's item 9 shrinks to the types that are really serialized (control protocol, settings file).

## Effort and risk

Small to medium: mechanical removal across five crates, about a dozen tests deleted. Check `just check` across both workspaces (the SDK and gadgets use `gadget-manifest`), and that no tool under `tools/` serializes a manifest.

## To assess

- Does any tool, the SDK's test harness or a docs generator still serialize `Manifest` to JSON? (`rg` found none in `gadgets/` and `tools/`.)
- Fold this into item 9 of the naming refactor plan (`design/naming-refactor/plan.md` in the rewrite logbook, JSON field casing), or do it first so item 9 has less to rename?

Found by Opus in the review of 2026-11-29 (simplification).

## Decision

Jakob, 2026-11-29 night: done with step N9 of the naming plan
(logbook `design/naming-refactor/plan.md`), as an obvious case of the
renaming and doubled names that plan handles.

## Lead's pre-assessment (2026-11-30)

- Verdict: planned. Jakob folded it into step N9 of the naming plan (its Decision section). Not counted again here.
- Note for N9: 01M8MK6F1Q (install result structs) and 01M8MJRQ6H (the `GadgetSourceKind` comment) touch the same types; doing 01M8MK6F1Q first shrinks N9b.
