---
title: "Give the copy button a clipboard icon next to its label"
kind: improvement
component: ui
origin: review
tags: [ux, gpui-rewrite]
---
# Give the copy button a clipboard icon next to its label

The labelled `CopyButton` is a quiet text button ("Copy", "Copy details",
"Copy release notes"). Below a box it reads as plain text rather than a
button (reference `copy-button-default`, the update window). Jakob
decided on 2026-12-08 (asqr rounds 237 and 238) to show a clipboard
icon in front of the label.

## Where

`crates/torchsnap-ui/src/controls/copy_button.rs`. The button has two
forms: the labelled text button (`CopyButton::new`) and an icon-only form
(`CopyButton::icon`) whose clipboard icon turns into a check mark after a
copy. The labelled form gets the same icon in front of its label, and the
check mark with the copied label after a copy.

Users of the labelled form: `windows/update/body.rs` (notes and
details), `windows/console/rows.rs`, `windows/settings/install/modal.rs`,
`torchsnap-ui/src/controls/error_details.rs`, and the stories in
`base_controls.rs` and `shared_states.rs`.

## Done when

- Every labelled copy button shows the icon before its label, and the
  check mark while it shows its copied label.
- The references that show a copy button are recorded again on Linux and
  the Mac.
