---
title: "Name the remaining plain text in the GPUI windows for screen readers"
kind: improvement
component: ui
origin: review
tags: [accessibility, gpui-rewrite]
---
# Name the remaining plain text in the GPUI windows for screen readers

Most static text of the GPUI windows is readable by assistive technology since 2026-11-16. One string is still a plain string child, and the tests of two fixed strings do not show their node. GPUI draws a string child as text without an id, so a screen reader never sees it (`gpui/src/elements/text.rs`, `Text::new_inaccessible`). The fix is the helper in `crates/torchsnap-ui/src/a11y_text.rs`, keyed by the owner's id.

## Problem

Nothing here was checked with VoiceOver; it is all read in the code.

- The "waiting..." line of the shortcut recorder is a plain `div` child (`.child(self.text.waiting.clone())`) in `crates/torchsnap-ui/src/controls/shortcut_recorder.rs`, around line 384, with no node of its own in that block. Whether a parent node announces it is not confirmed.
- The tests for the two strings already moved to `a11y_text::text` (the empty note on the Gadgets page, `crates/torchsnap-app/src/windows/settings/pages/gadgets.rs` around line 1046, and the drop-zone hint, `crates/torchsnap-app/src/windows/settings/install/bars.rs` around line 144) assert the text only. Neither shows the node's role and label.

## Suggested fix

Find out whether a parent announces the recorder line. If not, use `a11y_text` for it, with an id built from the owner's id. Never write the id in a shared function as a literal: equal ids in one frame are dropped in release builds. Add a test per string (the recorder line and the two above) that shows the node's role and label. Check the result with VoiceOver.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
