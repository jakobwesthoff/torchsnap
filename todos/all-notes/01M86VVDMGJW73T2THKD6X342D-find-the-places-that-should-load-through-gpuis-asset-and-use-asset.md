---
title: "Find the places that should load through GPUI's Asset and use_asset"
kind: investigation
component: ui
status: needs-discussion
origin: discussion
tags: [gpui-rewrite, memory]
---
# Find the places that should load through GPUI's Asset and use_asset

The settings emblem turned out on 2026-11-24 to hand-build what GPUI's `Asset` and `Window::use_asset` do. Go through
the GPUI side and list every place that makes a value off the main
thread and redraws when it is ready, and say for each whether it should
move to `use_asset`.

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion and decision first (2026-12-06).

## The idiom

An `Asset` (`crates/gpui/src/asset_cache.rs` at zed `2ef6b6b4`, line 99)
names a source type and an output type and returns a `Send` future from
`load`. `window.use_asset::<A>(&source, cx)` (`crates/gpui/src/window.rs`,
around line 5024) starts the load on the background executor on the
first ask (`asset_cache.rs`, line 28), loads each source once for the
whole app, returns `None` until it is ready and redraws the view then.
`cx.remove_asset::<A>(&source)` (`crates/gpui/src/app.rs`, line 3374)
drops one entry; nothing evicts on its own.

## Where to start

Found by a search on 2026-11-24, not yet read:

- `crates/torchsnap-ui/src/image.rs`: `ImageCache`, the bounded cache
  for lists; its module doc gives GPUI's missing eviction as the reason
  it exists. Its users: launcher icons
  (`crates/torchsnap-app/src/windows/launcher/icon_cache.rs`,
  `IconCache`) and content pictures
  (`crates/torchsnap-app/src/windows/launcher/gadget_view/content_images.rs`).
- Other `img()` calls: `crates/torchsnap-ui/src/primitive/image.rs`, `crates/torchsnap-ui/src/primitive/icon.rs`,
  `crates/torchsnap-ui/src/icon.rs`,
  `crates/torchsnap-app/src/windows/welcome/view.rs`,
  `crates/torchsnap-app/src/components/launcher_mascot.rs`.
- Background work with a redraw afterwards:
  `crates/torchsnap-app/src/services/launcher_jobs.rs`,
  `crates/torchsnap-app/src/windows/launcher/gadget_view/opened_view.rs`,
  `crates/torchsnap-app/src/windows/settings/sources/host.rs`,
  `crates/torchsnap-app/src/models/gadgets.rs`.

## What decides

- A value that is the same for the same input and stays useful (an
  app's own picture, a decoded file) fits `use_asset`.
- A value with many, changing inputs (a result list's icons) needs
  eviction, which `use_asset` does not do; there the own cache stays,
  or an `Asset` with explicit `remove_asset` calls is weighed against
  it.
- Work that is a job rather than a value (a search, an install) is not
  an asset.

## Result

A list of places with a verdict each; a refactor todo for each place
that should move.

The settings emblem already loads its picture through `use_asset` (`EmblemPicture` in
`crates/torchsnap-app/src/windows/settings/components/emblem.rs`), which shows the form.
