// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pictures for a list: decoded off the main thread at the size they are
//! drawn, held in a bounded cache, and dropped from the window's atlas on
//! eviction. GPUI's own image caches never evict, and an `img()` from
//! encoded bytes keeps the full decoded frame (256x256 for a host app
//! icon) for the life of the process.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use gpui::{App, ImageFormat, RenderImage, Window};
use image::{Frame, RgbaImage};
use smallvec::SmallVec;

/// The format a file extension names, if [`decode_square`] can decode it.
pub fn format_from_extension(extension: &str) -> Option<ImageFormat> {
    match extension.to_ascii_lowercase().as_str() {
        "png" => Some(ImageFormat::Png),
        "webp" => Some(ImageFormat::Webp),
        "ico" => Some(ImageFormat::Ico),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "gif" => Some(ImageFormat::Gif),
        "svg" => Some(ImageFormat::Svg),
        _ => None,
    }
}

/// Wraps RGBA pixels as the BGRA frame GPUI's renderer expects.
pub fn render_image_from_rgba(mut rgba: RgbaImage) -> RenderImage {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RenderImage::new(SmallVec::from_elem(Frame::new(rgba), 1))
}

/// The first frame of `image` as RGBA, the inverse of
/// [`render_image_from_rgba`]. `None` for an image without a frame.
pub fn rgba_from_render_image(image: &RenderImage) -> Option<RgbaImage> {
    let size = image.size(0);
    let mut bytes = image.as_bytes(0)?.to_vec();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RgbaImage::from_raw(
        u32::try_from(size.width.0).ok()?,
        u32::try_from(size.height.0).ok()?,
        bytes,
    )
}

/// Decodes an image of `format` and scales it to `pixel_size` square. `None`
/// for bytes that do not decode and for the formats the enabled decoders
/// lack (BMP, TIFF, PNM). Only the first frame of a GIF is drawn. Runs on a
/// background thread.
pub fn decode_square(format: ImageFormat, bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    let format = match format {
        ImageFormat::Svg => return rasterise_svg(bytes, pixel_size),
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Webp => image::ImageFormat::WebP,
        ImageFormat::Ico => image::ImageFormat::Ico,
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Gif => image::ImageFormat::Gif,
        ImageFormat::Bmp | ImageFormat::Tiff | ImageFormat::Pnm => return None,
    };
    let decoded = image::load_from_memory_with_format(bytes, format)
        .inspect_err(|error| log::debug!("an image did not decode: {error}"))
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
/// a picture looks like any other SVG the app draws. The renderer loads
/// the system fonts at its first use; icons rarely carry text.
fn rasterise_svg(bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    use gpui::{DevicePixels, SvgRenderer, SvgSize, size};
    use std::sync::LazyLock;

    static RENDERER: LazyLock<SvgRenderer> = LazyLock::new(|| SvgRenderer::new(Arc::new(())));

    let svg = RENDERER
        .parse_svg(bytes)
        .inspect_err(|error| log::warn!("an SVG image does not parse: {error}"))
        .ok()?;
    let side = DevicePixels(i32::try_from(pixel_size).ok()?);
    let image = RENDERER
        .render_parsed(&svg, SvgSize::ExactSize(size(side, side)))
        .inspect_err(|error| log::warn!("an SVG image does not render: {error}"))
        .ok()?;
    Arc::into_inner(image)
}

// =========================================================
// Cache of decoded images
// =========================================================

/// What the cache is keyed by: the picture and the pixel size it was
/// decoded at, which follows the window's scale factor.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageKey<K> {
    pub source: K,
    pub pixel_size: u32,
}

impl<K> ImageKey<K> {
    pub fn new(source: K, pixel_size: u32) -> Self {
        Self { source, pixel_size }
    }
}

pub enum ImageState {
    /// A decode is running.
    Loading,
    Ready(Arc<RenderImage>),
    /// Unreadable or undecodable; not retried until the cache is cleared.
    Failed,
}

/// Decoded images by [`ImageKey`], least recently used first in `recency`.
pub struct ImageCache<K> {
    capacity: usize,
    recency: Vec<ImageKey<K>>,
    images: HashMap<ImageKey<K>, ImageState>,
}

