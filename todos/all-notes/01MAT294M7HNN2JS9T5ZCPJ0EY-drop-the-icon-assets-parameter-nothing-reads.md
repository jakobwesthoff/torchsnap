---
title: "Drop the icon assets parameter nothing reads"
kind: refactor
component: ui
impact: low
origin: review
tags: [cleanup, simplification]
---
# Drop the icon assets parameter nothing reads

`Icon::hero(assets, name)` takes a `&HeroIconAssets` that it hands to `hero_icon_path`, which ignores it. This comes from the cleanup review of 2026-12-26. One reviewer found it. It was read in the code and not tried.

## What is there now

`HeroIconAssets` in `crates/torchsnap-ui/src/assets.rs` is an empty struct that GPUI needs as its asset source. The parameter of `hero_icon_path` is named `_assets`. About a dozen product places build a new `HeroIconAssets` only to pass it, and `gadget_icon` and `render_row` of the gadgets list carry it as a parameter. A reader takes it for a cache or a handle that matters.

## Target shape

`Icon::hero(name)` and `hero_icon_path(name)`. The parameter goes from `gadget_icon`, `render_row` and the tests. The struct stays for `with_assets` in `main.rs`.

## Tests and done

The change is mechanical and the compiler finds every place. It is done when `HeroIconAssets` appears only in `assets.rs`, where an app or a test registers the asset source, and in the tests of the assets.

## Against it

Nothing is wrong for the user, and the diff touches many files. Do it when no larger branch is open on the same files.

Effort: small.

## Relations

- Relates to: [Give the launcher its services without options and drop the fields nothing reads](01MAT293FWJG0AA8F3GWAGBZWQ-give-the-launcher-its-services-without-options-and-drop-the-fields.md), which removes the copy the launcher stores. Do that one first.
