---
title: "Reconsider refusing SVG pictures from outside the app instead of sanitising and bounding them"
kind: refactor
component: ui
status: needs-discussion
horizon: someday
origin: review
tags: [gpui-rewrite, review-2026-11-29, rendering, simplification, security]
---
# Reconsider refusing SVG pictures from outside the app instead of sanitising and bounding them

An icon that a gadget or a website supplies may be an SVG. To draw it safely the app rebuilds the document from an allowlist of 13 elements and bounds its cost with a dozen caps, each derived from how resvg and tiny-skia behave on hostile input. That is 1 130 lines of policy and 1 035 lines of tests in `torchsnap-ui`, for a picture format whose every use here has a plain alternative: a PNG or WebP file, or a Heroicon by name. Refusing SVG from outside the app would keep the protection and remove the policy. Jakob decided on 2026-11-30 to keep the check for now, as he is not sure he wants to give up rendering SVG. This todo keeps the numbers and the idea for the day the question comes back.

## Finding

- `crates/torchsnap-ui/src/svg_policy.rs` (1 126 lines), `svg_policy_tests.rs` (1 030 lines). `sanitize` reads the XML, keeps `svg`, `g`, `defs`, `path`, the basic shapes, the two gradients and `stop`, a list of attributes and style properties, and writes a new document. Caps: `MAX_ELEMENTS`, `MAX_ATTRIBUTE_BYTES`, `MAX_DEPTH`, `MAX_STOPS`, `MAX_HREF_LINKS`, `MAX_PAINT_COST`, `MAX_OPACITY_ELEMENTS`, `MAX_OPACITY_CHAIN`, `MAX_GEOMETRY_TOKENS`, `DEVICE_BOUND`, `MAX_USER_UNITS` (from line 30), several with a measurement in the comment (a stroker that takes 300 s at 2e7 pixels, layers of (5 x side)^2 x 4 bytes per opacity element). 18 kinds of `Refusal`.
- `crates/torchsnap-ui/src/image.rs`: `rasterise_untrusted_svg` beside `rasterise_trusted_svg`, `MAX_SVG_NODES`, `MAX_UNTRUSTED_RASTER_SIDE`, `svg_options` with both `<image href>` resolvers turned off (`svg_options` at line 318, `rasterise_untrusted_svg` at 359). `decode_trusted_square` takes `&'static [u8]` so only compiled-in data reaches the unchecked path.
- The module doc names the history: "A design that checked the original document against what usvg would read had to read references exactly as usvg does, and each difference was a way past the check." The file has six commits.
- Where SVG from outside arrives: a gadget's manifest icon (`shared/gadget_icon.rs`, `checked_icon` (line 105)), an icon in a row or tree as a package file or a `data:` URL (`models/launcher_jobs.rs`, around line 267), and a website's favicon (`crates/torchsnap-gadget-services/src/network/website_metadata/metadata.rs`). Of the gadgets in the repository one ships an SVG icon: `gadgets/app-torchsnap-zerotier/assets/icon.svg` (not in `bundled.toml`).
- The app's own SVG (the Heroicons, the settings emblem) goes through GPUI's `svg()` or the trusted path and does not need the policy.
- ADR 0043 (Rasterise untrusted SVG with host-owned options) records the decision to rasterise with the app's own options.

## Why it is worth less than it costs

The case: a third-party gadget author prefers to ship `icon.svg` over `icon.png`, or a website offers only an SVG favicon. Both have a fallback that already exists: a pixel icon is decoded at the drawn size with a header check (`MAX_SIDE`, `MAX_DECODE_SIDE`), and a site without a usable favicon gets the fallback icon.

Against that stands the hardest security code in the UI crate. Its safety rests on the caps matching the internals of two rendering crates at pinned versions (`resvg = "0.50"` on 2026-12-05); a new resvg release can add a cost the caps do not know, and nobody would notice until someone finds the input. The decode pool's hang handling exists partly for this. A format the app never parses cannot regress.

## The idea that was not taken

- A picture from outside the app that is an SVG is refused with one console record ("SVG icons are not supported; ship a PNG or WebP, or name a Heroicon") and draws the fallback icon. `svg_policy.rs`, its tests, `rasterise_untrusted_svg`, `MAX_SVG_NODES`, `MAX_UNTRUSTED_RASTER_SIDE` and `looks_like_svg` as a decode path go; `looks_like_svg` stays only to word the refusal.
- The website metadata fetch prefers a pixel favicon and skips SVG ones.
- Bundled gadgets are built from this repository; if one wants a vector icon, it names a Heroicon or ships a PNG rendered at build time.
- The manifest rules and https://docs.torchsnap.app/development/manifest/#icons say which icon formats a gadget may ship. ADR 0043 (Rasterise untrusted SVG) gets an amending ADR.

Alternative that keeps SVG for authors: rasterise an SVG icon to PNG when the gadget is packaged (`just build-gadget`, the SDK's tooling), on the author's machine, so the host only ever sees pixels. The policy then moves out of the app, or is not needed at all, as the author renders their own file.

What it loses: SVG icons from third-party gadgets and SVG-only favicons show the fallback until the author ships pixels. Icons stay sharp either way, as pixel icons are decoded for the drawn size from a larger source.

## Effort and risk

Small to medium, mostly deletion. Check `image_tests.rs` (153 mentions of SVG) and `tests/decode_limits.rs`, the zerotier gadget's icon, the favicon tests in the `network` module of `torchsnap-gadget-services`, and whether `resvg` can then leave `torchsnap-ui`'s dependencies (the trusted path for the emblem still uses it; GPUI brings its own).

## Decisions

- Jakob, asqr round 95, 2026-11-30: keep the SVG check and its policy; do not refuse SVG from outside the app now.
- Jakob, 2026-12-26, with the update to resvg 0.51: the question stays parked and SVG stays allowed.

## Revisit when

The next breaking resvg release after 0.51, or a finding against the policy (a new hostile input, a cap that must change). Open questions for then: how many real favicons are SVG only, and whether authors shipping PNG is acceptable for the gadget API before 1.0.

## Relations

- Relates to: [Ship pre-rendered emblem pictures so the emblem needs no resvg](01M86QP2J3AW11TYPVZKGD2WBS-ship-pre-rendered-emblem-pictures-so-the-emblem-needs-no-resvg.md), with pre-rendered emblems resvg could leave `torchsnap-ui`; on Linux `torchsnap-platform` still draws app icons with it

Found by Fable in the review of 2026-11-29 (rendering).
