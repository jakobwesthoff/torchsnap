---
title: "Check that no state of a node changes its border width and pin it in a test"
kind: improvement
component: ui
origin: review
tags: [rendering, gpui-rewrite, ux]
---
# Check that no state of a node changes its border width and pin it in a test

In `primitives-rows-in-their-states-dark` the icon and text of the selected row start about 3 px further right than those of the normal and hovered rows above and below it, because the accent bar takes width inside the row. The content jumps sideways when the selection moves. In the launcher scenes the selected and plain rows line up, so this is specific to this primitive story. Severity: polish, sure. Not compared on Linux.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## Cause (read in the code, 2026-12-01)

The story's `entry` helper in `crates/torchsnap-ui/tests/visual/stories/primitives.rs` builds the row by hand: its `selected` style adds a left border in accent step 9 (`Edges { left: Some(...) }`) while the base style has no border at all, so a border appears only in the selected state and pushes the content. The kit's own rows do not have this: `selection_edge()` in `gadgets/ui-kit/src/components/frames.rs` gives the base state a clear 2 px left border (`border_width: Some(2.0)`, colour `Color::Clear`) that turns accent when selected, used by `list_entry`, `card` and others. That is why the launcher scenes line up.

## Direction (Jakob)

The usual solution: the inactive state gets a transparent border of the same width, so every state has the same size and no special rule for the selected row is needed. A border is a border, not something laid on top. So give every state of the story's row the same border width (transparent while not selected) instead of a rule for the selected row. Check the primitive renderer for any other place where a state adds a border that the base state lacks, and whether a test can fail when a state changes the box's size.

## Done since (2026-12-02)

The story's `entry` helper gives its base style a clear 2 px left border that turns accent when selected, like `selection_edge()`; the rows of `primitives-rows-in-their-states-*` and `primitives-virtual-list-with-sections-*` now start at the same x in every state (commit of 2026-12-02, story-only, no CHANGELOG entry).

## What remains

- Check the primitive renderer for any other place where a state adds a border that the base state lacks.
- Find out whether a test can fail when a state changes the box's size (for example draw a node in each of its states and compare the content's bounds), and add it if it is cheap.

## Evidence

- [R20, the selected row shifted by 3 px](_assets/01M8RP3ERCN9R8MD7NDFV93HMK-check-that-no-state-of-a-node-changes-its-border-width-and-pin-it-in-a/R20.png) and [the whole picture](_assets/01M8RP3ERCN9R8MD7NDFV93HMK-check-that-no-state-of-a-node-changes-its-border-width-and-pin-it-in-a/R20-full.png) (`primitives-rows-in-their-states-dark.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "normalerweise löst man das in dem der inaktive zustand einfach auch nen transparenten border bekommt, so haben alles das gleiche sizing und man braucht keine komplizierten sonder regeln, denn rand ist ja schließlich rand und nicht irgendein extra was oben auf liegt"
