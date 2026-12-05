---
title: "Expose the whole text of a code component to assistive technology"
kind: improvement
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility]
---
# Expose the whole text of a code component to assistive technology

Found in the adversarial review of the gadget UI plan's step U5 (2026-11-20) for the host's `CodeView`, which was removed on 2026-12-02 together with the other host controls no window drew. The gap it described lives on in the kit's `code` component (`gadgets/ui-kit/src/components/code.rs`), which views and the clipboard history use for code and long text.

## Problem

Unwrapped, `code` is a `virtual_list` with one `text` line per row, so only the lines on screen exist in the accessibility tree and VoiceOver reads the visible lines only. Wrapped, it is one `text`. The primitives `virtual_list` and `text` (`crates/torchsnap-ui/src/primitive/virtual_list.rs`, `text.rs`) set no accessibility properties at all, so there is not even a label or a line count. A long clipboard text or a gadget's code block cannot be read in full without scrolling line by line. Read in the code on 2026-12-02, not checked with VoiceOver.

## Proposal

Find out what accesskit_macos (0.26.3 in `Cargo.lock` on 2026-11-20) offers for a large read-only text, for example a text area value or a text run per line on demand, and expose the whole text of a `code` component without laying it out. The text is bounded by the 128 000-character block cap of the gadget UI.

## Open questions

- Which accesskit role and properties VoiceOver reads in full for a read-only text area, and whether a 128 000-character value is practical in the accessibility tree.

## Tests

The accessibility tree of a view whose tree holds a 10 000-line `code` component carries the full text once.
