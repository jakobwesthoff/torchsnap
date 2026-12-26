---
title: "Ship pre-rendered emblem pictures so the emblem needs no resvg"
kind: refactor
component: ui
status: needs-discussion
impact: low
origin: review
tags: [gpui-rewrite, memory]
---
# Ship pre-rendered emblem pictures so the emblem needs no resvg

The settings emblem's picture loads through GPUI's `use_asset` (decided
2026-11-24, done in round 93 on 2026-11-30): `EmblemPicture` in
`crates/torchsnap-app/src/windows/settings/pages/emblem.rs` makes one
picture per rim, size and scale for the whole app. What is left is the
reviewer's proposal below, which is not decided. The names and line numbers below
were brought up to the code on 2026-12-05.

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion with Jakob first (Jakob, 2026-12-06).

## Also found by Fable

Found again in the review of 2026-11-29 (rendering). I would go one step further than `use_asset` and remove the work instead of moving it.

The emblem is one fixed picture in two looks (plain, and with a pale rim for the dark appearance). At run time the page rasterises `assets/snappy-emblem-feathered.svg` with resvg at the window's pixel size (`rasterise`, `emblem.rs:178`), tints and blurs the picture's alpha into a rim (`with_rim`, :141), crops it to a frame computed from constants (`crop_to_frame`, :161) and keeps the result as a GPUI `Asset` (`EmblemPicture`, :238) keyed by a `PictureKey` of rim, side and scale factor. The file is 399 lines (checked 2026-12-05; the review counted 410 lines, `rim_key` and the one-slot `ImageCache` it named are gone with the `use_asset` change).

- `decode_trusted_square` and `rasterise_trusted_svg` (`crates/torchsnap-ui/src/image.rs:77, 366`) have this page as their only caller. Together with the todo on untrusted SVG (`01M8MKFYYFBJXYK3JAQAN64Y3S`), the emblem is what keeps `resvg` in `torchsnap-ui`. The Linux build needs `resvg` anyway: `torchsnap-platform` draws the desktop's SVG app icons with it (`crates/torchsnap-platform/src/linux/icons.rs`). So only the macOS app would lose it.
- Proposal: render the emblem's two looks, already cropped, at 1x and 2x when the asset is built (a `just` recipe beside the tray icon's, outputs tracked as the repository's asset rule for unpinned tools says, or built if the tool is pinned), ship them as WebP like the mascots, and draw them with `img()`. The lift and the address stay as they are. `rasterise`, `with_rim`, `crop_to_frame`, `PictureKey`, `EmblemPicture` and the trusted SVG path go.
- What it loses: the rim follows `AppColors::emblem_rim` only through a rebuild of the asset, and a scale other than 1x or 2x gets a scaled 2x picture.
- To assess: whether the rim colour is ever meant to change with a theme at run time. If not, nothing is lost.
