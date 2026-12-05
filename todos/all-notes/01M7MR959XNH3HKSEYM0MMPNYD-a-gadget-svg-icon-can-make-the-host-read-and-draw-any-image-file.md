---
title: "A gadget SVG icon can make the host read and draw any image file"
kind: bug
component: ui
impact: high
origin: review
tags: [gpui-rewrite, security]
---
# A gadget SVG icon can make the host read and draw any image file

Found on 2026-11-17 by the gadget UI research (logbook `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/plans/gadget-ui-research.md`, sections 2.3, 4.7 and 10 item 1), read in the code, not reproduced. Any WASM gadget can return an SVG icon (a file in its archive or a data URL) whose `<image href>` names a local image file, and the host reads and draws that file in the launcher.

## Problem

- GPUI's `SvgRenderer` at the pin builds its `usvg::Options` from `Default` plus fonts and takes no options from callers (`~/.cargo/git/checkouts/zed-a70e2ad075855582/faf8f0b/crates/gpui/src/svg_renderer.rs`, around 172-192).
- usvg's default image resolver reads any path named in an SVG `<image href>` from disk (usvg 0.46 `parser/image.rs` around 85-113, `options.rs` around 130-135).
- `torchsnap-ui` rasterises every SVG through that renderer (`crates/torchsnap-ui/src/image.rs`, around 73-88), gadget icons included.

The gadget cannot read the pixels back, but it can show a foreign image (a screenshot on the desktop, a photo) in the launcher. A denial of service with `/dev/zero` or a FIFO as the href is an untested hypothesis.

## Suggested fix

Rasterise gadget SVG with host-owned usvg options whose image resolver resolves no paths and does not recurse into nested SVG. GPUI's renderer takes no options at the pin, so `torchsnap-ui` uses usvg/resvg directly for gadget icons; check the licence of the exact versions first (CLAUDE.md "Dependencies"). Never patch GPUI.

## Test

An SVG whose `<image href>` names an absolute path to a test PNG renders without that image (compare against the same SVG without the element); the same for a data-URL SVG icon.

## Relations

- Relates to: [A gadget's favicon icon URL can crash Torchsnap or read any image on disk](01M7MPXYAVGVN3B5FET7QFHG4F-a-gadgets-favicon-icon-url-can-crash-torchsnap-or-read-any-image-on-disk.md), the same kind of read through another path
- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
