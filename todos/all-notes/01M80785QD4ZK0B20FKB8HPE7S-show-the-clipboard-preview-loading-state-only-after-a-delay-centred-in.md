---
title: "Show the clipboard preview loading state only after a delay, centred in the detail pane"
kind: improvement
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Show the clipboard preview loading state only after a delay, centred in the detail pane

Jakob, 2026-11-22, after trying the clipboard history view: the "Loading preview" text appears at once for every selected entry, and it sits as a small muted line at the top of the detail pane.

## Wanted

- The loading state shows only when the preview has not arrived after a short debounce, so a fast preview never flashes a loading text. The delay is to be chosen with Jakob; the launcher's list placeholders use 120 ms.
- When it shows, it is styled and centred in the detail pane, not glued to its top. Jakob's ideas: an icon above, before or below the text, or a ghost placeholder in the shape of the coming content instead of text.

## Where

- `crates/torchsnap-core/src/gadgets/clipboard/view.rs` (around line 548): `PreviewState::Pending(_) => ui::text("Loading preview").muted()`.
- The detail pane drawing in `crates/torchsnap-app/src/shared/gadget_view/detail.rs`. Whether the delay and the centring belong to the clipboard view or to the detail pane for every view (a shared "pending detail" state) is to be decided; a shared state is likely better, since every view with a slow detail has the same problem.

## Done when

Tests pin that no loading state is drawn before the delay and that it is drawn after it; a reference image shows the styled, centred state in light and dark; Jakob approves the look.
