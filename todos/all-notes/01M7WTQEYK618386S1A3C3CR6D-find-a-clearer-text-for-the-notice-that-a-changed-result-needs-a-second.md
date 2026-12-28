---
title: "Find a clearer text for the notice that a changed result needs a second press"
kind: improvement
component: ui
status: needs-discussion
origin: request
tags: [ux, gpui-rewrite]
---
# Find a clearer text for the notice that a changed result needs a second press

When a result row or the inline view changed less than 400 ms before Enter or a slot key, the launcher does not run the action and shows the footer text "Changed, press again" (the dwell rule of the gadget rebuild). The maintainer finds that text not very self-explanatory and wants to discuss it again later (2026-11-20). Until then both cases use this text.

## What the text has to say

The user pressed Enter or a slot key, but the entry under the selection changed just before, so nothing ran; pressing again runs the entry now shown. It appears in the launcher's footer message line and is read by VoiceOver.

## Where it lives

- Rows and the inline view: the text is the constant `CHANGED_NOTICE` and the 400 ms the constant `CHANGE_DELAY`, both in `crates/torchsnap-app/src/windows/launcher/mod.rs`; `run` checks `changed_just_now` (rows by `rows_changed_at`, the inline view by `inline_changed_at`) and puts the text into `footer_line` as a warning. Tests in `tests.rs` and `inline_tests.rs` assert the literal text, and the screenshot references `launcher-changed-row-notice-light` and `-dark` show it, so a new wording changes the constant, those tests and the references.
- Views: step U4's dwell rule (architecture 9.6) shows the same footer line.

## Decisions

- 2026-11-20, maintainer: the text is the same for rows and the inline view; for now it stays "Changed, press again"; the wording itself is to be discussed again.

## Open question

Which wording replaces "Changed, press again"? Only the maintainer decides it.
