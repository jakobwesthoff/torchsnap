// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Result icons: decoded off the main thread at the size they are drawn,
//! held in a bounded cache, and dropped from the window's atlas on
//! eviction. GPUI's own image caches never evict, and an `img()` from
//! encoded bytes keeps the full decoded frame (256x256 for a host app
//! icon) for the life of the process.
//!
//! Hero icons are drawn by `svg()` from `torchsnap_ui::assets`.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, RenderImage, Window};
use image::{Frame, RgbaImage};
use smallvec::SmallVec;

use crate::ports::launcher::{EntryIcon, IconBytes, IconFormat};

/// Wraps RGBA pixels as the BGRA frame GPUI's renderer expects.
pub fn render_image_from_rgba(mut rgba: RgbaImage) -> RenderImage {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RenderImage::new(SmallVec::from_elem(Frame::new(rgba), 1))
}

/// Decodes an icon and scales it to `pixel_size` square. Runs on a
/// background thread.
pub fn decode_icon(icon: &IconBytes, pixel_size: u32) -> Option<RenderImage> {
    if icon.format == IconFormat::Svg {
        return rasterise_svg(&icon.bytes, pixel_size);
    }
    let format = match icon.format {
        IconFormat::Png => image::ImageFormat::Png,
        IconFormat::Webp => image::ImageFormat::WebP,
        IconFormat::Ico => image::ImageFormat::Ico,
        IconFormat::Jpeg => image::ImageFormat::Jpeg,
        IconFormat::Gif => image::ImageFormat::Gif,
        IconFormat::Svg => unreachable!("an SVG is rasterised above"),
    };
    let decoded = image::load_from_memory_with_format(&icon.bytes, format)
        .inspect_err(|error| log::debug!("an icon did not decode: {error}"))
        .ok()?;
    let rgba = if decoded.width() == pixel_size && decoded.height() == pixel_size {
        decoded.into_rgba8()
    } else {
        image::imageops::resize(
            &decoded.into_rgba8(),
            pixel_size,
            pixel_size,
            image::imageops::FilterType::Lanczos3,
        )
    };
    Some(render_image_from_rgba(rgba))
}

/// Rasterises an SVG to `pixel_size` square with GPUI's own renderer, so
/// an icon looks like any other SVG the app draws. The renderer loads the
/// system fonts at its first use; icons rarely carry text.
fn rasterise_svg(bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    use gpui::{DevicePixels, SvgRenderer, SvgSize, size};
    use std::sync::LazyLock;

    static RENDERER: LazyLock<SvgRenderer> = LazyLock::new(|| SvgRenderer::new(Arc::new(())));

    let svg = RENDERER
        .parse_svg(bytes)
        .inspect_err(|error| log::warn!("an SVG icon does not parse: {error}"))
        .ok()?;
    let side = DevicePixels(i32::try_from(pixel_size).ok()?);
    let image = RENDERER
        .render_parsed(&svg, SvgSize::ExactSize(size(side, side)))
        .inspect_err(|error| log::warn!("an SVG icon does not render: {error}"))
        .ok()?;
    Arc::into_inner(image)
}

// =========================================================
// Cache of decoded asset icons
// =========================================================

/// What the cache is keyed by: the icon and the pixel size it was decoded
/// at, which follows the window's scale factor.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconKey {
    pub icon: EntryIcon,
    pub pixel_size: u32,
}

impl IconKey {
    pub fn new(icon: EntryIcon, pixel_size: u32) -> Self {
        Self { icon, pixel_size }
    }
}

pub enum IconState {
    /// A decode is running.
    Loading,
    Ready(Arc<RenderImage>),
    /// Unreadable or undecodable; not retried until the cache is cleared.
    Failed,
}

/// Decoded icons by `IconKey`, least recently used first in `recency`.
pub struct IconCache {
    capacity: usize,
    recency: Vec<IconKey>,
    icons: HashMap<IconKey, IconState>,
}

