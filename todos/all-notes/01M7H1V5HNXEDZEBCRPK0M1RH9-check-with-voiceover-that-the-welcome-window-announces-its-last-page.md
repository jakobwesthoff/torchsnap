---
title: "Check with VoiceOver that the welcome window announces its last page once"
kind: improvement
component: ui
origin: review
tags: [accessibility, gpui-rewrite]
---
# Check with VoiceOver that the welcome window announces its last page once

The welcome window (`crates/torchsnap-app/src/windows/welcome/view.rs`) moves focus to the forward button when it opens and after each page change on pages 1 to 3. On the last page, which has no forward button, focus goes to the page heading (`heading_focus`). The heading is no tab stop, so Tab from it reaches the page's buttons, and a second Return cannot open the launcher and finish the welcome. Each page also adds a zero-size `Role::Status` node "Page n of 4: heading" (`page_status`), because `gpui` 0.3.0 (checked in its source 2026-12-28; the same at the Zed revisions faf8f0b and 2ef6b6b4, checked 2026-12-04) has no live region and no `aria_live`.

## Problem

No automated test sees the accessibility focus, and no run with VoiceOver has happened. Two things are open:

- Whether VoiceOver reads a zero-size `Role::Status` node at all.
- Whether VoiceOver reads the last page twice, once for the heading that takes focus and once for the status node.

Since 2026-12-05 `torchsnap-ui` can write a live region (`Accessible::announcement` in `crates/torchsnap-ui/src/a11y.rs`, commit `83c7ef964`: a `Role::Status` node with a value and `Live::Polite`). `page_status` in `welcome/view.rs` still builds a plain labelled status node and its comment still says GPUI has no live region.

## Suggested fix

Walk through the four pages with VoiceOver. If the last page is read twice, drop `page_status` or its text for that page. If a page change on pages 1 to 3 is not read at all, build `page_status` with `Accessible::announcement`, or focus the page heading there as well, which VoiceOver announces by focus.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
