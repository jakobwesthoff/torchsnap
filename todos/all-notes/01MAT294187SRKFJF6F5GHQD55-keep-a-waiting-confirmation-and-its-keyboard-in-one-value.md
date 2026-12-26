---
title: "Keep a waiting confirmation and its keyboard in one value"
kind: refactor
component: ui
origin: review
tags: [cleanup, simplification]
---
# Keep a waiting confirmation and its keyboard in one value

The launcher keeps the question it asks before a destructive action in one field and the keyboard state of that dialog in another. The second is valid only while the first is set, and no type says so. This comes from the cleanup review of 2026-12-26. Two reviewers noted it, one of them in passing. It was read in the code and not tried.

## What is there now

`Launcher` in `crates/torchsnap-app/src/windows/launcher/mod.rs` has `confirm: Option<Confirmation>` and `confirm_keys: ConfirmKeys`. The default of `ConfirmKeys` builds a dialog from an empty element, only to have a value. About eight places set `confirm` to `None`, among them `start_search`, `open_view_with`, `close_view`, `click_confirm` and `paint_view`, and leave the old keys behind. `on_focus_lost` therefore checks `confirm` before it trusts the keys.

The functions that ask, answer and cancel (`ask`, `click_confirm`, `cancel_confirmation`, `confirm_view_action`, `confirmation_holds_on_painted`) are in `view.rs`, although `confirm.rs` exists and results use the same dialog.

## Target shape

```rust
struct WaitingConfirmation {
    question: Confirmation,
    keys: ConfirmKeys,
}
// Launcher
confirm: Option<WaitingConfirmation>,
```

`ConfirmKeys` loses its `Default`. The five functions move to `confirm.rs`.

## What to watch out for

`confirmation_drawn` stays a field of its own, since it has to outlive the question by a frame. Make the move of the functions a commit of its own, so that the change of the type can be read.

## Tests and done

`confirm_tests.rs`, `row_confirm_tests.rs` (which reads `confirm_keys`) and the confirmation tests in `view_session_tests.rs` (one sets `launcher.confirm` directly) hold the behaviour. It is done when `confirm_keys` is gone.

Effort: small.

## Relations

- Relates to: [Hold a view's actions back by the actionable's table entry instead of comparing subtrees of painted trees](01M8MK4PNC3MDWQMW46D0EGZ29-hold-a-views-actions-back-by-the-actionables-table-entry-instead-of.md), which changes what a confirmation compares. Do this one first, so that the code moves once.
- Relates to: [Give the launcher its services without options and drop the fields nothing reads](01MAT293FWJG0AA8F3GWAGBZWQ-give-the-launcher-its-services-without-options-and-drop-the-fields.md), which removes the unused `key` of `ConfirmTarget::ViewActionable`. Do that one first.
- Relates to: [Move the windows state and repeated patterns into shared models and components](01M8755VZ3A4HH7TKYNN7JTA7V-move-the-windows-state-and-repeated-patterns-into-shared-models-and.md), which lists the order of all cuts in the launcher.
