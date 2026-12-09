---
title: "Update resvg and usvg to 0.51"
kind: refactor
component: ui
origin: upstream
tags: [dependencies, security, rendering]
---
# Update resvg and usvg to 0.51

The dependency survey of 2026-12-09 found resvg and usvg at 0.50.0 in `crates/torchsnap-ui/Cargo.toml` (`resvg = { version = "0.50", default-features = false }`) with 0.51.0 available. The API change is about five lines, but the code sits on the path that renders untrusted SVG, and 0.51 changes how filters, layers and clip paths render, so it is a change of its own with the SVG tests open.

## What breaks

Applied in a throwaway worktree, `torchsnap-ui` fails with 6 errors, all in `crates/torchsnap-ui/src/image.rs`:

- `usvg::Options` lost its lifetime and its `image_href_resolver` field. The resolver moved into a new `usvg::Resolvers` struct. `svg_options()` (around line 318, returns `usvg::Options<'static>`) builds the resolver today.
- `Tree::from_str` and `Tree::from_data` take `&Resolvers` as a third argument (around lines 355 and 367).
- The href resolver callbacks gain a `&Resolvers` argument (around lines 322 to 324).

## What needs care

- Filters are now rendered by the new `filtra` crates (4 new packages, Apache-2.0 OR MIT). Layers and clip paths change too. The MSRV is 1.89, below our toolchain 1.100.0.
- `crates/torchsnap-ui/src/svg_policy.rs` filters untrusted SVG. Its tests encode usvg behaviour (usvg reads a value it cannot make a length of as 1, id handling in `<use>`, size caps chosen from what resvg and tiny-skia allocate). Run the whole `svg_policy` and `image` test set, read the failures as possible behaviour changes rather than as test drift, and look at the caps again.
- GPUI's own tree stays on resvg 0.49, so `Cargo.lock` holds two resvg and usvg versions either way (0.49 and 0.50 today, 0.49 and 0.51 after). The duplicate does not go away with this update.
- Licences: resvg and usvg are checked per project rule from `cargo metadata` for the exact versions that land, together with the four `filtra` crates (the survey read them as Apache-2.0 OR MIT).

## Done when

resvg and usvg 0.51 in `crates/torchsnap-ui`, the `svg_policy` and `image` tests green with any changed expectation explained, the size caps reviewed against 0.51, all gates green, licences of the landed versions checked.
