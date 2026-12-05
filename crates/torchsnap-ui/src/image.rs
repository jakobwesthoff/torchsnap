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

use crate::svg_policy::{self, Refusal};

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
///
/// For pictures from outside the app: an SVG is rendered at most
/// [`MAX_UNTRUSTED_RASTER_SIDE`] pixels square. See [`decode_trusted_square`]
/// for a picture the app ships.
pub fn decode_square(format: ImageFormat, bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    decode(format, bytes, pixel_size, MAX_UNTRUSTED_RASTER_SIDE)
}

/// [`decode_square`] for a picture the app ships: an SVG may be rendered up
/// to [`MAX_RASTER_SIDE`] pixels square. The SVG still passes every check
/// of an SVG from outside the app.
pub fn decode_trusted_square(
    format: ImageFormat,
    bytes: &[u8],
    pixel_size: u32,
) -> Option<RenderImage> {
    decode(format, bytes, pixel_size, MAX_RASTER_SIDE)
}

fn decode(
    format: ImageFormat,
    bytes: &[u8],
    pixel_size: u32,
    max_svg_side: u32,
) -> Option<RenderImage> {
    let format = match format {
        ImageFormat::Svg => return rasterise_svg(bytes, pixel_size, max_svg_side),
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

// =========================================================
// SVG from outside the app
// =========================================================
//
// A picture's SVG can come from a plug-in or from a website, so it is
// rasterised here with options the app owns instead of through GPUI's
// `SvgRenderer`, whose usvg options cannot be changed by a caller and
// whose image resolver reads any file an `<image href>` names. The
// rules below keep an SVG to what it draws itself.

/// The longest side of a raster picture embedded in an SVG as a data
/// URL. The header is read before any pixel is decoded.
const MAX_EMBEDDED_EDGE: u32 = 1024;

/// The most XML nodes a document may have. usvg's own limit is a
/// million elements.
const MAX_SVG_NODES: u32 = 100_000;

/// The longest side of a pixmap, the clamp GPUI's renderer applies to
/// protect the texture allocation. It holds for SVG the app ships.
const MAX_RASTER_SIDE: u32 = 8192;

/// The longest side an SVG from outside the app is rendered at. Layers
/// of a drawing grow with the square of the side, and icons are drawn at
/// a fraction of this.
const MAX_UNTRUSTED_RASTER_SIDE: u32 = 512;

/// The side a square of `pixel_size` is rendered at, at most `max_side`.
fn clamped_side(pixel_size: u32, max_side: u32) -> u32 {
    pixel_size.min(max_side)
}

/// Resolves the data URL of an `<image>`: a PNG, JPEG or WebP of at
/// most [`MAX_EMBEDDED_EDGE`] per side.
///
/// A GIF is refused because resvg sizes its decode by the first frame
/// while the `image` crate reports the logical screen, so the header
/// check would not bound it. A nested SVG is refused because it would
/// be parsed with these options again, entities and all.
fn embedded_raster(
    mime: &str,
    data: Arc<Vec<u8>>,
    _options: &resvg::usvg::Options,
) -> Option<resvg::usvg::ImageKind> {
    use resvg::usvg::ImageKind;

    let format = match mime {
        "image/png" => image::ImageFormat::Png,
        "image/jpeg" | "image/jpg" => image::ImageFormat::Jpeg,
        "image/webp" => image::ImageFormat::WebP,
        _ => return None,
    };
    // The format comes from the mime type and not from the content, so a
    // picture that is something else than it says fails here.
    let (width, height) =
        image::ImageReader::with_format(std::io::Cursor::new(data.as_slice()), format)
            .into_dimensions()
            .inspect_err(|error| {
                log::debug!("an embedded SVG image has no readable header: {error}")
            })
            .ok()?;
    if width > MAX_EMBEDDED_EDGE || height > MAX_EMBEDDED_EDGE {
        log::warn!("an embedded SVG image of {width}x{height} pixels is over the limit");
        return None;
    }
    Some(match format {
        image::ImageFormat::Png => ImageKind::PNG(data),
        image::ImageFormat::Jpeg => ImageKind::JPEG(data),
        _ => ImageKind::WEBP(data),
    })
}

/// The usvg options for an SVG from outside the app: no `<image href>`
/// names a path, and the system fonts load at the first text.
fn svg_options() -> resvg::usvg::Options<'static> {
    use resvg::usvg::{self, fontdb};
    use std::sync::LazyLock;

    static SYSTEM_FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
        let mut fonts = fontdb::Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    });

    let select_font = usvg::FontResolver::default_font_selector();
    usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(embedded_raster),
            resolve_string: Box::new(|href, _| {
                log::debug!("an SVG image names '{href}', which is not drawn");
                None
            }),
        },
        font_resolver: usvg::FontResolver {
            select_font: Box::new(move |font, fonts| {
                if fonts.is_empty() {
                    *fonts = SYSTEM_FONTS.clone();
                }
                select_font(font, fonts)
            }),
            select_fallback: usvg::FontResolver::default_fallback_selector(),
        },
        ..usvg::Options::default()
    }
}

