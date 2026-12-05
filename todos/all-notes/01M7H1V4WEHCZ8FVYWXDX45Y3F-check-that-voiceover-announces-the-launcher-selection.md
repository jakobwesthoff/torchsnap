---
title: "Check that VoiceOver announces the launcher selection"
kind: improvement
component: ui
origin: review
tags: [accessibility, gpui-rewrite]
---
# Check that VoiceOver announces the launcher selection

The launcher keeps focus in its query field while the arrow keys move the result selection. Screen readers should announce the selected result. Real focus-follows-selection is not possible at the pinned GPUI (faf8f0b): `aria_active_descendant` takes effect only on an ancestor of the focused node, and the field is a sibling of the result list, not an ancestor.

## Problem

The workaround is in place and unverified. The query field mirrors the selected result as one synthetic `ListBoxOption` child, keyed by `source/id` so that each change is a new node, and names it as its active descendant (`crates/torchsnap-app/src/windows/launcher/`, commit c11b7e3f). AccessKit resolves `active_descendant` on the focused node, and a real row's node id is a private hash, so the field cannot name the row itself. A zero-size `Role::Status` node says "No results" once a search for a non-empty query finished (`windows/launcher/announce.rs`).

## Suggested fix

Test with VoiceOver whether a change of the selection is read. If it is not, put the selection sentence back into the status node ("Safari, Web browser, 1 of 12"), which is a small change; that was the first version (commit 09fe7d5a). The cleaner fix is a `torchsnap-ui` change that puts the results inside the text field's node so that the real rows can be the active descendant.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
