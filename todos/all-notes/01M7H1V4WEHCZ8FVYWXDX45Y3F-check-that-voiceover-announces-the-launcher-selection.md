---
title: "Check that VoiceOver announces the launcher selection"
kind: improvement
component: ui
origin: review
tags: [accessibility, gpui-rewrite]
---
# Check that VoiceOver announces the launcher selection

The launcher keeps focus in its query field while the arrow keys move the result selection. Screen readers should announce the selected result. Real focus-follows-selection is not possible with `gpui` 0.3.0 (checked in its source 2026-12-28; the same at the Zed revisions `faf8f0b` and `2ef6b6b4`, checked 2026-12-04): `aria_active_descendant` takes effect only on an ancestor of the focused node, and the field is a sibling of the result list, not an ancestor.

## Problem

The workaround is in place and unverified. The query field mirrors the selected result as one synthetic `ListBoxOption` child, keyed by `source/id` so that each change is a new node, and names it as its active descendant (`crates/torchsnap-app/src/windows/launcher/`, commit 6d1a4e92). AccessKit resolves `active_descendant` on the focused node, and a real row's node id is a private hash, so the field cannot name the row itself. A zero-size `Role::Status` node says "No results" once a search for a non-empty query finished (`windows/launcher/announce.rs`).

Since 2026-12-05 `torchsnap-ui` can write a live region: `Accessible::announcement` (`crates/torchsnap-ui/src/a11y.rs`, commit `83c7ef964`) makes a `Role::Status` node with a value and `Live::Polite`, which is the form macOS announces. The launcher's `status_node` (`windows/launcher/announce.rs`) does not use it yet, and its comment still says GPUI has no live region.

## Suggested fix

Test with VoiceOver whether a change of the selection is read. If it is not, put the selection sentence back into the status node ("Safari, Web browser, 1 of 12"), which is a small change; that was the first version (commit cfb7a701). Build that node with `Accessible::announcement` so it carries a value and is live. The cleaner fix is a `torchsnap-ui` change that puts the results inside the text field's node so that the real rows can be the active descendant.

## Facts as rows read labels before values

Added 2026-12-03. `ui::facts` with `FactsLayout::Rows` was one flex line per fact, a label and its value. The values did not line up, so Jakob decided in asqr round 187 that rows become two flex columns: all labels in the left column, all values in the right one (`gadgets/ui-kit/src/components/facts.rs`, `fact_columns`). The grid `div` could not do it: its tracks are equal (`repeat(count, minmax(min, 1fr))`), so the label column would have been half the width.

The accessibility tree now has the columns one after the other, so a screen reader reads every label, then every value ("Tomorrow, Friday, Saturday, Sunny, Light rain, Cloudy") and no longer a label with its value. This is not tested with VoiceOver yet. One idea to restore the order: give each fact a row node of its own with an accessible label such as "Tomorrow: Sunny" and mark the cells of the two columns as presentation only. That needs a way to set an accessible label on a `div`, which the kit's `div` does not offer today. The comment at `fact_columns` points here.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