/// Parses an SVG from outside the app, refusing what costs more than
/// the picture is worth:
///
/// - gzip data, which usvg expands without a limit (the UTF-8 check
///   would refuse it too, but names no reason);
/// - a declared entity, which roxmltree expands without a limit at the
///   top level of the document (a plain `<!DOCTYPE>` still parses);
/// - more than [`MAX_SVG_NODES`] nodes, and whatever [`svg_policy`]
///   refuses: styles with combinators, markers, and documents that
///   expand to too much once `<use>` and references are followed;
/// - a pattern or a filter anywhere, because resvg allocates a
///   pattern's tile and a filter's region at their own size times the
///   scale, with no clamp, so a tiny document can ask for gigabytes.
fn parse_svg(bytes: &[u8]) -> Result<resvg::usvg::Tree, Refusal> {
    use resvg::usvg;

    if bytes.starts_with(&[0x1f, 0x8b]) {
        return Err(Refusal::Compressed);
    }
    let text = std::str::from_utf8(bytes).map_err(|_not_utf8| Refusal::NotUtf8)?;
    if text.contains("<!ENTITY") {
        return Err(Refusal::Entity);
    }
    let document = usvg::roxmltree::Document::parse_with_options(
        text,
        usvg::roxmltree::ParsingOptions {
            allow_dtd: true,
            nodes_limit: MAX_SVG_NODES,
            ..Default::default()
        },
    )
    .map_err(|error| Refusal::Unparsable(error.to_string()))?;
    svg_policy::check(&document)?;
    let tree = usvg::Tree::from_xmltree(&document, &svg_options())
        .map_err(|error| Refusal::Unparsable(error.to_string()))?;
    if !tree.patterns().is_empty() {
        return Err(Refusal::Pattern);
    }
    if !tree.filters().is_empty() {
        return Err(Refusal::Filter);
    }
    Ok(tree)
}

