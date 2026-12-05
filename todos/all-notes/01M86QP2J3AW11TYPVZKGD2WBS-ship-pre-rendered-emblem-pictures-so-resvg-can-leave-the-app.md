---
title: "Ship pre-rendered emblem pictures so resvg can leave the app"
kind: refactor
component: ui
status: needs-discussion
impact: low
origin: review
tags: [gpui-rewrite, memory]
---
# Ship pre-rendered emblem pictures so resvg can leave the app

The settings emblem's picture loads through GPUI's `use_asset` (decided
2026-11-24, done in round 93 on 2026-11-30): `EmblemPicture` in
`crates/torchsnap-app/src/windows/settings/pages/emblem.rs` makes one
picture per rim, size and scale for the whole app. What is left is the
reviewer's proposal below, which is not decided. It was written against
the code before that change, so the names of `ImageCache`, `wanted`,
`rim_key` and the line numbers in it no longer match.

## Also found by Fable

Found again in the review of 2026-11-29 (rendering). I would go one step further than `use_asset` and remove the work instead of moving it.

The emblem is one fixed picture in two looks (plain, and with a pale rim for the dark appearance). At run time the page rasterises `assets/snappy-emblem-feathered.svg` with resvg at the window's pixel size (`rasterise`, `emblem.rs:187-196`), tints and blurs the picture's alpha into a rim (`with_rim`, 150 to 165), crops it to a frame computed from six constants (`crop_to_frame`, 170 to 185), packs the rim colour into a cache key (`rim_key`, 202 to 209) and keeps the result in a one-slot `ImageCache` with a `wanted` and a `shown` picture. The file is 410 lines and its tests 692.

- `decode_trusted_square` and `rasterise_trusted_svg` (`crates/torchsnap-ui/src/image.rs:77, 366`) have this page as their only caller. Together with the todo on untrusted SVG (`01M8MKFYYFBJXYK3JAQAN64Y3S`), the emblem is what keeps `resvg` among the app's own dependencies.
- Proposal: render the emblem's two looks, already cropped, at 1x and 2x when the asset is built (a `just` recipe beside the tray icon's, outputs tracked as the repository's asset rule for unpinned tools says, or built if the tool is pinned), ship them as WebP like the mascots, and draw them with `img()`. The lift and the address stay as they are. `rasterise`, `with_rim`, `crop_to_frame`, `rim_key`, the picture cache and the trusted SVG path go.
- What it loses: the rim follows `AppColors::emblem_rim` only through a rebuild of the asset, and a scale other than 1x or 2x gets a scaled 2x picture.
- To assess: whether the rim colour is ever meant to change with a theme at run time. If not, nothing is lost.
