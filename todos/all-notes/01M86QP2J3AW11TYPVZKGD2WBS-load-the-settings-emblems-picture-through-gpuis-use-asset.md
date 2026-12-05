---
title: "Load the settings emblem's picture through GPUI's use_asset"
kind: refactor
component: ui
impact: low
origin: discussion
tags: [gpui-rewrite, memory]
---
# Load the settings emblem's picture through GPUI's use_asset

Found on 2026-11-24 while walking through the settings emblem in a GPUI
learning session. `EmblemLink`
(`crates/torchsnap-app/src/windows/settings/pages/emblem.rs`) makes its
picture off the main thread with a state machine of its own, where GPUI
has an idiom for "make a value once in the background and redraw when
it is ready". Jakob decided on 2026-11-24 to switch to it.

## Today

`ensure_picture` keeps an `ImageCache<u32>` with one slot, a `wanted`
key and the `shown` picture, starts a `cx.spawn_in` that rasterises on
the background executor, finishes it in an `update_in` wrapped in
`ignore_released`, and `with_rasteriser` registers an `on_release` that
drops the shown picture from the window's atlas. That is about 60 lines
for one picture. Each new settings window starts with an empty cache
and rasterises again.

## The GPUI idiom

An `Asset` (`crates/gpui/src/asset_cache.rs`, line 99) whose `load`
returns the future, and `Window::use_asset` in `render`
(`crates/gpui/src/window.rs`, around line 4298). GPUI runs the load on
the background executor (`asset_cache.rs`, line 28), loads one source
once, and redraws the view when it is ready. A probe on 2026-11-24
confirmed both: an `Asset` that makes a `RenderImage` loaded once
across repeated draws, and the view showed the picture after the load.

```rust
/// The emblem as a picture for one rim and one pixel size.
enum EmblemPicture {}

impl Asset for EmblemPicture {
    /// Rim as RGBA bytes, raster side, scale factor bits, and the
    /// rasteriser, so tests can still hand in `solid` or `broken`.
    type Source = PictureKey;
    type Output = Option<Arc<RenderImage>>;

    fn load(key: PictureKey, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move { (key.rasterise)(key.rim(), key.side, key.scale_factor()).map(Arc::new) }
    }
}

// In render: a picture still being made leaves the last one on screen.
if let Some(picture) = window.use_asset::<EmblemPicture>(&key, cx).flatten() {
    self.shown = Some(picture);
}
```

`ImageCache`, `wanted`, the spawn and the release hook go away, and
every settings window shares the picture.

## The trade, accepted

GPUI's asset cache keeps every loaded picture for the life of the
process, and a window's atlas keeps every texture it drew until the
window closes. For the emblem that is one picture per appearance and
screen scale, a 189 px square of about 140 KB at a scale of 2. The bounded
`ImageCache` of `crates/torchsnap-ui/src/image.rs` stays for lists,
whose module doc names the missing eviction as its reason. Jakob
accepted keeping the emblem's few pictures on 2026-11-24.

## Tests

The emblem tests that count rasterisations and check the change of
appearance (`emblem/tests.rs`, from
`the_picture_arrives_once_and_a_change_of_appearance_makes_a_new_one`
on) need a review: the cache is app-wide, so a test that opens two
windows sees one load.

## Also found by Fable

Found again in the review of 2026-11-29 (rendering). I would go one step further than `use_asset` and remove the work instead of moving it.

The emblem is one fixed picture in two looks (plain, and with a pale rim for the dark appearance). At run time the page rasterises `assets/snappy-emblem-feathered.svg` with resvg at the window's pixel size (`rasterise`, `emblem.rs:187-196`), tints and blurs the picture's alpha into a rim (`with_rim`, 150 to 165), crops it to a frame computed from six constants (`crop_to_frame`, 170 to 185), packs the rim colour into a cache key (`rim_key`, 202 to 209) and keeps the result in a one-slot `ImageCache` with a `wanted` and a `shown` picture. The file is 410 lines and its tests 692.

- `decode_trusted_square` and `rasterise_trusted_svg` (`crates/torchsnap-ui/src/image.rs:77, 366`) have this page as their only caller. Together with the todo on untrusted SVG (`01M8MKFYYFBJXYK3JAQAN64Y3S`), the emblem is what keeps `resvg` among the app's own dependencies.
- Proposal: render the emblem's two looks, already cropped, at 1x and 2x when the asset is built (a `just` recipe beside the tray icon's, outputs tracked as the repository's asset rule for unpinned tools says, or built if the tool is pinned), ship them as WebP like the mascots, and draw them with `img()`. The lift and the address stay as they are. `rasterise`, `with_rim`, `crop_to_frame`, `rim_key`, the picture cache and the trusted SVG path go.
- What it loses: the rim follows `AppColors::emblem_rim` only through a rebuild of the asset, and a scale other than 1x or 2x gets a scaled 2x picture.
- To assess: whether the rim colour is ever meant to change with a theme at run time. If not, nothing is lost.