/// Rasterises an SVG from outside the app to `pixel_size` square. The
/// scaling and the colour conversion are those of GPUI's renderer, so a
/// picture looks like any other SVG the app draws.
fn rasterise_svg(bytes: &[u8], pixel_size: u32, max_side: u32) -> Option<RenderImage> {
    let tree = parse_svg(bytes)
        .inspect_err(|refusal| log::warn!("an SVG image is not drawn: {refusal}"))
        .ok()?;
    let side = clamped_side(pixel_size, max_side);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(side, side)?;
    let tree_size = tree.size();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(
            side as f32 / tree_size.width(),
            side as f32 / tree_size.height(),
        ),
        &mut pixmap.as_mut(),
    );

    // tiny-skia keeps premultiplied alpha; the frame wants straight
    // alpha, divided the way GPUI divides it so the pixels match.
    let mut rgba = pixmap.take();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = pixel[3];
        if alpha > 0 {
            let alpha = f32::from(alpha) / 255.;
            for channel in &mut pixel[..3] {
                *channel = (f32::from(*channel) / alpha) as u8;
            }
        }
    }
    Some(render_image_from_rgba(RgbaImage::from_raw(
        side, side, rgba,
    )?))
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

    // =========================================================
    // SVG from outside the app
    // =========================================================
    //
    // Every fixture draws something when nothing is refused, so an
    // assertion that the picture is blank can only hold because the
    // content was refused.

    const SVG_HEAD: &str =
        r#"xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink""#;

    fn render_svg(svg: &str, side: u32) -> Option<RgbaImage> {
        decode_square(ImageFormat::Svg, svg.as_bytes(), side)
            .and_then(|image| rgba_from_render_image(&image))
    }

    fn has_ink(image: &RgbaImage) -> bool {
        image.pixels().any(|pixel| pixel.0[3] > 0)
    }

    /// Whether `svg` drew anything at 16 px.
    fn draws(svg: &str) -> bool {
        render_svg(svg, 16).is_some_and(|image| has_ink(&image))
    }

    fn image_svg(href: &str) -> String {
        format!(
            r#"<svg {SVG_HEAD} width="16" height="16"><image x="0" y="0" width="16" height="16" preserveAspectRatio="none" href="{href}"/></svg>"#
        )
    }

    fn data_url(mime: &str, bytes: &[u8]) -> String {
        use base64::Engine as _;
        format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    }

    const SQUARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#000"/></svg>"##;

    fn png_file(dir: &std::path::Path, name: &str) -> String {
        let path = dir.join(name);
        std::fs::write(&path, png(8, 8)).expect("the temp dir is writable");
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn an_embedded_png_data_url_still_draws() {
        assert!(draws(&image_svg(&data_url("image/png", &png(8, 8)))));
    }

    #[test]
    fn an_image_href_naming_a_local_png_draws_nothing_of_it() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = png_file(dir.path(), "foreign.png");
        assert!(!draws(&image_svg(&path)), "the file was drawn");
    }

    #[test]
    fn an_image_href_naming_a_local_svg_draws_nothing_of_it() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("foreign.svg");
        std::fs::write(&path, SQUARE).expect("the temp dir is writable");
        assert!(
            !draws(&image_svg(&path.to_string_lossy())),
            "the file was drawn"
        );
    }

    /// A filter is refused as a whole, so the file is never asked for. The
    /// resolver alone refuses it too (`the_resolver_for_strings_resolves_nothing`).
    #[test]
    fn a_feimage_href_naming_a_local_png_draws_nothing_of_it() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = png_file(dir.path(), "foreign.png");
        let svg = |href: &str| {
            format!(
                r#"<svg {SVG_HEAD} width="16" height="16"><filter id="f" x="0" y="0" width="1" height="1"><feImage href="{href}" x="0" y="0" width="16" height="16"/></filter><rect width="16" height="16" filter="url(#f)"/></svg>"#
            )
        };
        assert!(!draws(&svg(&path)), "the file was drawn");
    }

    #[cfg(unix)]
    #[test]
    fn an_image_href_naming_a_fifo_returns() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let fifo = dir.path().join("pipe");
        #[expect(clippy::disallowed_methods, reason = "the test waits for mkfifo")]
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo exists on unix");
        assert!(made.success());

        // Opening a FIFO for reading blocks until a writer shows up. The
        // render runs on its own thread so that a resolver which opens the
        // path fails this test at the timeout instead of hanging the run.
        let svg = image_svg(&fifo.to_string_lossy());
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            sender
                .send(render_svg(&svg, 16))
                .expect("the test still waits for the result");
        });
        #[expect(clippy::disallowed_methods, reason = "the test waits for the render")]
        let drawn = receiver
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("the render returned without opening the FIFO");
        assert!(drawn.is_none_or(|image| !has_ink(&image)));
    }

    #[test]
    fn a_data_url_labelled_svg_draws_nothing() {
        let nested = data_url("image/svg+xml", SQUARE.as_bytes());
        assert!(!draws(&image_svg(&nested)), "the nested SVG was drawn");
    }

    /// Documents the behaviour: usvg cannot size SVG bytes labelled as a
    /// PNG and drops the image, with or without the host's resolver.
    #[test]
    fn a_data_url_with_a_lying_mime_draws_nothing() {
        let lying = data_url("image/png", SQUARE.as_bytes());
        assert!(!draws(&image_svg(&lying)));
    }

    #[test]
    fn a_gif_data_url_draws_nothing() {
        let gif = data_url("image/gif", &encode(image::ImageFormat::Gif, 8, 8));
        assert!(!draws(&image_svg(&gif)), "the GIF was drawn");
    }

    #[test]
    fn an_embedded_raster_at_the_cap_draws() {
        assert!(draws(&image_svg(&data_url("image/png", &png(1024, 1024)))));
    }

    #[test]
    fn an_embedded_raster_wider_than_the_cap_draws_nothing() {
        assert!(!draws(&image_svg(&data_url("image/png", &png(2000, 1)))));
    }

    #[test]
    fn an_embedded_raster_taller_than_the_cap_draws_nothing() {
        assert!(!draws(&image_svg(&data_url("image/png", &png(1, 2000)))));
    }

    #[test]
    fn the_embedded_rasters_of_the_other_formats_draw() {
        for (mime, format) in [
            ("image/jpeg", image::ImageFormat::Jpeg),
            ("image/webp", image::ImageFormat::WebP),
        ] {
            let bytes = encode(format, 8, 8);
            assert!(draws(&image_svg(&data_url(mime, &bytes))), "{mime}");
        }
    }

    #[test]
    fn a_gzip_compressed_svg_is_refused() {
        use std::io::Write as _;
        assert!(draws(SQUARE), "the control does not draw");
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder
            .write_all(SQUARE.as_bytes())
            .expect("writing to memory cannot fail");
        let gzipped = encoder.finish().expect("finishing in memory cannot fail");
        assert!(decode_square(ImageFormat::Svg, &gzipped, 16).is_none());
    }

    #[test]
    fn an_svg_declaring_an_entity_is_refused() {
        let declared = format!(r#"<!DOCTYPE svg [<!ENTITY a "x">]>{SQUARE}"#);
        assert!(!draws(&declared));
    }

    #[test]
    fn a_plain_doctype_still_draws() {
        let doctype = format!(
            r#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">{SQUARE}"#
        );
        assert!(draws(&doctype));
    }

    #[test]
    fn an_svg_with_more_nodes_than_the_limit_is_refused() {
        let groups = "<g/>".repeat(100_001);
        let crowded = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#000"/>{groups}</svg>"##
        );
        assert!(!draws(&crowded));
    }

    /// A pattern whose tile is ten times the drawn size: resvg would
    /// allocate the tile at that size.
    fn pattern_svg(fill_shape: &str) -> String {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><defs><pattern id="p" patternUnits="userSpaceOnUse" width="160" height="160"><rect width="160" height="160" fill="#000"/></pattern><pattern id="q" patternUnits="userSpaceOnUse" width="4" height="4"><rect width="4" height="4" fill="url(#p)"/></pattern></defs>{fill_shape}</svg>"##
        )
    }

    #[test]
    fn an_svg_with_a_pattern_fill_is_refused() {
        let plain = r##"<rect width="16" height="16" fill="#000"/>"##;
        assert!(draws(&pattern_svg(plain)), "the control does not draw");
        assert!(!draws(&pattern_svg(
            r#"<rect width="16" height="16" fill="url(#p)"/>"#
        )));
    }

    #[test]
    fn an_svg_with_a_pattern_nested_in_a_pattern_is_refused() {
        assert!(!draws(&pattern_svg(
            r#"<rect width="16" height="16" fill="url(#q)"/>"#
        )));
    }

    #[test]
    fn an_svg_with_pattern_filled_text_is_refused() {
        let text = |fill: &str| {
            format!(
                r#"<text x="0" y="14" font-size="16" font-family="Helvetica" fill="{fill}">M</text>"#
            )
        };
        assert!(
            draws(&pattern_svg(&text("#000"))),
            "the control does not draw"
        );
        assert!(!draws(&pattern_svg(&text("url(#p)"))));
    }

    #[test]
    fn text_draws_in_a_system_font() {
        for family in ["Helvetica, sans-serif", "system-ui"] {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><text x="2" y="48" font-size="48" font-family="{family}" fill="#000">M</text></svg>"##
            );
            let image = render_svg(&svg, 64).expect("the SVG parses");
            assert!(has_ink(&image), "{family}");
        }
    }

    /// The bytes GPUI's own renderer gives for `svg` at `side` px.
    fn gpui_reference(svg: &[u8], side: u32) -> RenderImage {
        use gpui::{DevicePixels, SvgRenderer, SvgSize, size};
        let renderer = SvgRenderer::new(Arc::new(()));
        let side = DevicePixels(i32::try_from(side).expect("a small side"));
        let parsed = renderer.parse_svg(svg).expect("the fixture parses");
        let image = renderer
            .render_parsed(&parsed, SvgSize::ExactSize(size(side, side)))
            .expect("the fixture renders");
        Arc::into_inner(image).expect("the only owner")
    }

    #[test]
    fn the_pixels_equal_the_pixels_of_the_gpui_renderer() {
        let translucent = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><circle cx="5" cy="5" r="4" fill="#3070b0" fill-opacity="0.4"/><rect width="5" height="5" fill="#ff8000" opacity="0.5"/></svg>"##;
        let emblem: &[u8] = include_bytes!("../../../assets/snappy-emblem-feathered.svg");
        for (svg, side) in [(translucent.as_slice(), 37), (emblem, 96)] {
            let ours = decode_square(ImageFormat::Svg, svg, side).expect("renders");
            let theirs = gpui_reference(svg, side);
            assert_eq!(ours.size(0), theirs.size(0));
            assert_eq!(ours.as_bytes(0), theirs.as_bytes(0), "{side} px");
        }
    }

    #[test]
    fn a_zero_pixel_size_gives_none() {
        assert!(decode_square(ImageFormat::Svg, SQUARE.as_bytes(), 0).is_none());
    }

    #[test]
    fn the_resolver_for_strings_resolves_nothing() {
        let options = svg_options();
        for href in [
            "icon.png",
            "../icon.png",
            "/etc/hosts",
            "file:///etc/hosts",
            "https://example.org/a.png",
        ] {
            assert!(
                (options.image_href_resolver.resolve_string)(href, &options).is_none(),
                "{href}"
            );
        }
    }

    #[test]
    fn the_side_is_clamped_to_the_largest_pixmap() {
        assert_eq!(clamped_side(16, MAX_RASTER_SIDE), 16);
        assert_eq!(
            clamped_side(MAX_RASTER_SIDE, MAX_RASTER_SIDE),
            MAX_RASTER_SIDE
        );
        assert_eq!(clamped_side(20_000, MAX_RASTER_SIDE), MAX_RASTER_SIDE);
        assert_eq!(clamped_side(20_000, MAX_UNTRUSTED_RASTER_SIDE), 512);
    }

    // =========================================================
    // Budgets of an SVG from outside the app
    // =========================================================

    const BLACK_RECT: &str = r##"<rect width="16" height="16" fill="#000"/>"##;

    fn svg16(body: &str) -> String {
        format!(r#"<svg {SVG_HEAD} width="16" height="16">{body}</svg>"#)
    }

    fn nested_groups(depth: usize, inner: &str) -> String {
        format!("{}{inner}{}", "<g>".repeat(depth), "</g>".repeat(depth))
    }

    #[test]
    fn a_style_with_a_descendant_combinator_is_refused() {
        let body = format!(
            "<style>g g g{{fill:#000}}</style>{}",
            nested_groups(8, BLACK_RECT)
        );
        assert!(!draws(&svg16(&body)));
    }

    #[test]
    fn a_style_with_a_child_combinator_is_refused() {
        let body = format!(
            "<style>g>rect{{fill:#000}}</style>{}",
            nested_groups(2, BLACK_RECT)
        );
        assert!(!draws(&svg16(&body)));
    }

    #[test]
    fn a_style_with_an_adjacent_combinator_is_refused() {
        let body = format!("<style>rect+rect{{fill:#000}}</style>{BLACK_RECT}{BLACK_RECT}");
        assert!(!draws(&svg16(&body)));
    }

    #[test]
    fn a_style_in_a_foreign_namespace_is_checked_too() {
        let body = format!(
            r#"<x:style xmlns:x="http://example.org/x">g g{{fill:#000}}</x:style>{}"#,
            nested_groups(3, BLACK_RECT)
        );
        assert!(!draws(&svg16(&body)));
    }

    #[test]
    fn a_style_with_an_at_rule_is_refused() {
        let body = format!("<style>@media screen{{.a{{fill:#000}}}}</style>{BLACK_RECT}");
        assert!(!draws(&svg16(&body)));
    }

    fn class_rules(count: usize) -> String {
        (0..count)
            .map(|index| format!(".c{index}{{fill:#000}}"))
            .collect()
    }

    #[test]
    fn a_style_of_plain_class_rules_still_draws() {
        let body = format!(
            r##"<style>{}</style><rect class="c0" width="16" height="16"/>"##,
            class_rules(256)
        );
        assert!(draws(&svg16(&body)));
    }

    #[test]
    fn a_style_of_more_than_256_rules_is_refused() {
        let body = format!(
            r##"<style>{}</style><rect class="c0" width="16" height="16"/>"##,
            class_rules(257)
        );
        assert!(!draws(&svg16(&body)));
    }

    #[test]
    fn an_svg_with_a_filter_is_refused() {
        let flood = r##"<filter id="f"><feFlood/></filter><rect width="16" height="16" filter="url(#f)"/>"##;
        let plain = r##"<rect width="16" height="16"/>"##;
        assert!(draws(&svg16(plain)), "the control does not draw");
        assert!(!draws(&svg16(flood)));
    }

    #[test]
    fn an_svg_with_a_filter_function_is_refused() {
        let blurred = r##"<rect width="16" height="16" filter="blur(1)"/>"##;
        assert!(!draws(&svg16(blurred)));
    }

    #[test]
    fn an_svg_with_a_marker_is_refused() {
        let marked = r##"<defs><marker id="m" markerWidth="2" markerHeight="2"><rect width="2" height="2"/></marker></defs><path d="M2 2 L14 2 L14 14" stroke="#000" fill="none" marker-end="url(#m)"/>"##;
        assert!(!draws(&svg16(marked)));
    }

    #[test]
    fn a_use_of_a_symbol_still_draws() {
        let used = r##"<defs><g id="a"><rect width="16" height="16"/></g></defs><use href="#a"/>"##;
        assert!(draws(&svg16(used)));
    }

    #[test]
    fn a_use_that_references_its_own_ancestor_does_not_hang_and_still_draws() {
        let cycle = r##"<g id="a"><rect width="16" height="16"/><use href="#a"/></g>"##;
        assert!(draws(&svg16(cycle)));
    }

    /// 100 copies of a path with a `d` of about 100 KB: 10 MB once the
    /// `use` elements are expanded.
    #[test]
    fn a_use_chain_that_multiplies_bytes_past_the_budget_is_refused() {
        let data = format!("M1 1 {}", "L2 2 L1 1 ".repeat(10_000));
        let mut body =
            format!(r##"<defs><path id="l0" d="{data}" fill="none" stroke="#000"/></defs>"##);
        body.push_str(r##"<defs><g id="l1">"##);
        body.push_str(&r##"<use href="#l0"/>"##.repeat(10));
        body.push_str(r##"</g><g id="l2">"##);
        body.push_str(&r##"<use href="#l1"/>"##.repeat(10));
        body.push_str(r##"</g></defs><use href="#l2"/>"##);
        assert!(!draws(&svg16(&body)));
    }

    /// About 400000 elements once expanded: over the budget and under
    /// usvg's own limit of a million.
    #[test]
    fn a_use_chain_that_multiplies_elements_past_the_budget_is_refused() {
        let mut body = format!(
            r##"<defs><g id="l0">{}</g>"##,
            r##"<rect width="1" height="1"/>"##.repeat(10)
        );
        for level in 1..=5 {
            body.push_str(&format!(
                r##"<g id="l{level}">{}</g>"##,
                format!(r##"<use href="#l{}"/>"##, level - 1).repeat(8)
            ));
        }
        body.push_str(r##"</defs><use href="#l5"/>"##);
        assert!(!draws(&svg16(&body)));
    }

    fn text_elements(count: usize) -> String {
        r##"<text x="0" y="12" font-size="12" font-family="Helvetica" fill="#000">M</text>"##
            .repeat(count)
    }

    #[test]
    fn sixty_four_text_elements_still_draw() {
        assert!(draws(&svg16(&text_elements(64))));
    }

    #[test]
    fn more_than_sixty_four_text_elements_are_refused() {
        assert!(!draws(&svg16(&text_elements(65))));
    }

    #[test]
    fn more_than_2048_characters_of_text_are_refused() {
        let body = format!(
            r##"<text x="0" y="12" font-size="1" font-family="Helvetica" fill="#000">{}</text>"##,
            "M".repeat(2049)
        );
        assert!(!draws(&svg16(&body)));
    }

    #[test]
    fn nesting_still_draws_at_a_modest_depth_and_is_refused_far_beyond_it() {
        assert!(draws(&svg16(&nested_groups(40, BLACK_RECT))));
        assert!(!draws(&svg16(&nested_groups(70, BLACK_RECT))));
    }

    #[test]
    fn an_svg_from_outside_is_rendered_at_most_512_pixels_square() {
        let image = decode_square(ImageFormat::Svg, SQUARE.as_bytes(), 4096).expect("renders");
        assert_eq!(image.size(0).width.0, 512);
        assert_eq!(image.size(0).height.0, 512);
    }

    fn percent_encoded(svg: &str) -> String {
        svg.replace('<', "%3C")
            .replace('>', "%3E")
            .replace('"', "%22")
            .replace('#', "%23")
    }

    #[test]
    fn a_data_url_without_a_mime_draws_nothing() {
        let svg = image_svg(&format!("data:,{}", percent_encoded(SQUARE)));
        assert!(!draws(&svg));
    }

    #[test]
    fn an_xlink_href_naming_a_local_png_draws_nothing_of_it() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = png_file(dir.path(), "foreign.png");
        let svg = format!(
            r#"<svg {SVG_HEAD} width="16" height="16"><image x="0" y="0" width="16" height="16" preserveAspectRatio="none" xlink:href="{path}"/></svg>"#
        );
        assert!(!draws(&svg));
    }

    #[test]
    fn a_feimage_with_an_svg_data_url_draws_nothing() {
        let nested = data_url("image/svg+xml", SQUARE.as_bytes());
        let svg = svg16(&format!(
            r##"<filter id="f" x="0" y="0" width="1" height="1"><feImage href="{nested}" x="0" y="0" width="16" height="16"/></filter><rect width="16" height="16" filter="url(#f)"/>"##
        ));
        assert!(!draws(&svg));
    }

    #[test]
    fn an_http_and_a_file_url_href_draw_nothing() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = png_file(dir.path(), "foreign.png");
        for href in [
            "http://127.0.0.1:9/a.png".to_owned(),
            format!("file://{path}"),
        ] {
            assert!(!draws(&image_svg(&href)), "{href}");
        }
    }

    #[test]
    fn a_pattern_on_a_stroke_or_in_a_mask_is_refused() {
        let stroke =
            r#"<rect width="16" height="16" fill="none" stroke="url(#p)" stroke-width="4"/>"#;
        let mask = r##"<mask id="m"><rect width="16" height="16" fill="url(#p)"/></mask><rect width="16" height="16" mask="url(#m)"/>"##;
        for body in [stroke, mask] {
            assert!(!draws(&pattern_svg(body)), "{body}");
        }
    }

    #[test]
    fn a_refusal_names_its_reason() {
        use std::io::Write as _;
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder
            .write_all(SQUARE.as_bytes())
            .expect("writing to memory cannot fail");
        let gzipped = encoder.finish().expect("finishing in memory cannot fail");

        let reason = |bytes: &[u8]| parse_svg(bytes).err();
        assert_eq!(reason(&gzipped), Some(Refusal::Compressed));
        assert_eq!(reason(&[0xff, 0xfe, 0x3c]), Some(Refusal::NotUtf8));
        let entity = format!(r#"<!DOCTYPE svg [<!ENTITY a "x">]>{SQUARE}"#);
        assert_eq!(reason(entity.as_bytes()), Some(Refusal::Entity));
        assert!(matches!(reason(b"<svg"), Some(Refusal::Unparsable(_))));
        let pattern = pattern_svg(r#"<rect width="16" height="16" fill="url(#p)"/>"#);
        assert_eq!(reason(pattern.as_bytes()), Some(Refusal::Pattern));
        let filter = svg16(
            r#"<filter id="f"><feFlood/></filter><rect width="16" height="16" filter="url(#f)"/>"#,
        );
        assert_eq!(reason(filter.as_bytes()), Some(Refusal::Filter));
        assert_eq!(reason(SQUARE.as_bytes()), None);
    }

    #[test]
    fn the_system_fonts_load_only_for_a_document_with_text() {
        let plain = parse_svg(SQUARE.as_bytes()).expect("parses");
        assert!(plain.fontdb().is_empty());
        let texted = parse_svg(svg16(&text_elements(1)).as_bytes()).expect("parses");
        assert!(!texted.fontdb().is_empty());
    }

    #[test]
    fn a_trusted_svg_may_be_rendered_larger_than_an_untrusted_one() {
        let image =
            decode_trusted_square(ImageFormat::Svg, SQUARE.as_bytes(), 1024).expect("renders");
        assert_eq!(image.size(0).width.0, 1024);
    }
}
