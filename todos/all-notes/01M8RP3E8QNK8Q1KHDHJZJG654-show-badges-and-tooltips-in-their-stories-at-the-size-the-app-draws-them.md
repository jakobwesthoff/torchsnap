---
title: "Show badges and tooltips in their stories at the size the app draws them"
kind: improvement
component: ui
origin: review
tags: [rendering, gpui-rewrite, testing]
---
# Show badges and tooltips in their stories at the size the app draws them

In the `badge-*` pictures (all of them, for example `badge-accent-light`) the badge stretches across the whole width of the frame, about 720 px, instead of hugging its text. In the app badges are content-sized (Bundled, Built-in, Broad access). The `tooltip-short` picture shows "Copy to clipboard" in a dark pill about 420 px wide with the text at the left and over half the pill empty; a real tooltip hugs its text. Buttons, key caps and filter pills in other stories stretch the same way. Severity: polish; confidence likely for the badges, unsure for the tooltip. Not compared on Linux.

So the references show shapes no real use has. They may hide real layout faults, since a content-sized look is never tested.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified both findings on the crops) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

- The stories pass the control as the story's only child: `badge_neutral` and the other `Story::new("Badge", ...)` entries in `crates/torchsnap-ui/tests/visual/stories/base_controls.rs` have no `.sized(...)` and no row around the badge, so the harness frame (a stretching column) gives it the full width. The tooltip story draws the tooltip view directly in the frame (`tooltip_short` in `crates/torchsnap-ui/tests/visual/stories/containers.rs`), where `tooltip_wrapping` has `.sized(360.0, 120.0)` and `tooltip_short` has none.
- Whether the badge itself or only the story frame stretches was not checked; the lead assumed the frame (the app puts badges in rows).

## Proposal

Find out first whether it is only the story frame. If so, give the stories a frame that does not stretch their child (a row with `items_start`, or a shared wrapper in the story harness) and re-record every picture that changes. If a control itself stretches, fix the control.

## Evidence

- [R11, a stretched badge](_assets/01M8RP3E8QNK8Q1KHDHJZJG654-show-badges-and-tooltips-in-their-stories-at-the-size-the-app-draws-them/R11.png) and [the whole picture](_assets/01M8RP3E8QNK8Q1KHDHJZJG654-show-badges-and-tooltips-in-their-stories-at-the-size-the-app-draws-them/R11-full.png) (`badge-accent-light.png`).
- [R22, the tooltip pill](_assets/01M8RP3E8QNK8Q1KHDHJZJG654-show-badges-and-tooltips-in-their-stories-at-the-size-the-app-draws-them/R22.png) and [the whole picture](_assets/01M8RP3E8QNK8Q1KHDHJZJG654-show-badges-and-tooltips-in-their-stories-at-the-size-the-app-draws-them/R22-full.png) (`tooltip-short-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen); no note.
