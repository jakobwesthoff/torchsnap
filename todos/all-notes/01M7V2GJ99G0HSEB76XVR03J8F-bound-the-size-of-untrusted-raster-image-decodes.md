---
title: "Bound the size of untrusted raster image decodes"
kind: bug
component: ui
impact: low
origin: review
tags: [security, memory, gpui-rewrite]
---
# Bound the size of untrusted raster image decodes

Raster images from gadgets and websites (icons, favicons, later gadget
images) decode with the `image` crate's default limits, which cap only
the allocation at 512 MiB and not the dimensions. Found by the phase 3
review of the gadget UI design round 2 (2026-11-20, rewrite logbook
`plans/gadget-ui2/agent-reports.md`), confirmed by the lead in the code
the same day.

## Problem

`decode_raster` (`crates/torchsnap-ui/src/image.rs:88-112`) calls
`image::load_from_memory_with_format` without its own `Limits`. image
0.25.10's `Limits::default()` sets `max_image_width` and
`max_image_height` to `None` and `max_alloc` to 512 MiB
(`image-0.25.10/src/io/limits.rs:49-56`). A few KB of highly compressed
PNG with large dimensions can therefore allocate hundreds of MiB, and the
later `into_rgba8` and `resize` allocate again. The decodes run on the
image pool, which has two threads (todo 01M7TY9YCSEV).

## Impact

Low with first-party gadgets; with third-party gadget images and any
website's favicon it is a memory spike or an abort.

## Suggested fix

Decode through `ImageReader` with explicit `Limits`: a dimension cap
derived from the largest size the app draws (icons are small; the gadget
UI design names 8 MiB per image), and a matching `max_alloc`. Refuse
larger images with the fallback icon. Pin it with a test that a tiny PNG
declaring huge dimensions is refused without a large allocation.

## Relations

- Relates to: [Give each source a share of the image pool so one hanging decode cannot take it](01M7TY9YCSEVP2BGT1BPYZE8S5-give-each-source-a-share-of-the-image-pool-so-one-hanging-decode-cannot.md)
