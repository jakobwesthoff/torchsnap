---
title: "Load pictures and picture icons in a gadget settings view"
kind: feature
component: ui
horizon: someday
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Load pictures and picture icons in a gadget settings view

A `view` item on a gadget's settings page (built in `f273b128`, ADR 0015) draws a tree through a settings session, but its `image` nodes and picture icons stay empty: the page does not load them. ADR 0015 lists it under Consequences ("A settings view loads no pictures"), and the page passes empty picture sets to the owner (`FramePictures::default()` and `IconPictures::default()` in `crates/torchsnap-app/src/windows/settings/page_view/view_item.rs`). Jakob decided in asqr round 99 (2026-11-30) to record the gap and not build it until a gadget needs it.

## Proposal

Load a settings view's pictures through the same path the launcher uses. The launcher decodes pictures through its port (`crates/torchsnap-app/src/views/content_images.rs`, `ContentImages`, which moved to `views/` with `f273b128`), reports the boxes the owner drew (`FrameReport::images`) and gives the owner the decoded pictures per frame. The settings page needs the same loop: report the image boxes of each view item, ask for the pictures at that size, hand them back as `FramePictures` and `IconPictures`. The launcher's port is where the decoding goes through today, so the page needs a port of its own or a share of it, with the decode limits and the pool the launcher's pictures use.

## Done when

- A settings view shows its `image` nodes and picture icons, with the failure, loading and size behaviour of the launcher's, in tests and a screenshot story.
- ADR 0015's consequence and the guide's note ("the view is not told ... loads no pictures") are updated.

## Decisions

- Jakob, asqr round 99, 2026-11-30: file it as a gap; build it when a gadget's settings view needs it.

## Revisit when

A gadget's settings view needs it.

## Relations

- Relates to: [Allow inputs inside a view item of a gadget settings page](01M8MK5BKE7DCDH40EPYTRNB88-allow-inputs-inside-a-view-item-of-a-gadget-settings-page.md), the other follow-up of the first `view` item
