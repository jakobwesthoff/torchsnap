---
title: "Give the detail pane content the room and keep its facts at the bottom"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Give the detail pane content the room and keep its facts at the bottom

Jakob, 2026-11-22, seen in the clipboard history view's detail pane (U5's split view):

- The content (text, code, an image) is drawn only in a small area at the top of the pane and always shows a scrollbar, even when it is a single emoji.
- The metadata area below it (the facts: Type, Copied, Size, ...) is always much larger than the content area, even when the content has to scroll.

## Wanted

- The facts sit at the bottom of the pane and take only the height they need.
- The content gets all the remaining height.
- The content shows a scrollbar only when it is taller than its area; content that fits, or has room to spare, shows none.

## Where

`crates/torchsnap-app/src/shared/gadget_view/detail.rs` (the detail pane and `SplitPane`), with the content arms in `content.rs` (code and scroll areas take `min(lines x 20, room)` outside a pane; inside a pane they keep that rule and the pane scrolls them, per u5b's deviation S8). Check how the pane splits its height between content and facts and why the scroll area always overflows.

## Done when

Layout tests pin: facts at the bottom with their natural height; content filling the rest; no scrollbar for a one-line text, a single emoji or a small image; a scrollbar for long text. The split references are re-rendered and Jakob approves them.

## Decisions

- 2026-11-23, Jakob: the loading state of the detail pane (150 ms debounce, one generic component in `torchsnap-ui`) is decided in the todo linked under Relations; this todo only gives the pane its room, and the loading state fills the content area it lays out.

## Relations

- Relates to: [Build one generic loading component and use it for the detail pane and image placeholders](01M80785QD4ZK0B20FKB8HPE7S-build-one-generic-loading-component-and-use-it-for-the-detail-pane-and.md)
