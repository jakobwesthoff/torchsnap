---
title: "Expose a code view's whole text to assistive technology"
kind: improvement
component: ui
status: blocked
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility]
---
# Expose a code view's whole text to assistive technology

Found in the adversarial review of the plan for step U5 of the gadget UI plan (2026-11-20). Step U5 adds `CodeView` to `crates/torchsnap-ui`, built on `VirtualList::variable`. It draws only the visible lines and carries an `aria_label` and the description "N lines", so VoiceOver reads the visible lines only. A long clipboard text or a gadget's code block cannot be read in full without scrolling line by line.

## Proposal

Find out what accesskit_macos (0.26.3 in `Cargo.lock` on 2026-11-20) offers for a large read-only text, for example a text area value or a text run per line on demand, and expose the whole text without laying it out. The text is bounded by the 128 000-character block cap of the gadget UI.

## Open questions

- Which accesskit role and properties VoiceOver reads in full for a read-only text area, and whether a 128 000-character value is practical in the accessibility tree.

## Tests

The accessibility tree of a 10 000-line code view carries the full text once.

## Relations

- Depends on: [Add large collections, the grid and the detail pane to launcher views](01M7V7S7GEAMJ0HYW73H71H8DN-add-large-collections-the-grid-and-the-detail-pane-to-launcher-views.md)
