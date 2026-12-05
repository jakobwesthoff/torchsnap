---
title: "Tell a gadget settings view where its selection rests"
kind: feature
component: ui
horizon: someday
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Tell a gadget settings view where its selection rests

A launcher view learns where the selection rests (the selected row or item) and can react to it. The `view` item on a gadget settings page (built in `e84b17ab`, ADR 0015) does not tell the view: the page draws the selection, moves it with the arrows and runs the primary action of the selected actionable on Return or Space, but no event reaches the gadget (`crates/torchsnap-app/src/windows/settings/page_view/view_item.rs`, "A view is not told where its selection rests"). ADR 0015 and the guide say so. Jakob decided in asqr round 99 (2026-11-30) to record the gap and not build it until a gadget needs it.

## Proposal

Send the view the selection the way the launcher does, as an event of the settings session when the selection of a tab group in the view's tree moves. The launcher's path is the view owner's `Selection` (`crates/torchsnap-app/src/views/owner.rs`) and the session events it sends; read them first to find what the view receives there and what a settings view without a query can use of it. Decide in the work whether the event carries the path of the selected actionable, an index, or a key the gadget put on the node.

## Done when

- A settings view receives its selection changes, in tests for the arrow keys, the pointer and a tree that replaces the selected node.
- ADR 0015 and the guide say so.

## Decisions

- Jakob, asqr round 99, 2026-11-30: file it as a gap; build it when a gadget's settings view needs it.

## Revisit when

A gadget's settings view needs it.

## Relations

- Relates to: [Allow inputs inside a view item of a gadget settings page](01M8MK5BKE7DCDH40EPYTRNB88-allow-inputs-inside-a-view-item-of-a-gadget-settings-page.md), the other follow-up of the first `view` item
