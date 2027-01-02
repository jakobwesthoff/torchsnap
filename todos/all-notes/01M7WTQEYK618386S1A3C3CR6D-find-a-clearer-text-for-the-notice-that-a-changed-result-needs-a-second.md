---
title: "Find a clearer text for the notice that a changed result needs a second press"
kind: improvement
component: ui
status: needs-discussion
origin: request
tags: [ux, gpui-rewrite]
---
# Find a clearer text for the notice that a changed result needs a second press

When a result row or the inline view changed less than 400 ms before Enter, a slot key or a click, the launcher does not run the action and shows the footer text "Changed, press again" (ADR 7). It runs the action at once when the user has typed or moved the selection since the change. The text is not very self-explanatory and is to be discussed again later (2026-11-20). Until then both cases use this text.

## What the text has to say

The user pressed Enter or a slot key, but the entry under the selection changed just before, so nothing ran; pressing again runs the entry now shown. It appears in the launcher's footer message line and is read by VoiceOver.

## Where it lives

- Rows and the inline view: the text is the constant `CHANGED_NOTICE` and the 400 ms the constant `CHANGE_DELAY`, both in `crates/torchsnap-app/src/windows/launcher/mod.rs`; `run_on_press` in `run_action.rs` checks `changed_just_now` (rows by `rows_changed_at`, the inline view by `inline_changed_at`) and puts the text into `footer_line` as a warning. Tests in `view_tests.rs` and `inline_tests.rs` assert the literal text, and the screenshot references `launcher-changed-row-notice-light` and `-dark` show it, so a new wording changes the constant, those tests and the references.
- Views: the 400 ms rule for launcher views (ADR 7) shows the same footer line.

## Decisions

- 2026-11-20: the text is the same for rows and the inline view; for now it stays "Changed, press again"; the wording itself is to be discussed again.

## Open question

Which wording replaces "Changed, press again"? Needs a decision.
