---
title: "Build one generic loading component and use it for the detail pane and image placeholders"
kind: improvement
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Build one generic loading component and use it for the detail pane and image placeholders

Jakob, 2026-11-22, after trying the clipboard history view: the "Loading preview" text appears at once for every selected entry, and it sits as a small muted line at the top of the detail pane. On 2026-11-23 (asqr 01M83THQCK1FW9HY2X2JQMXS3Z) he decided the shape of the fix: one generic loading component in `torchsnap-ui`, with the debounce and the look in it, used by the detail pane and by image placeholders in views, so the same style is used everywhere something loads and it is built once. His words: "wir brauchen das ja an mehreren stellen, ich hatte ja andere mit dem \"Loading\" bereits angesprochen. Vielleicht wäre eine generische Komponente hier sehr sinnvoll, damit wir a) überall den gleichen style und optik für sowas verwenden und b) das nur einmal bauen müssen inklusive dem debounce".

## Wanted

- The loading state shows only when what is loading has not arrived after a debounce of 150 ms (decided 2026-11-23), so a fast preview never flashes a loading text. 150 ms is the launcher's `BUSY_AFTER` (`crates/torchsnap-app/src/windows/launcher/view.rs`); the launcher's list stand-ins use 120 ms (`STAND_IN_AFTER`, same file).
- When it shows in the detail pane, it is styled and centred in the pane, not glued to its top. Jakob's earlier ideas: an icon above, before or below the text, or a ghost placeholder in the shape of the coming content.
- An image placeholder in a view becomes a tinted box with a shimmer, also shown only after the debounce (decided 2026-11-23). Today `content.rs` (`image` in `crates/torchsnap-app/src/shared/gadget_view/`) draws a tinted placeholder at once, with no shimmer and no icon (the renderer has no icon store), and the tests pin it by the id `view-image-placeholder:<key>` in `crates/torchsnap-app/src/shared/gadget_view/tests.rs`.

## The component

A component in `crates/torchsnap-ui` that takes the moment the wait began (or starts its own timer), the debounce (default 150 ms) and the shape to show, draws nothing before the debounce, and redraws itself when it ends, as the launcher's `busy_timer` does. The look (tint, shimmer, centred text or icon) lives only there. The animation follows the motion rules of `crates/torchsnap-ui/src/motion`, including reduced motion. Look at `list::placeholder` (`PlaceholderCell`, `PlaceholderRow`) before building, which already draws list stand-ins, and decide whether the new component sits beside it or replaces its look.

Uses to move onto it, found in the code on 2026-11-23: the clipboard preview (`PreviewState::Pending` in `crates/torchsnap-core/src/gadgets/clipboard/view.rs`, now `ui::text("Loading preview").muted()`), the image placeholder above, and the launcher's busy indicator and list stand-ins if their look should match. Whether the detail pane or the clipboard view owns the pending state is still open; a shared state in `crates/torchsnap-app/src/shared/gadget_view/detail.rs` is likely better, since every view with a slow detail has the same problem.

## Done when

Tests pin that nothing is drawn before the debounce and that the state is drawn after it, for the detail pane and for an image; reference images show the detail state and the shimmering image placeholder in light and dark; Jakob approves the look. The component has a gallery entry in `crates/torchsnap-ui/src/gallery` if the other components have one.
