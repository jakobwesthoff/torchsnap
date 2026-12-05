---
title: "Refuse SVG pictures from outside the app instead of sanitising and bounding them"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, security]
---
# Refuse SVG pictures from outside the app instead of sanitising and bounding them

An icon that a gadget or a website supplies may be an SVG. To draw it safely the app rebuilds the document from an allowlist of 13 elements and bounds its cost with a dozen caps, each derived from how resvg and tiny-skia behave on hostile input. That is 1 126 lines of policy and 1 030 lines of tests in `torchsnap-ui`, for a picture format whose every use here has a plain alternative: a PNG or WebP file, or a Heroicon by name. Refusing SVG from outside the app keeps the protection and removes the policy.

## Finding

- `crates/torchsnap-ui/src/svg_policy.rs` (1 126 lines), `svg_policy_tests.rs` (1 030 lines). `sanitize` reads the XML, keeps `svg`, `g`, `defs`, `path`, the basic shapes, the two gradients and `stop`, a list of attributes and style properties, and writes a new document. Caps: `MAX_ELEMENTS`, `MAX_ATTRIBUTE_BYTES`, `MAX_DEPTH`, `MAX_STOPS`, `MAX_HREF_LINKS`, `MAX_PAINT_COST`, `MAX_OPACITY_ELEMENTS`, `MAX_OPACITY_CHAIN`, `MAX_GEOMETRY_TOKENS`, `DEVICE_BOUND`, `USER_BOUND` (lines 29 to 85), several with a measurement in the comment (a stroker that takes 300 s at 2e7 pixels, layers of (5 x side)^2 x 4 bytes per opacity element). 24 kinds of `Refusal`.
- `crates/torchsnap-ui/src/image.rs`: `rasterise_untrusted_svg` beside `rasterise_trusted_svg`, `MAX_SVG_NODES`, `MAX_UNTRUSTED_RASTER_SIDE`, `svg_options` with both `<image href>` resolvers turned off (lines 286 to 330 and on). `decode_trusted_square` takes `&'static [u8]` so only compiled-in data reaches the unchecked path.
- The module doc names the history: "A design that checked the original document against what usvg would read had to read references exactly as usvg does, and each difference was a way past the check." The file has six commits.
- Where SVG from outside arrives: a gadget's manifest icon (`shared/gadget_icon.rs:117`, `checked_icon`), an icon in a row or tree as a package file or a `data:` URL (`models/launcher_jobs.rs:268`), and a website's favicon (`crates/torchsnap-network/src/website_metadata/metadata.rs:165, 219, 239`). Of the gadgets in the repository one ships an SVG icon: `gadgets/zerotier/assets/icon.svg` (not in `bundled.toml`).
- The app's own SVG (the Heroicons, the settings emblem) goes through GPUI's `svg()` or the trusted path and does not need the policy.
- ADR 0093 (Rasterise untrusted SVG with host-owned options) records the decision to rasterise with the app's own options.

## Why it is worth less than it costs

The case: a third-party gadget author prefers to ship `icon.svg` over `icon.png`, or a website offers only an SVG favicon. Both have a fallback that already exists: a pixel icon is decoded at the drawn size with a header check (`MAX_EDGE`, `MAX_DECODE_SIDE`), and a site without a usable favicon gets the fallback icon.

Against that stands the hardest security code in the UI crate. Its safety rests on the caps matching the internals of two rendering crates at pinned versions (`resvg = "0.46"`); a new resvg release can add a cost the caps do not know, and nobody would notice until someone finds the input. The decode pool's hang handling exists partly for this. A format the app never parses cannot regress.

## Proposal

- A picture from outside the app that is an SVG is refused with one console record ("SVG icons are not supported; ship a PNG or WebP, or name a Heroicon") and draws the fallback icon. `svg_policy.rs`, its tests, `rasterise_untrusted_svg`, `MAX_SVG_NODES`, `MAX_UNTRUSTED_RASTER_SIDE` and `looks_like_svg` as a decode path go; `looks_like_svg` stays only to word the refusal.
- The website metadata fetch prefers a pixel favicon and skips SVG ones.
- Bundled gadgets are built from this repository; if one wants a vector icon, it names a Heroicon or ships a PNG rendered at build time.
- The manifest rules and `docs/api/gadget-development.md` say which icon formats a gadget may ship. ADR 0093 (Rasterise untrusted SVG) gets an amending ADR.

Alternative that keeps SVG for authors: rasterise an SVG icon to PNG when the gadget is packaged (`just build-gadget`, the SDK's tooling), on the author's machine, so the host only ever sees pixels. The policy then moves out of the app, or is not needed at all, as the author renders their own file.

What it loses: SVG icons from third-party gadgets and SVG-only favicons show the fallback until the author ships pixels. Icons stay sharp either way, as pixel icons are decoded for the drawn size from a larger source.

## Effort and risk

Small to medium, mostly deletion. Check `image_tests.rs` (153 mentions of SVG) and `tests/decode_limits.rs`, the zerotier gadget's icon, the favicon tests in `torchsnap-network`, and whether `resvg` can then leave `torchsnap-ui`'s dependencies (the trusted path for the emblem still uses it; GPUI brings its own).

## To assess

- How many real favicons are SVG only? A sample of the sites in Jakob's bangs and bookmarks would tell.
- Is "authors ship PNG" acceptable for the gadget API before 1.0? After a release it is a break.
- If SVG stays: is the build-time rasterising in the SDK's packaging the better home for it?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: decide. Holds (the `Refusal` enum has 18 variants, not 24; the rest as written).
- Question for Jakob: refuse SVG from outside the app (gadget icons, favicons) with a clear record, or rasterise gadget SVG icons at packaging time and refuse only SVG favicons, or keep the policy? I lean to refusing outside SVG and rasterising at packaging for authors who ship SVG: the policy's safety depends on resvg internals at a pinned version.
- Relates to the queued emblem todos (`01M86QNMCX`, `01M86QP2J3`): with pre-rendered emblems, resvg could leave the app entirely.