impl IconCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            recency: Vec::new(),
            icons: HashMap::new(),
        }
    }

    /// The icon's state, marking it as used. `None` means nobody asked for
    /// it yet: the caller starts a decode and records `Loading`.
    pub fn get(&mut self, icon: &IconKey) -> Option<&IconState> {
        if self.icons.contains_key(icon) {
            self.recency.retain(|known| known != icon);
            self.recency.push(icon.clone());
        }
        self.icons.get(icon)
    }

    /// The icon's state without marking it as used, for drawing.
    pub fn peek(&self, icon: &IconKey) -> Option<&IconState> {
        self.icons.get(icon)
    }

    pub fn mark_loading(&mut self, icon: IconKey) {
        self.recency.push(icon.clone());
        self.icons.insert(icon, IconState::Loading);
    }

    /// Stores a finished decode and evicts the least recently used icons
    /// beyond the capacity, removing their textures from the atlas. A
    /// result this cache did not ask for is dropped.
    pub fn finish(
        &mut self,
        icon: IconKey,
        image: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !matches!(self.icons.get(&icon), Some(IconState::Loading)) {
            return;
        }
        let state = image.map_or(IconState::Failed, IconState::Ready);
        self.icons.insert(icon, state);
        while self.recency.len() > self.capacity {
            let evicted = self.recency.remove(0);
            if let Some(IconState::Ready(image)) = self.icons.remove(&evicted) {
                cx.drop_image(image, Some(window));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn png(width: u32, height: u32) -> IconBytes {
        let image = RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encoding to memory cannot fail");
        IconBytes {
            format: IconFormat::Png,
            bytes,
        }
    }

    #[test]
    fn decoding_scales_to_the_drawn_size_and_swaps_to_bgra() {
        let image = decode_icon(&png(256, 256), 72).expect("valid png");
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (72, 72));
        let bytes = image.as_bytes(0).expect("one frame");
        assert_eq!(&bytes[..4], &[30, 20, 10, 255]);
    }

    #[test]
    fn undecodable_bytes_give_none() {
        let broken = IconBytes {
            format: IconFormat::Webp,
            bytes: vec![1, 2, 3],
        };
        assert!(decode_icon(&broken, 72).is_none());
    }

    #[test]
    fn a_picture_that_does_not_decode_is_logged_with_the_cause() {
        let broken = IconBytes {
            format: IconFormat::Png,
            bytes: vec![1, 2, 3],
        };

        let records = crate::test_support::log_capture::logged_during(|| {
            assert!(decode_icon(&broken, 72).is_none());
        });

        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].level, log::Level::Debug);
        assert!(
            records[0].message.starts_with("an icon did not decode: "),
            "{}",
            records[0].message
        );
    }

    #[gpui::test]
    fn the_cache_evicts_the_least_recently_used(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = IconCache::new(2);
            let icon = |name: &str| IconKey::new(EntryIcon::AssetIcon(PathBuf::from(name)), 4);
            let image = || decode_icon(&png(4, 4), 4).map(Arc::new);

            for name in ["a", "b"] {
                assert!(cache.get(&icon(name)).is_none());
                cache.mark_loading(icon(name));
                cache.finish(icon(name), image(), window, cx);
            }
            // Touching `a` makes `b` the oldest.
            assert!(matches!(cache.get(&icon("a")), Some(IconState::Ready(_))));
            cache.mark_loading(icon("c"));
            cache.finish(icon("c"), None, window, cx);

            assert_eq!(cache.icons.len(), 2);
            assert!(cache.get(&icon("b")).is_none());
            assert!(matches!(cache.get(&icon("c")), Some(IconState::Failed)));
        });
    }

    #[gpui::test]
    fn one_icon_at_two_pixel_sizes_is_two_entries(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = IconCache::new(4);
            let at = |pixel_size| {
                IconKey::new(EntryIcon::AssetIcon(PathBuf::from("app.png")), pixel_size)
            };
            cache.mark_loading(at(36));
            cache.finish(
                at(36),
                decode_icon(&png(4, 4), 36).map(Arc::new),
                window,
                cx,
            );

            // A window on a screen with another scale factor asks for its
            // own decode instead of drawing the 36 px one.
            assert!(matches!(cache.peek(&at(36)), Some(IconState::Ready(_))));
            assert!(cache.peek(&at(72)).is_none());
        });
    }

    #[gpui::test]
    fn peeking_does_not_count_as_use(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = IconCache::new(2);
            let icon = |name: &str| IconKey::new(EntryIcon::AssetIcon(PathBuf::from(name)), 4);
            let image = || decode_icon(&png(4, 4), 4).map(Arc::new);

            for name in ["a", "b"] {
                cache.mark_loading(icon(name));
                cache.finish(icon(name), image(), window, cx);
            }
            // Peeking at `a` leaves it the oldest, so `c` evicts it.
            assert!(matches!(cache.peek(&icon("a")), Some(IconState::Ready(_))));
            assert!(cache.peek(&icon("z")).is_none());
            cache.mark_loading(icon("c"));
            cache.finish(icon("c"), image(), window, cx);

            assert!(cache.peek(&icon("a")).is_none());
            assert!(matches!(cache.peek(&icon("b")), Some(IconState::Ready(_))));
        });
    }
}
