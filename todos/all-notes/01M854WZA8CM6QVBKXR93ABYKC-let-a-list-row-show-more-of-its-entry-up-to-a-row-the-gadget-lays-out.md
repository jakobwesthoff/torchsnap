---
title: "Let a list row show more of its entry, up to a row the gadget lays out itself"
kind: feature
component: gadget-sdk
status: needs-discussion
origin: request
tags: [gpui-rewrite, ux]
---
# Let a list row show more of its entry, up to a row the gadget lays out itself

Jakob is not fully happy with the clipboard history view: its list shows too little of each entry, and he wants a way to show more content in the list, as the old launcher did, through another kind of presentation. One idea he named: let a gadget draw an item entirely itself, from images it places and text in sizes it chooses.

Jakob, 2026-11-23, verbatim: "ich mit der view des clipboards noch nicht 100%tig zufrieden bin und dort gerne noch ne möglichkeit hätte mehr inhalt in der liste anzeigen zu können (so wie früher) also ne andere darstellungsform. Vielleicht sollten wir hier die möglichkeit erweitern ein item komplett selbst zu zeichnen also aus eigenen platzierten images, und text mit eigenen größen und so weiter"

Jakob, 2026-11-24 22:53, on the same view: the titles in the list on the left are too large, not too long; too little shows before they are cut, so one can hardly tell what is selected. A smaller text style for the row would show more. He sees this as an example for the design of gadget views from layout primitives with more text styles (possibly monospace), where a list entry is an SDK component built from primitives.

## What exists (read in the code, 2026-11-23)

- The clipboard view (`crates/torchsnap-core/src/gadgets/clipboard/view.rs`, around lines 473-497) builds `ui::list("Clipboard history")` of `ui::item` rows with a format icon and a title, beside a detail pane (`ui::with_detail`).
- A list row today is fixed in shape: icon, title, subtitle, accessories (text, time, badge, icon) and actions. `ts.collection` has `row-size` single, double or triple, which gives a row more height, not other content.
- A grid cell can hold a small subtree (`Cell::leaves`: texts, icons, badges, times in stacks; the host refuses anything else).

## Open questions

- Which presentation: taller rows with a preview line, a card layout, or rows whose content the gadget builds from vocabulary nodes (images, text styles), like a grid cell but richer.
- How a gadget-drawn row keeps keyboard selection, the screen reader name, matcher highlighting and the host's size and layout limits.
- Timing against the 1.0 freeze of the vocabulary: a new property or layout added after 1.0 has to be additive (a new vocabulary level with a fallback).

## Relations

- Relates to: [Consider rendering HTML and rich-text clipboard entries in the detail](01M7Z74NSXXNMBF743FXWJD1ZG-consider-rendering-html-and-rich-text-clipboard-entries-in-the-detail.md)
- Relates to: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md)