impl<K: Hash + Eq + Clone> ImageCache<K> {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            recency: Vec::new(),
            images: HashMap::new(),
        }
    }

    /// The image's state, marking it as used. `None` means nobody asked
    /// for it yet: the caller starts a decode and records `Loading`.
    pub fn get(&mut self, key: &ImageKey<K>) -> Option<&ImageState> {
        if self.images.contains_key(key) {
            self.recency.retain(|known| known != key);
            self.recency.push(key.clone());
        }
        self.images.get(key)
    }

    /// The image's state without marking it as used, for drawing.
    pub fn peek(&self, key: &ImageKey<K>) -> Option<&ImageState> {
        self.images.get(key)
    }

    pub fn mark_loading(&mut self, key: ImageKey<K>) {
        self.recency.push(key.clone());
        self.images.insert(key, ImageState::Loading);
    }

    /// Stores a finished decode and evicts the least recently used images
    /// beyond the capacity, removing their textures from the atlas. A
    /// result this cache did not ask for is dropped.
    pub fn finish(
        &mut self,
        key: ImageKey<K>,
        image: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !matches!(self.images.get(&key), Some(ImageState::Loading)) {
            return;
        }
        let state = image.map_or(ImageState::Failed, ImageState::Ready);
        self.images.insert(key, state);
        while self.recency.len() > self.capacity {
            let evicted = self.recency.remove(0);
            if let Some(ImageState::Ready(image)) = self.images.remove(&evicted) {
                cx.drop_image(image, Some(window));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(format: image::ImageFormat, width: u32, height: u32) -> Vec<u8> {
        let image = RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .expect("encoding to memory cannot fail");
        bytes
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        encode(image::ImageFormat::Png, width, height)
    }

    #[test]
    fn decoding_scales_to_the_drawn_size_and_swaps_to_bgra() {
        let image = decode_square(ImageFormat::Png, &png(256, 256), 72).expect("valid png");
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (72, 72));
        let bytes = image.as_bytes(0).expect("one frame");
        assert_eq!(&bytes[..4], &[30, 20, 10, 255]);
    }

    #[test]
    fn an_image_already_at_the_drawn_size_keeps_its_pixels() {
        let image = decode_square(ImageFormat::Png, &png(8, 8), 8).expect("valid png");
        assert_eq!(
            &image.as_bytes(0).expect("one frame")[..4],
            &[30, 20, 10, 255]
        );
    }

    #[test]
    fn a_non_square_image_is_stretched_to_the_square() {
        let image = decode_square(ImageFormat::Png, &png(16, 4), 12).expect("valid png");
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (12, 12));
    }

    #[test]
    fn every_raster_format_decodes() {
        let formats = [
            (ImageFormat::Png, image::ImageFormat::Png),
            (ImageFormat::Webp, image::ImageFormat::WebP),
            (ImageFormat::Jpeg, image::ImageFormat::Jpeg),
            (ImageFormat::Gif, image::ImageFormat::Gif),
            (ImageFormat::Ico, image::ImageFormat::Ico),
        ];
        for (format, encoder) in formats {
            let bytes = encode(encoder, 16, 16);
            let image = decode_square(format, &bytes, 8)
                .unwrap_or_else(|| panic!("{format:?} did not decode"));
            assert_eq!(image.size(0).width.0, 8, "{format:?}");
        }
    }

    #[test]
    fn an_svg_is_rasterised_at_the_drawn_size() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="#102030"/></svg>"##;
        let image = decode_square(ImageFormat::Svg, svg, 16).expect("valid svg");
        assert_eq!(image.size(0).width.0, 16);
    }

    #[test]
    fn a_broken_svg_gives_none() {
        assert!(decode_square(ImageFormat::Svg, b"<svg", 16).is_none());
    }

    #[test]
    fn formats_no_decoder_is_enabled_for_give_none() {
        for format in [ImageFormat::Bmp, ImageFormat::Tiff, ImageFormat::Pnm] {
            assert!(decode_square(format, &png(4, 4), 4).is_none(), "{format:?}");
        }
    }

    #[test]
    fn undecodable_bytes_give_none() {
        assert!(decode_square(ImageFormat::Webp, &[1, 2, 3], 72).is_none());
        assert!(decode_square(ImageFormat::Png, &[], 72).is_none());
    }

    #[test]
    fn extensions_name_their_formats_in_any_case() {
        assert_eq!(format_from_extension("PNG"), Some(ImageFormat::Png));
        assert_eq!(format_from_extension("jpg"), Some(ImageFormat::Jpeg));
        assert_eq!(format_from_extension("jpeg"), Some(ImageFormat::Jpeg));
        assert_eq!(format_from_extension("svg"), Some(ImageFormat::Svg));
        assert_eq!(format_from_extension("ico"), Some(ImageFormat::Ico));
        assert_eq!(format_from_extension("txt"), None);
        assert_eq!(format_from_extension(""), None);
    }

    fn key(name: &str, pixel_size: u32) -> ImageKey<String> {
        ImageKey::new(name.to_owned(), pixel_size)
    }

    fn decoded() -> Option<Arc<RenderImage>> {
        decode_square(ImageFormat::Png, &png(4, 4), 4).map(Arc::new)
    }

    #[gpui::test]
    fn the_cache_evicts_the_least_recently_used(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = ImageCache::new(2);
            for name in ["a", "b"] {
                assert!(cache.get(&key(name, 4)).is_none());
                cache.mark_loading(key(name, 4));
                cache.finish(key(name, 4), decoded(), window, cx);
            }
            // Touching `a` makes `b` the oldest.
            assert!(matches!(
                cache.get(&key("a", 4)),
                Some(ImageState::Ready(_))
            ));
            cache.mark_loading(key("c", 4));
            cache.finish(key("c", 4), None, window, cx);

            assert_eq!(cache.images.len(), 2);
            assert!(cache.get(&key("b", 4)).is_none());
            assert!(matches!(cache.get(&key("c", 4)), Some(ImageState::Failed)));
        });
    }

    #[gpui::test]
    fn one_image_at_two_pixel_sizes_is_two_entries(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = ImageCache::new(4);
            cache.mark_loading(key("app.png", 36));
            cache.finish(key("app.png", 36), decoded(), window, cx);

            // A window on a screen with another scale factor asks for its
            // own decode instead of drawing the 36 px one.
            assert!(matches!(
                cache.peek(&key("app.png", 36)),
                Some(ImageState::Ready(_))
            ));
            assert!(cache.peek(&key("app.png", 72)).is_none());
        });
    }

    #[gpui::test]
    fn peeking_does_not_count_as_use(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = ImageCache::new(2);
            for name in ["a", "b"] {
                cache.mark_loading(key(name, 4));
                cache.finish(key(name, 4), decoded(), window, cx);
            }
            // Peeking at `a` leaves it the oldest, so `c` evicts it.
            assert!(matches!(
                cache.peek(&key("a", 4)),
                Some(ImageState::Ready(_))
            ));
            assert!(cache.peek(&key("z", 4)).is_none());
            cache.mark_loading(key("c", 4));
            cache.finish(key("c", 4), decoded(), window, cx);

            assert!(cache.peek(&key("a", 4)).is_none());
            assert!(matches!(
                cache.peek(&key("b", 4)),
                Some(ImageState::Ready(_))
            ));
        });
    }

    #[gpui::test]
    fn a_result_nobody_asked_for_is_dropped(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = ImageCache::new(2);
            cache.finish(key("stray", 4), decoded(), window, cx);
            assert!(cache.peek(&key("stray", 4)).is_none());
        });
    }

    #[test]
    fn pixels_survive_the_trip_through_a_render_image() {
        let mut rgba = RgbaImage::new(2, 1);
        rgba.put_pixel(0, 0, image::Rgba([10, 20, 30, 255]));
        rgba.put_pixel(1, 0, image::Rgba([200, 100, 50, 128]));
        let render = render_image_from_rgba(rgba.clone());
        assert_eq!(rgba_from_render_image(&render), Some(rgba));
    }
}
