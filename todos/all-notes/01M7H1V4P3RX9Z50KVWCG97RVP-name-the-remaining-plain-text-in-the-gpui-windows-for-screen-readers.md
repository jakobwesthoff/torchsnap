---
title: "Name the remaining plain text in the GPUI windows for screen readers"
kind: improvement
component: ui
origin: review
tags: [accessibility, gpui-rewrite]
---
# Name the remaining plain text in the GPUI windows for screen readers

Most static text of the GPUI windows is readable by assistive technology since 2026-11-16, but a few strings are still plain string children. GPUI draws a string child as text without an id, so a screen reader never sees it (`gpui/src/elements/text.rs`, `Text::new_inaccessible`). The fix is the helper in `crates/torchsnap-ui/src/a11y_text.rs`, keyed by the owner's id.

## Problem

Found with a search for string children in `crates/torchsnap-app/src` and `crates/torchsnap-ui/src`, read in the code and not checked with VoiceOver:

- The empty note "No gadgets registered." on the Gadgets page (`crates/torchsnap-app/src/windows/settings/pages/gadgets.rs`).
- The hint "Drop a .torchsnap file here, or" in the install drop zone (`crates/torchsnap-app/src/windows/settings/install/bars.rs`). The zone group is labelled, the hint inside it is not a node.
- The count of a `FilterPill` (`crates/torchsnap-ui/src/controls/filter_pill.rs`), which sits next to the label.
- The "waiting..." line of the shortcut recorder and the "Copied" line of the console. Both have a status node next to them, so they may be fine; confirm.

## Suggested fix

Use `a11y_text` for each, with an id built from the owner's id. Never write the id in a shared function as a literal: equal ids in one frame are dropped in release builds. Add a test per fixed string that shows the node's role and label.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
