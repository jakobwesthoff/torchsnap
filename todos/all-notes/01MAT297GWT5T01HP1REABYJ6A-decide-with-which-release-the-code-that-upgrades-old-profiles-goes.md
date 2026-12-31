---
title: "Decide with which release the code that upgrades old profiles goes"
kind: investigation
component: backend
status: needs-discussion
impact: low
horizon: someday
origin: review
tags: [cleanup, migration]
---
# Decide with which release the code that upgrades old profiles goes

From the cleanup review of 2026-12-26, found by one reviewer and corrected while checking it in the code. Some code exists only for profiles of an older Torchsnap. Nothing says how long it stays. It is small, and the question is cheap to answer now and easy to forget.

## What is there

- The settings migrations `host_keys_0_16` and `gadget_keys_0_16` in `crates/torchsnap-base/src/settings/migrations/`, 159 lines and 263 of tests. For profiles written by 0.16. They run at every read of the file.
- The move of the gadget ids: `crates/torchsnap-base/src/renamed_gadgets.rs` and `crates/torchsnap-install/src/renamed_gadgets.rs` with their tests, with the refusal of the old ids in `gadget_loader.rs` and `decision.rs`. For profiles up to 0.18.0-beta.2, so for every user of 0.17.0. It runs at every start.
- The deletion of the old clipboard history: `crates/torchsnap-install/src/native_clipboard_history.rs` with its tests, called from `run_startup`. For profiles up to 0.19.0-beta.1, whose built-in history left `sql/clipboard.sqlite3` and `files/` in the state tree of the clipboard gadget. It runs at every start.
- The move of the usage history of the applications and the system settings to the hashed ids: migrations 2 and 3 in `crates/torchsnap-gadget-services/src/host_api/frecency/schema.rs`, with the SQL function `blake3` that `SqlStorage::open` registers (`register_blake3` in `crates/torchsnap-storage/src/sql_storage.rs`) and the feature `functions` of `rusqlite`, which only these use. For profiles up to 0.18.0. Each migration runs once per database. The two entries have to stay in the list as steps that do nothing: the database counts the migrations it has run, and `rusqlite_migration` refuses one that has run more than the list holds.

Three things look alike and are not part of this. What `tools/release-feed` and `tools/sign-update` write must stay readable for installed releases 0.12 to 0.16, which update through the Tauri plugin (`docs/releasing.md`, "The update archive and the feed"). The LaunchAgent format in `login_item.rs` is also what the app itself writes today. What our own feed parser accepts has a todo of its own.

## Changes a decision

ADR 0003 (Keep settings in one store that announces every change, and migrate old keys while the file is read) says how a migration is removed and not when. ADR 0072 (Give the gadgets of Torchsnap ids under its domain and move their state to the new ids once at start) says the move "runs at every start" and "The old ids stay refused", with no end.

- **What it costs today.** Little: a few hundred lines with their tests, and one more thing to respect in every change of the settings store or the gadget state.
- **What would be lost.** The feed offers only the newest release. A user who jumps from an old release past the end starts with default settings for the renamed keys and finds the gadgets' data unused under the old ids. The usage history of their applications and system settings no longer ranks anything. Without the deletion, the old clipboard history of such a user stays on disk with every copy in it, and nothing shows or removes it.
- **The amending ADR would say:** "Code that upgrades a profile of an older release names that release and stays until 1.0. The commit that prepares 1.0 deletes the settings migrations of 0.16, the gadget id move, the move of the usage history, the deletion of the old clipboard history and the refusal of the old ids. A migration written later names its last release when it is written." That ADR would amend ADR 122 too.

## To decide

1. An end at 1.0. I recommend it. It is a date everybody understands, and it is far enough away for users who update at all.
2. An end some months after 0.18.0. Earlier, with a larger chance to lose somebody's settings, for a small gain.
3. No end. Honest as well: the code is tested and works.

## The refusal of the old ids should stay

Without the move, a profile that never ran it keeps `gadget-home/<old id>/` and the gadget's settings under the old id. If the refusal went with the move, a gadget from elsewhere that takes an old id would pick up both. The refusal is short, so the option above would keep it and delete only the migrations, the move and the deletion of the old clipboard history.

## Decisions

- 2026-12-27: Parked. Jakob wants to discuss it later.

## Done when

The answer stands in an ADR, or this todo is dropped with option 3.

Effort: small.

## Relations

- Relates to: [Read only the feed form our release tool writes, not every form the Tauri updater accepted](01M8MJQX24SRRYZHJ6S1EPHXJX-read-only-the-feed-form-our-release-tool-writes-not-every-form-the.md), which does not depend on this answer

## Revisit when

Torchsnap 1.0 is being prepared.
