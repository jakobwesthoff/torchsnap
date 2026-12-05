---
title: "Restyle the facts area of the detail pane"
kind: improvement
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Restyle the facts area of the detail pane

Jakob, 2026-11-22, on the clipboard history view: the metadata (facts) area under the detail content "is not particularly nicely styled; that could surely be much nicer".

## Wanted

A designed facts area: clear label/value alignment, spacing and type sizes that match the launcher's design guide, a visual separation from the content above. Propose two or three looks with reference images and let Jakob choose before the final implementation.

## Where

The facts drawing in `crates/torchsnap-app/src/shared/gadget_view/detail.rs` (and the facts node in `content.rs` if it is drawn there); the clipboard view's facts come from `crates/torchsnap-core/src/gadgets/clipboard/view.rs`.

## Decisions

- 2026-11-23, Jakob: loading states in the detail pane come from one generic component in `torchsnap-ui` with a 150 ms debounce (the linked todo); the facts area is not part of it.

## Relations

- Relates to: [Give the detail pane content the room and keep its facts at the bottom](01M80785S6FS5K0N0XYTBZ3X1A-give-the-detail-pane-content-the-room-and-keep-its-facts-at-the-bottom.md)
- Relates to: [Build one generic loading component and use it for the detail pane and image placeholders](01M80785QD4ZK0B20FKB8HPE7S-build-one-generic-loading-component-and-use-it-for-the-detail-pane-and.md), the same detail pane
