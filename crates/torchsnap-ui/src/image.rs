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
/// For pictures from outside the app. An SVG is rebuilt from the subset
/// `svg_policy` allows and rendered at most [`MAX_UNTRUSTED_RASTER_SIDE`]
/// pixels square. See [`decode_trusted_square`] for a picture the app ships.
pub fn decode_square(format: ImageFormat, bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    match format {
        ImageFormat::Svg => rasterise_untrusted_svg(bytes, pixel_size),
        other => decode_raster(other, bytes, pixel_size),
    }
}

/// [`decode_square`] for a picture the app ships. An SVG is rendered as it
/// is, up to [`MAX_RASTER_SIDE`] pixels square, without the checks of an SVG
/// from outside the app: not even a compressed or entity-declaring document
/// is refused. The `'static` bound lets only data compiled into the app
/// (`include_bytes!`) reach this function.
pub fn decode_trusted_square(
    format: ImageFormat,
    bytes: &'static [u8],
    pixel_size: u32,
) -> Option<RenderImage> {
    match format {
        ImageFormat::Svg => rasterise_trusted_svg(bytes, pixel_size),
        other => decode_raster(other, bytes, pixel_size),
    }
}

fn decode_raster(format: ImageFormat, bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    let format = raster_format(format)?;
    let decoded = decode_bounded(format, bytes).ok()?;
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
// Bounded raster decodes
// =========================================================
//
// A few KB of compressed data can declare any size, and the `image`
// crate's default limits cap only the allocation, at 512 MiB, not the
// dimensions. Every raster picture from outside the app is therefore read
// through an `ImageReader` with limits the header is checked against
// before a pixel is allocated.

/// The widest and tallest raster picture from outside the app that is
/// decoded at all.
pub const MAX_DECODE_SIDE: u32 = 4096;

/// The most the decoder may allocate for one picture: a picture at the
/// side limit in RGBA. In [`decode_box`] no later step allocates more at
/// once: the RGBA copy for drawing and the picture scaled into its box are
/// each at most one such frame.
pub const MAX_DECODE_BYTES: u64 = 64 * 1024 * 1024;

/// Why a picture was not decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeRefusal {
    /// No decoder for the format is enabled (BMP, TIFF, PNM).
    Unsupported,
    /// The header declares a picture beyond [`MAX_DECODE_SIDE`] or one
    /// whose decoding would allocate more than [`MAX_DECODE_BYTES`].
    TooLarge,
    /// The bytes are not a picture of the format, or an SVG the policy
    /// refuses.
    Undecodable,
}

/// How a picture is fitted into its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fit {
    /// The whole picture, inside the box, aspect kept.
    Contain,
    /// The box filled, aspect kept, the overflow cut off around the centre.
    Cover,
}

fn raster_format(format: ImageFormat) -> Option<image::ImageFormat> {
    match format {
        ImageFormat::Png => Some(image::ImageFormat::Png),
        ImageFormat::Webp => Some(image::ImageFormat::WebP),
        ImageFormat::Ico => Some(image::ImageFormat::Ico),
        ImageFormat::Jpeg => Some(image::ImageFormat::Jpeg),
        ImageFormat::Gif => Some(image::ImageFormat::Gif),
        ImageFormat::Svg | ImageFormat::Bmp | ImageFormat::Tiff | ImageFormat::Pnm => None,
    }
}

fn decode_bounded(
    format: image::ImageFormat,
    bytes: &[u8],
) -> Result<image::DynamicImage, DecodeRefusal> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODE_SIDE);
    limits.max_image_height = Some(MAX_DECODE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    reader.limits(limits);
    reader.decode().map_err(|error| {
        log::debug!("an image did not decode: {error}");
        match error {
            image::ImageError::Limits(_) => DecodeRefusal::TooLarge,
            _ => DecodeRefusal::Undecodable,
        }
    })
}

/// Decodes a picture from outside the app to fit a box of `box_px`
/// pixels, for content drawn in a box (an image in a pane, a grid cell). A
/// raster picture smaller than the box keeps its size, and an SVG is
/// rendered at most [`MAX_UNTRUSTED_RASTER_SIDE`] pixels on its longer
/// side; the element scales either to the box.
/// Runs on a background thread.
///
/// A raster picture is scaled down by averaging the source pixels each
/// output pixel covers, which allocates nothing but the output. It is
/// softer than a windowed filter near 1:1, and fine edges can step there.
pub fn decode_box(
    format: ImageFormat,
    bytes: &[u8],
    box_px: (u32, u32),
    fit: Fit,
) -> Result<RenderImage, DecodeRefusal> {
    let box_px = (
        box_px.0.clamp(1, MAX_DECODE_SIDE),
        box_px.1.clamp(1, MAX_DECODE_SIDE),
    );
    let rgba = match format {
        ImageFormat::Svg => {
            let tree = parse_untrusted_svg(bytes).map_err(|refusal| {
                log::warn!("an SVG image is not drawn: {refusal}");
                DecodeRefusal::Undecodable
            })?;
            let size = tree.size();
            // A drawing is rendered at the box's size even when its own
            // size is smaller, up to the side `svg_policy`'s budgets are
            // set for; the element scales a larger box up from there.
            let (width, height) = fitted_size(
                (size.width().ceil() as u32, size.height().ceil() as u32),
                box_px,
                fit,
                Scaling::Any,
                MAX_UNTRUSTED_RASTER_SIDE,
            );
            let rendered =
                render_tree_rgba(&tree, width, height).ok_or(DecodeRefusal::Undecodable)?;
            crop_to_box(rendered, box_px, fit)
        }
        other => {
            let format = raster_format(other).ok_or(DecodeRefusal::Unsupported)?;
            let decoded = decode_bounded(format, bytes)?.into_rgba8();
            let (width, height) = fitted_size(
                decoded.dimensions(),
                box_px,
                fit,
                Scaling::DownOnly,
                MAX_DECODE_SIDE,
            );
            let scaled = if (width, height) == decoded.dimensions() {
                decoded
            } else {
                // Averaging allocates only the output, so the scaled copy
                // stays within `MAX_DECODE_BYTES`.
                image::imageops::thumbnail(&decoded, width, height)
            };
            crop_to_box(scaled, box_px, fit)
        }
    };
    Ok(render_image_from_rgba(rgba))
}

/// Whether a picture may be scaled above its own size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scaling {
    /// A raster picture: scaling it up adds pixels and no detail.
    DownOnly,
    /// A drawing.
    Any,
}

/// The size a picture of `source` pixels is scaled to for `fit` in a box
/// of `box_px`: at least 1 by 1, at most `max_side` on either side.
fn fitted_size(
    source: (u32, u32),
    box_px: (u32, u32),
    fit: Fit,
    scaling: Scaling,
    max_side: u32,
) -> (u32, u32) {
    let (source_width, source_height) = (source.0.max(1) as f64, source.1.max(1) as f64);
    let width_scale = box_px.0 as f64 / source_width;
    let height_scale = box_px.1 as f64 / source_height;
    let mut scale = match fit {
        Fit::Contain => width_scale.min(height_scale),
        Fit::Cover => width_scale.max(height_scale),
    };
    if scaling == Scaling::DownOnly {
        scale = scale.min(1.0);
    }
    let scale = scale.min(max_side as f64 / source_width.max(source_height));
    (
        ((source_width * scale).round() as u32).max(1),
        ((source_height * scale).round() as u32).max(1),
    )
}

/// For [`Fit::Cover`], the centre of `image` at most `box_px` large; for
/// [`Fit::Contain`], `image` as it is.
fn crop_to_box(image: RgbaImage, box_px: (u32, u32), fit: Fit) -> RgbaImage {
    if fit == Fit::Contain || (image.width() <= box_px.0 && image.height() <= box_px.1) {
        return image;
    }
    let width = image.width().min(box_px.0);
    let height = image.height().min(box_px.1);
    let left = (image.width() - width) / 2;
    let top = (image.height() - height) / 2;
    image::imageops::crop_imm(&image, left, top, width, height).to_image()
}

// =========================================================
// SVG
// =========================================================
//
// An SVG can come from a plug-in or from a website, so it is rasterised
// here with options the app owns instead of through GPUI's `SvgRenderer`,
// whose usvg options cannot be changed by a caller and whose image
// resolver reads any file an `<image href>` names.

/// The most XML nodes a document may have. This is the first guard; the
/// allowlist has its own, lower caps.
const MAX_SVG_NODES: u32 = 100_000;

/// The longest side of a pixmap, the clamp GPUI's renderer applies to
/// protect the texture allocation. It holds for SVG the app ships.
const MAX_RASTER_SIDE: u32 = 8192;

/// The longest side an SVG from outside the app is rendered at. Layers of
/// a drawing grow with the square of the side, and icons are drawn at a
/// fraction of this.
const MAX_UNTRUSTED_RASTER_SIDE: u32 = 512;

/// The side a square of `pixel_size` is rendered at, at most `max_side`.
fn clamped_side(pixel_size: u32, max_side: u32) -> u32 {
    pixel_size.min(max_side)
}

/// The usvg options of the app: no `<image href>` resolves, whatever it
/// names. The allowlist leaves no `<image>` in a document from outside, so
/// this is a second guard there and the only one for the app's own SVG.
fn svg_options() -> resvg::usvg::Options<'static> {
    use resvg::usvg;

    usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    }
}

/// Parses an SVG from outside the app: refuses gzip data, text that is no
/// UTF-8, a declared entity (which roxmltree expands without a limit at the
/// top level of the document; a plain `<!DOCTYPE>` still parses) and more
/// than [`MAX_SVG_NODES`] nodes, then hands the document to
/// [`svg_policy::sanitize`] and parses what comes back.
fn parse_untrusted_svg(bytes: &[u8]) -> Result<resvg::usvg::Tree, Refusal> {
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
    let clean = svg_policy::sanitize(&document)?;
    usvg::Tree::from_str(&clean, &svg_options())
        .map_err(|error| Refusal::Unparsable(error.to_string()))
}

fn rasterise_untrusted_svg(bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    let tree = parse_untrusted_svg(bytes)
        .inspect_err(|refusal| log::warn!("an SVG image is not drawn: {refusal}"))
        .ok()?;
    render_tree(&tree, pixel_size, MAX_UNTRUSTED_RASTER_SIDE)
}

fn rasterise_trusted_svg(bytes: &'static [u8], pixel_size: u32) -> Option<RenderImage> {
    let tree = resvg::usvg::Tree::from_data(bytes, &svg_options())
        .inspect_err(|error| log::warn!("an SVG of the app does not parse: {error}"))
        .ok()?;
    render_tree(&tree, pixel_size, MAX_RASTER_SIDE)
}

/// Rasterises `tree` to `pixel_size` square, at most `max_side`. The
/// scaling and the colour conversion are those of GPUI's renderer, so a
/// picture looks like any other SVG the app draws.
fn render_tree(tree: &resvg::usvg::Tree, pixel_size: u32, max_side: u32) -> Option<RenderImage> {
    let side = clamped_side(pixel_size, max_side);
    render_tree_rgba(tree, side, side).map(render_image_from_rgba)
}

/// Rasterises `tree` stretched to `width` by `height` pixels.
fn render_tree_rgba(tree: &resvg::usvg::Tree, width: u32, height: u32) -> Option<RgbaImage> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    let tree_size = tree.size();
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(
            width as f32 / tree_size.width(),
            height as f32 / tree_size.height(),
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
    RgbaImage::from_raw(width, height, rgba)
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

/// The most entries a cache keeps that hold no picture: failed decodes
/// and decodes the pool refused. Past it the oldest of them go, so a
/// stream of undecodable pictures cannot grow the cache.
pub const UNREADY_LIMIT: usize = 256;

/// Decoded images by [`ImageKey`], least recently used first in `recency`.
/// The cache holds at most `capacity` entries and, with a budget, at most
/// `budget` bytes: the decoded pixels and what each key itself holds, such
/// as the source bytes of a picture it names.
pub struct ImageCache<K> {
    capacity: usize,
    budget: Option<u64>,
    /// What a key holds besides its decoded pixels.
    key_cost: fn(&K) -> u64,
    recency: Vec<ImageKey<K>>,
    images: HashMap<ImageKey<K>, ImageState>,
    /// The bytes of every entry, kept as entries come and go.
    held: u64,
    /// Entries that hold no picture: loading or failed.
    unready: usize,
}

/// The bytes the decoded frames of `image` take.
fn decoded_bytes(image: &RenderImage) -> u64 {
    (0..image.frame_count())
        .filter_map(|frame| image.as_bytes(frame))
        .map(|bytes| bytes.len() as u64)
        .sum()
}

impl<K: Hash + Eq + Clone> ImageCache<K> {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            budget: None,
            key_cost: |_| 0,
            recency: Vec::new(),
            images: HashMap::new(),
            held: 0,
            unready: 0,
        }
    }

    /// A cache bounded by the bytes of its decoded pixels instead of a
    /// count, for pictures whose sizes differ widely. The newest picture
    /// stays even when it alone is larger than `bytes`, so it can be drawn;
    /// the next one to arrive evicts it.
    pub fn with_budget(bytes: u64) -> Self {
        Self {
            budget: Some(bytes),
            ..Self::new(usize::MAX)
        }
    }

    /// [`with_budget`](Self::with_budget) counting `key_cost` of every
    /// key too, for keys that hold their source bytes.
    pub fn with_budget_and_key_cost(bytes: u64, key_cost: fn(&K) -> u64) -> Self {
        Self {
            key_cost,
            ..Self::with_budget(bytes)
        }
    }

    /// The bytes the cache's entries take.
    pub fn held_bytes(&self) -> u64 {
        self.held
    }

    /// How many entries the cache holds.
    pub fn len(&self) -> usize {
        self.images.len()
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    fn cost(&self, key: &ImageKey<K>, state: &ImageState) -> u64 {
        let pixels = match state {
            ImageState::Ready(image) => decoded_bytes(image),
            ImageState::Loading | ImageState::Failed => 0,
        };
        (self.key_cost)(&key.source) + pixels
    }

    fn insert(&mut self, key: ImageKey<K>, state: ImageState) {
        let cost = self.cost(&key, &state);
        let unready = !matches!(state, ImageState::Ready(_));
        if let Some(old) = self.images.insert(key.clone(), state) {
            self.held -= self.cost(&key, &old);
            if !matches!(old, ImageState::Ready(_)) {
                self.unready -= 1;
            }
        }
        self.held += cost;
        if unready {
            self.unready += 1;
        }
    }

    fn remove(&mut self, key: &ImageKey<K>, window: &mut Window, cx: &mut App) {
        self.recency.retain(|known| known != key);
        let Some(old) = self.images.remove(key) else {
            return;
        };
        self.held -= self.cost(key, &old);
        match old {
            ImageState::Ready(image) => cx.drop_image(image, Some(window)),
            ImageState::Loading | ImageState::Failed => self.unready -= 1,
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
        self.recency.retain(|known| *known != key);
        self.recency.push(key.clone());
        self.insert(key, ImageState::Loading);
    }

    /// Drops the entries whose source `keep` refuses, such as pictures
    /// whose bytes their owner no longer holds.
    pub fn retain(&mut self, keep: impl Fn(&K) -> bool, window: &mut Window, cx: &mut App) {
        let gone: Vec<ImageKey<K>> = self
            .images
            .keys()
            .filter(|key| !keep(&key.source))
            .cloned()
            .collect();
        for key in gone {
            self.remove(&key, window, cx);
        }
    }

    /// Stores a finished decode and evicts the least recently used images
    /// beyond the capacity, the budget and the limit of entries without a
    /// picture, removing their textures from the atlas. A result this cache
    /// did not ask for is dropped.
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
        self.insert(key.clone(), state);
        while self.recency.len() > self.capacity {
            let evicted = self.recency[0].clone();
            self.remove(&evicted, window, cx);
        }
        // Entries without a picture past their limit go, oldest first,
        // a decode on its way included: its result is then dropped.
        while self.unready > UNREADY_LIMIT {
            let Some(evicted) = self
                .recency
                .iter()
                .find(|candidate| {
                    **candidate != key
                        && !matches!(self.images.get(candidate), Some(ImageState::Ready(_)))
                })
                .cloned()
            else {
                break;
            };
            self.remove(&evicted, window, cx);
        }
        let Some(budget) = self.budget else {
            return;
        };
        // The budget evicts decoded and failed entries, oldest first, and
        // never a decode still on its way or the entry that just arrived.
        while self.held > budget {
            let Some(evicted) = self
                .recency
                .iter()
                .find(|candidate| {
                    **candidate != key
                        && matches!(
                            self.images.get(candidate),
                            Some(ImageState::Ready(_) | ImageState::Failed)
                        )
                })
                .cloned()
            else {
                break;
            };
            self.remove(&evicted, window, cx);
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

    // =========================================================
    // Decode bounds
    // =========================================================

    /// The bytes of `png` with the width and height in its header
    /// replaced, the header's checksum written again. The pixel data stays
    /// that of the original, so only a decoder that reads the header before
    /// allocating gets the size right.
    fn png_declaring(png: &[u8], width: u32, height: u32) -> Vec<u8> {
        // Signature (8 bytes), then the IHDR chunk: length (4), type (4),
        // width (4), height (4), five more bytes of data, CRC (4).
        let mut bytes = png.to_vec();
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        bytes
    }

    /// The CRC-32 a PNG chunk carries over its type and data.
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn the_crc_helper_reproduces_the_encoders_header() {
        let original = png(3, 2);
        assert_eq!(png_declaring(&original, 3, 2), original);
    }

    #[test]
    fn an_image_wider_or_taller_than_the_limit_is_refused() {
        assert!(decode_square(ImageFormat::Png, &png(MAX_DECODE_SIDE + 1, 1), 8).is_none());
        assert!(decode_square(ImageFormat::Png, &png(1, MAX_DECODE_SIDE + 1), 8).is_none());
    }

    #[test]
    fn an_image_at_the_side_limit_decodes() {
        assert!(decode_square(ImageFormat::Png, &png(MAX_DECODE_SIDE, 1), 8).is_some());
    }

    #[test]
    fn a_small_png_declaring_huge_dimensions_is_refused_from_its_header() {
        let bytes = png_declaring(&png(4, 4), 30_000, 30_000);
        assert!(bytes.len() < 20 * 1024);
        assert!(decode_square(ImageFormat::Png, &bytes, 8).is_none());
    }

    fn box_size(result: Result<RenderImage, DecodeRefusal>) -> (i32, i32) {
        let image = result.expect("the picture decodes");
        let size = image.size(0);
        (size.width.0, size.height.0)
    }

    #[test]
    fn a_box_decode_refuses_a_header_beyond_the_limit() {
        let huge = png_declaring(&png(4, 4), 30_000, 30_000);
        assert_eq!(
            decode_box(ImageFormat::Png, &huge, (64, 64), Fit::Contain).err(),
            Some(DecodeRefusal::TooLarge)
        );
        assert_eq!(
            decode_box(
                ImageFormat::Png,
                &png(MAX_DECODE_SIDE + 1, 1),
                (64, 64),
                Fit::Contain
            )
            .err(),
            Some(DecodeRefusal::TooLarge)
        );
    }

    #[test]
    fn contain_fits_the_whole_picture_inside_the_box() {
        let result = decode_box(ImageFormat::Png, &png(400, 200), (100, 100), Fit::Contain);
        assert_eq!(box_size(result), (100, 50));
    }

    #[test]
    fn cover_fills_the_box_and_cuts_the_overflow() {
        let result = decode_box(ImageFormat::Png, &png(400, 200), (100, 100), Fit::Cover);
        assert_eq!(box_size(result), (100, 100));
    }

    #[test]
    fn a_raster_picture_smaller_than_the_box_keeps_its_size() {
        for fit in [Fit::Contain, Fit::Cover] {
            let result = decode_box(ImageFormat::Png, &png(10, 20), (100, 100), fit);
            assert_eq!(box_size(result), (10, 20), "{fit:?}");
        }
    }

    #[test]
    fn a_drawing_is_rendered_at_the_box_size() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2" fill="#102030"/></svg>"##;
        let result = decode_box(ImageFormat::Svg, svg, (64, 64), Fit::Contain);
        assert_eq!(box_size(result), (64, 32));
    }

    #[test]
    fn a_drawing_in_a_box_above_512_pixels_is_rendered_at_most_512_on_its_longer_side() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2" fill="#102030"/></svg>"##;
        for fit in [Fit::Contain, Fit::Cover] {
            let result = decode_box(ImageFormat::Svg, svg, (1024, 1024), fit);
            assert_eq!(box_size(result), (512, 256), "{fit:?}");
        }
    }

    #[test]
    fn a_box_decode_names_why_it_refused() {
        assert_eq!(
            decode_box(ImageFormat::Bmp, &png(4, 4), (8, 8), Fit::Contain).err(),
            Some(DecodeRefusal::Unsupported)
        );
        assert_eq!(
            decode_box(ImageFormat::Png, &[1, 2, 3], (8, 8), Fit::Contain).err(),
            Some(DecodeRefusal::Undecodable)
        );
        assert_eq!(
            decode_box(ImageFormat::Svg, b"<svg", (8, 8), Fit::Contain).err(),
            Some(DecodeRefusal::Undecodable)
        );
    }

    /// 400 by 400 pixels: on top a black left half and a white right half,
    /// below one pixel wide black and white stripes on the left and a grey
    /// ramp on the right.
    fn test_pattern() -> RgbaImage {
        RgbaImage::from_fn(400, 400, |x, y| {
            let value = match (y < 200, x < 200) {
                (true, true) => 0,
                (true, false) => 255,
                (false, true) => {
                    if x % 2 == 0 {
                        0
                    } else {
                        255
                    }
                }
                (false, false) => ((x - 200) * 255 / 199) as u8,
            };
            image::Rgba([value, value, value, 255])
        })
    }

    fn mean_of(image: &RgbaImage, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>) -> f64 {
        let mut sum = 0.0;
        let mut count = 0.0;
        for y in ys {
            for x in xs.clone() {
                sum += f64::from(image.get_pixel(x, y).0[0]);
                count += 1.0;
            }
        }
        sum / count
    }

    /// The pattern scaled to `side` square through a box decode.
    fn pattern_scaled_to(side: u32) -> RgbaImage {
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(test_pattern())
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encoding to memory cannot fail");
        let image = decode_box(ImageFormat::Png, &bytes, (side, side), Fit::Contain)
            .expect("the pattern decodes");
        let rgba = rgba_from_render_image(&image).expect("a frame");
        assert_eq!(rgba.dimensions(), (side, side));
        rgba
    }

    #[test]
    fn a_downscale_by_half_keeps_edges_in_place_and_averages_fine_stripes() {
        let scaled = pattern_scaled_to(200);
        // The edge between black and white falls between columns 99 and
        // 100 and stays sharp.
        for y in 0..100 {
            assert_eq!(scaled.get_pixel(99, y).0[0], 0, "row {y}");
            assert_eq!(scaled.get_pixel(100, y).0[0], 255, "row {y}");
        }
        // Each output pixel covers one black and one white stripe, so the
        // stripes turn into an even grey rather than a pattern of their own.
        for y in 100..200 {
            for x in 0..100 {
                let value = scaled.get_pixel(x, y).0[0];
                assert!((126..=129).contains(&value), "({x}, {y}) is {value}");
            }
        }
        let ramp = mean_of(&test_pattern(), 200..400, 200..400);
        assert!((mean_of(&scaled, 100..200, 100..200) - ramp).abs() < 2.0);
    }

    #[test]
    fn a_downscale_by_two_percent_keeps_edges_in_place_and_the_tones_of_each_region() {
        let scaled = pattern_scaled_to(392);
        // 200 source columns are 196 output columns; the edge may take one
        // pixel on either side of it.
        for y in 0..190 {
            assert!(scaled.get_pixel(194, y).0[0] <= 5, "row {y}");
            assert!(scaled.get_pixel(197, y).0[0] >= 250, "row {y}");
        }
        let source = test_pattern();
        let stripes = mean_of(&source, 0..200, 200..400);
        assert!((mean_of(&scaled, 0..196, 200..392) - stripes).abs() < 4.0);
        let ramp = mean_of(&source, 200..400, 200..400);
        assert!((mean_of(&scaled, 197..392, 200..392) - ramp).abs() < 2.0);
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

    /// A decoded square of `side` pixels: `side * side * 4` bytes.
    fn decoded_of(side: u32) -> Option<Arc<RenderImage>> {
        decode_square(ImageFormat::Png, &png(side, side), side).map(Arc::new)
    }

    #[gpui::test]
    fn a_budgeted_cache_evicts_the_least_recently_used_images_past_its_bytes(
        cx: &mut gpui::TestAppContext,
    ) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            // Two 4 x 4 pictures of 64 bytes each fill the budget.
            let mut cache = ImageCache::with_budget(128);
            for name in ["a", "b"] {
                cache.mark_loading(key(name, 4));
                cache.finish(key(name, 4), decoded_of(4), window, cx);
            }
            // Touching `a` makes `b` the oldest.
            assert!(cache.get(&key("a", 4)).is_some());
            cache.mark_loading(key("c", 4));
            cache.finish(key("c", 4), decoded_of(4), window, cx);

            assert!(cache.peek(&key("b", 4)).is_none());
            for kept in ["a", "c"] {
                assert!(
                    matches!(cache.peek(&key(kept, 4)), Some(ImageState::Ready(_))),
                    "{kept}"
                );
            }
        });
    }

    #[gpui::test]
    fn a_picture_larger_than_the_budget_stays_until_the_next_one_arrives(
        cx: &mut gpui::TestAppContext,
    ) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = ImageCache::with_budget(32);
            cache.mark_loading(key("large", 4));
            cache.finish(key("large", 4), decoded_of(4), window, cx);
            assert!(matches!(
                cache.peek(&key("large", 4)),
                Some(ImageState::Ready(_))
            ));

            cache.mark_loading(key("next", 4));
            cache.finish(key("next", 4), decoded_of(4), window, cx);
            assert!(cache.peek(&key("large", 4)).is_none());
            assert!(matches!(
                cache.peek(&key("next", 4)),
                Some(ImageState::Ready(_))
            ));
        });
    }

    #[gpui::test]
    fn the_budget_never_drops_a_decode_still_on_its_way(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = ImageCache::with_budget(64);
            // Oldest of all, but it holds no pixels yet.
            cache.mark_loading(key("waiting", 4));
            for name in ["a", "b"] {
                cache.mark_loading(key(name, 4));
                cache.finish(key(name, 4), decoded_of(4), window, cx);
            }
            assert!(matches!(
                cache.peek(&key("waiting", 4)),
                Some(ImageState::Loading)
            ));
            assert!(cache.peek(&key("a", 4)).is_none());
        });
    }

    #[gpui::test]
    fn what_a_key_holds_counts_toward_the_budget_also_for_failed_decodes(
        cx: &mut gpui::TestAppContext,
    ) {
        const MIB: u64 = 1024 * 1024;
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            // Each key holds a 1 MiB source; none of them decodes.
            let mut cache = ImageCache::with_budget_and_key_cost(64 * MIB, |_: &String| MIB);
            for n in 0..530 {
                let name = format!("source {n}");
                cache.mark_loading(key(&name, 4));
                cache.finish(key(&name, 4), None, window, cx);
                assert!(
                    cache.held_bytes() <= 64 * MIB,
                    "after {n}: {}",
                    cache.held_bytes()
                );
            }
            assert!(cache.len() <= 64);
        });
    }

    #[gpui::test]
    fn a_stream_of_undecodable_pictures_stays_bounded(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = ImageCache::with_budget(64);
            for n in 0..10_000 {
                let name = format!("broken {n}");
                cache.mark_loading(key(&name, 4));
                cache.finish(key(&name, 4), None, window, cx);
            }
            assert!(cache.len() <= UNREADY_LIMIT, "{}", cache.len());
        });
    }

    #[gpui::test]
    fn retain_drops_what_its_test_refuses_and_frees_its_bytes(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = ImageCache::with_budget(1024);
            for name in ["kept", "gone"] {
                cache.mark_loading(key(name, 4));
                cache.finish(key(name, 4), decoded_of(4), window, cx);
            }
            cache.retain(|source: &String| source == "kept", window, cx);
            assert!(cache.peek(&key("gone", 4)).is_none());
            assert!(cache.peek(&key("kept", 4)).is_some());
            assert_eq!(cache.held_bytes(), 64);
        });
    }

    #[gpui::test]
    fn is_empty_follows_the_entries(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = ImageCache::new(2);
            assert!(cache.is_empty());
            cache.mark_loading(key("a", 4));
            assert!(!cache.is_empty());
            cache.retain(|_: &String| false, window, cx);
            assert!(cache.is_empty());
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
    fn an_image_element_with_a_png_data_url_draws_nothing() {
        assert!(!draws(&image_svg(&data_url("image/png", &png(8, 8)))));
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
        let emblem: &'static [u8] = include_bytes!("../../../assets/snappy-emblem-feathered.svg");

        let ours = decode_square(ImageFormat::Svg, translucent, 37).expect("renders");
        let theirs = gpui_reference(translucent, 37);
        assert_eq!(ours.size(0), theirs.size(0));
        assert_eq!(ours.as_bytes(0), theirs.as_bytes(0), "translucent shapes");

        let ours = decode_trusted_square(ImageFormat::Svg, emblem, 96).expect("renders");
        let theirs = gpui_reference(emblem, 96);
        assert_eq!(ours.size(0), theirs.size(0));
        assert_eq!(ours.as_bytes(0), theirs.as_bytes(0), "the emblem");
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
    fn a_style_in_a_foreign_namespace_is_left_out_and_the_icon_draws() {
        // usvg reads such an element as a style sheet; the rebuilt
        // document does not have it.
        let body = format!(
            r#"<x:style xmlns:x="http://example.org/x">g g{{fill:#000}}</x:style>{}"#,
            nested_groups(3, BLACK_RECT)
        );
        assert!(draws(&svg16(&body)));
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
    fn a_style_of_plain_class_rules_is_refused() {
        let body = format!(
            r##"<style>{}</style><rect class="c0" width="16" height="16"/>"##,
            class_rules(256)
        );
        assert!(!draws(&svg16(&body)));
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
    fn a_use_of_a_group_is_refused() {
        let used = r##"<defs><g id="a"><rect width="16" height="16"/></g></defs><use href="#a"/>"##;
        assert!(!draws(&svg16(used)));
    }

    #[test]
    fn a_use_that_references_its_own_ancestor_is_refused() {
        let cycle = r##"<g id="a"><rect width="16" height="16"/><use href="#a"/></g>"##;
        assert!(!draws(&svg16(cycle)));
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
    fn a_refusal_names_its_reason() {
        use std::io::Write as _;
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder
            .write_all(SQUARE.as_bytes())
            .expect("writing to memory cannot fail");
        let gzipped = encoder.finish().expect("finishing in memory cannot fail");

        let reason = |bytes: &[u8]| parse_untrusted_svg(bytes).err();
        assert_eq!(reason(&gzipped), Some(Refusal::Compressed));
        assert_eq!(reason(&[0xff, 0xfe, 0x3c]), Some(Refusal::NotUtf8));
        let entity = format!(r#"<!DOCTYPE svg [<!ENTITY a "x">]>{SQUARE}"#);
        assert_eq!(reason(entity.as_bytes()), Some(Refusal::Entity));
        assert!(matches!(reason(b"<svg"), Some(Refusal::Unparsable(_))));
        let crowded = format!("<svg {SVG_HEAD}>{}</svg>", "<g/>".repeat(100_001));
        assert!(matches!(
            reason(crowded.as_bytes()),
            Some(Refusal::Unparsable(_))
        ));
        assert_eq!(reason(SQUARE.as_bytes()), None);
    }

    #[test]
    fn a_trusted_svg_may_be_rendered_larger_than_an_untrusted_one() {
        let image =
            decode_trusted_square(ImageFormat::Svg, SQUARE.as_bytes(), 1024).expect("renders");
        assert_eq!(image.size(0).width.0, 1024);
    }

    // =========================================================
    // The allowlist: what the denylist design let through
    // =========================================================

    fn white_mask(id: &str, rects: usize) -> String {
        format!(
            r##"<mask id="{id}">{}</mask>"##,
            r##"<rect width="16" height="16" fill="#fff"/>"##.repeat(rects)
        )
    }

    /// 100 copies of a path with a `d` of about 100 KB, reached through
    /// `<use href=" #id">`: usvg reads the id through the space, the old
    /// check did not, so the copies were never charged.
    #[test]
    fn a_use_href_with_a_space_is_refused() {
        let data = format!("M1 1 {}", "L2 2 L1 1 ".repeat(10_000));
        let mut body =
            format!(r##"<defs><path id="l0" d="{data}" fill="none" stroke="#000"/></defs>"##);
        body.push_str(r##"<defs><g id="l1">"##);
        body.push_str(&r##"<use href=" #l0"/>"##.repeat(10));
        body.push_str(r##"</g><g id="l2">"##);
        body.push_str(&r##"<use href=" #l1"/>"##.repeat(10));
        body.push_str(r##"</g></defs><use href=" #l2"/>"##);
        assert!(!draws(&svg16(&body)));
    }

    /// usvg reads the quoted id `m)x`; the old check cut the url at the
    /// first `)` and looked for `m`, so the mask was never charged.
    #[test]
    fn a_quoted_url_with_a_parenthesis_in_its_id_is_refused() {
        let body = format!(
            r##"<defs>{}</defs>{}"##,
            white_mask("m)x", 1000),
            r##"<rect width="16" height="16" mask="url('#m)x')"/>"##.repeat(300)
        );
        assert!(!draws(&svg16(&body)));
    }

    /// `inherit` copies the parent's `url(#m)` to 300 children; the old
    /// check charged the mask once.
    #[test]
    fn a_mask_that_children_inherit_is_refused() {
        let body = format!(
            r##"<defs>{}</defs><g mask="url(#m)">{}</g>"##,
            white_mask("m", 1000),
            r##"<rect width="16" height="16" mask="inherit"/>"##.repeat(300)
        );
        assert!(!draws(&svg16(&body)));
    }

    /// usvg keeps the first id for `<use>` and the last for `url(#id)`;
    /// the old check kept the first, a group with nothing in it.
    #[test]
    fn a_duplicate_id_that_hides_a_heavy_mask_is_refused() {
        let body = format!(
            r##"<g id="m"/><defs>{}</defs>{}"##,
            white_mask("m", 1000),
            r##"<rect width="16" height="16" mask="url(#m)"/>"##.repeat(300)
        );
        assert!(!draws(&svg16(&body)));
    }

    /// A rule bypass, not a cost bypass: the combinator rule sits between
    /// two strings that hold a comment marker, so the old scan took it for
    /// a comment. (At the depth where matching blows up the old code would
    /// not return, so the fixture stays small.)
    #[test]
    fn a_combinator_hidden_between_css_strings_is_refused() {
        let body = format!(
            r##"<style>.a{{b:"/*"}} g g g g g g g g{{fill:red}} .c{{d:"*/"}}</style>{}"##,
            nested_groups(12, BLACK_RECT)
        );
        assert!(!draws(&svg16(&body)));
    }

    /// A filter three masks deep is not in `Tree::filters()`; it still
    /// draws.
    #[test]
    fn a_filter_three_masks_deep_is_refused() {
        let body = r##"<defs>
            <mask id="m1" mask="url(#m2)"><rect width="16" height="16" fill="#fff"/></mask>
            <mask id="m2" mask="url(#m3)"><rect width="16" height="16" fill="#fff"/></mask>
            <mask id="m3"><filter id="f"><feFlood flood-color="#fff"/></filter><rect width="16" height="16" fill="#fff" filter="url(#f)"/></mask>
        </defs><rect width="16" height="16" mask="url(#m1)"/>"##;
        assert!(!draws(&svg16(body)));
    }

    fn gradient(id: &str, stops: usize) -> String {
        format!(
            r##"<linearGradient id="{id}">{}</linearGradient>"##,
            r##"<stop offset="0" stop-color="#000"/>"##.repeat(stops)
        )
    }

    #[test]
    fn a_gradient_with_more_than_64_stops_is_refused() {
        let body = format!(
            r##"{}<rect width="16" height="16" fill="url(#g)"/>"##,
            gradient("g", 65)
        );
        assert!(!draws(&svg16(&body)));
        let body = format!(
            r##"{}<rect width="16" height="16" fill="url(#g)"/>"##,
            gradient("g", 64)
        );
        assert!(draws(&svg16(&body)));
    }

    #[test]
    fn shapes_times_stops_over_the_paint_budget_are_refused() {
        let shapes = |count: usize| {
            svg16(&format!(
                r##"{}{}"##,
                gradient("g", 64),
                r##"<rect width="16" height="16" fill="url(#g)"/>"##.repeat(count)
            ))
        };
        assert!(draws(&shapes(512)), "512 shapes x 2 x 64 is the budget");
        assert!(!draws(&shapes(513)));
    }

    #[test]
    fn more_than_5000_elements_are_refused() {
        let shapes = |count: usize| svg16(&r##"<rect width="1" height="1"/>"##.repeat(count));
        assert!(draws(&shapes(4_999)), "the svg element counts as one");
        assert!(!draws(&shapes(5_000)));
    }

    #[test]
    fn more_than_256_elements_with_an_opacity_are_refused() {
        let faded =
            |count: usize| svg16(&r##"<rect width="16" height="16" opacity=".5"/>"##.repeat(count));
        assert!(draws(&faded(256)));
        assert!(!draws(&faded(257)));
    }

    #[test]
    fn more_than_8_nested_elements_with_an_opacity_are_refused() {
        let nested = |depth: usize| {
            svg16(&format!(
                "{}{BLACK_RECT}{}",
                r#"<g opacity=".9">"#.repeat(depth),
                "</g>".repeat(depth)
            ))
        };
        assert!(draws(&nested(8)));
        assert!(!draws(&nested(9)));
    }

    #[test]
    fn more_than_16384_path_tokens_are_refused() {
        // `M0 0` is 3 tokens and each ` L1 0 L1 1` 6 more; the path
        // encloses a triangle, so it leaves ink when it is drawn.
        let path = |repeats: usize| {
            let data = format!("M0 0{}", " L1 0 L1 1".repeat(repeats));
            svg16(&format!(r##"<path d="{data}" fill="#000"/>"##))
        };
        assert!(draws(&path(2730)), "16383 tokens");
        assert!(!draws(&path(2731)), "16389 tokens");
    }

    #[test]
    fn more_than_a_mebibyte_of_attribute_values_is_refused() {
        let padded = |bytes: usize| {
            svg16(&format!(
                r##"<rect width="16" height="16" transform="{}translate(0)"/>"##,
                " ".repeat(bytes)
            ))
        };
        assert!(draws(&padded(1024 * 1024 - 1024)));
        assert!(!draws(&padded(1024 * 1024 + 1024)));
    }

    #[test]
    fn what_the_allowlist_leaves_out_is_refused() {
        let bodies = [
            r##"<defs><g id="a"><rect width="16" height="16"/></g></defs><use href="#a"/>"##,
            r##"<defs><clipPath id="c"><rect width="8" height="8"/></clipPath></defs><rect width="16" height="16" clip-path="url(#c)"/>"##,
            r##"<defs><symbol id="s"><rect width="16" height="16"/></symbol></defs><use href="#s"/>"##,
            r##"<style>.a{fill:#000}</style><rect class="a" width="16" height="16"/>"##,
            r##"<rect width="16" height="16" style="fill:url(#g)"/>"##,
            r##"<text x="0" y="12" font-size="12">M</text><rect width="16" height="16"/>"##,
            r##"<rect width="16" height="16" stroke="#000" stroke-dasharray="2 2"/>"##,
            r##"<foreignObject width="16" height="16"/><rect width="16" height="16"/>"##,
            r##"<switch><rect width="16" height="16"/></switch>"##,
            r##"<defs><pattern id="p" width="4" height="4"><rect width="4" height="4"/></pattern></defs><rect width="16" height="16" fill="url(#p)"/>"##,
            r##"<filter id="f"><feFlood/></filter><rect width="16" height="16" filter="url(#f)"/>"##,
            r##"<image width="16" height="16" href="data:image/png;base64,AAAA"/>"##,
        ];
        for body in bodies {
            assert!(!draws(&svg16(body)), "{body}");
        }
    }

    // =========================================================
    // Icons as editors and icon sets write them
    // =========================================================

    #[test]
    fn the_bundled_gadget_icon_renders_like_the_trusted_path() {
        let icon: &'static [u8] = include_bytes!("../../../gadgets/zerotier/assets/icon.svg");
        for side in [24, 72] {
            let allowed = decode_square(ImageFormat::Svg, icon, side).expect("the icon is allowed");
            let trusted =
                decode_trusted_square(ImageFormat::Svg, icon, side).expect("the icon renders");
            assert_eq!(allowed.as_bytes(0), trusted.as_bytes(0), "{side} px");
            assert!(has_ink(&rgba_from_render_image(&allowed).expect("a frame")));
        }
    }

    #[test]
    fn icons_in_the_styles_of_common_tools_draw() {
        let icons = [
            // A Heroicons solid icon.
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" data-slot="icon"><path fill-rule="evenodd" d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20z" clip-rule="evenodd"/></svg>"##,
            // Illustrator's root attributes, with a style that holds one
            // inert property.
            r##"<svg version="1.1" id="Layer_1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" x="0px" y="0px" viewBox="0 0 24 24" style="enable-background:new 0 0 24 24;" xml:space="preserve"><g><path fill="#FF0000" d="M2 2h20v20H2z"/></g></svg>"##,
            // Inkscape: a title, metadata, a foreign element and style
            // attributes with properties of its own.
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" viewBox="0 0 24 24"><title>x</title><metadata><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/></metadata><sodipodi:namedview/><g inkscape:label="Layer" style="display:inline"><path d="M2 2h20v20H2z" style="fill:#00f;stroke:#000;stroke-dasharray:none;-inkscape-stroke:none;font-size:12px"/></g></svg>"##,
            // A gradient with the stops of another one.
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 24 24"><defs><linearGradient id="a"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient><linearGradient id="b" xlink:href="#a" x1="0" y1="0" x2="1" y2="1"/></defs><rect width="24" height="24" fill="url(#b)"/></svg>"##,
        ];
        for icon in icons {
            assert!(draws(icon), "{icon}");
        }
    }

    // =========================================================
    // Numbers
    // =========================================================
    //
    // A drawing may only use numbers that keep the geometry small: kurbo
    // splits an arc into about (1.1163 r / 0.1)^(1/6) cubics per full turn,
    // so a radius of 1e70 asks for 3e11 of them, and the stroker loses
    // precision once the picture reaches millions of device pixels. The
    // fixtures use numbers past the bound that the old code still survives;
    // the radius that kurbo needs 3e11 cubics for would not return there.

    fn svg64(body: &str) -> String {
        format!(r#"<svg {SVG_HEAD} viewBox="0 0 64 64">{body}</svg>"#)
    }

    #[test]
    fn an_arc_with_a_radius_past_the_bound_is_refused() {
        let arc = |end: &str| {
            svg64(&format!(
                r##"<path d="M0 32A1 1 0 0 0 {end} 32" fill="none" stroke="#000" stroke-width="4"/>"##
            ))
        };
        assert!(draws(&arc("60")), "the control does not draw");
        assert!(!draws(&arc("1e18")));
    }

    #[test]
    fn a_circle_past_the_bound_is_refused() {
        let circle = |radius: &str| svg64(&format!(r#"<circle cx="32" cy="32" r="{radius}"/>"#));
        assert!(draws(&circle("62500")), "the bound itself");
        assert!(!draws(&circle("62501")));
        assert!(!draws(&circle("1e20")));
    }

    #[test]
    fn a_length_in_a_unit_counts_in_user_units() {
        let circle = |radius: &str| svg64(&format!(r#"<circle cx="32" cy="32" r="{radius}"/>"#));
        assert!(draws(&circle("100em")), "1200 units");
        assert!(!draws(&circle("6000em")), "72000 units");
        assert!(!draws(&circle("700in")), "67200 units");
        assert!(!draws(&circle("1e9%")));
    }

    #[test]
    fn the_sum_of_a_paths_numbers_is_bounded_too() {
        let triangle = |side: &str| {
            svg64(&format!(
                r##"<path d="M0 0 l{side} 0 l0 {side} z" fill="#000"/>"##
            ))
        };
        assert!(draws(&triangle("30000")), "60000 in all");
        assert!(!draws(&triangle("40000")), "80000 in all");
    }

    #[test]
    fn a_tiny_view_box_lowers_the_bound() {
        let tiny = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 0.001 0.001"><circle cx="0" cy="0" r="2"/></svg>"##;
        assert!(!draws(tiny));
    }

    #[test]
    fn a_stroke_width_past_the_bound_is_refused() {
        let wide = |width: &str| {
            svg64(&format!(
                r##"<path d="M0 0 L60 60" stroke="#000" stroke-width="{width}"/>"##
            ))
        };
        assert!(draws(&wide("62500")));
        assert!(!draws(&wide("1e9")));
    }

    #[test]
    fn transforms_that_scale_past_the_bound_in_a_chain_are_refused() {
        let nested = |scale: &str, depth: usize| {
            svg64(&format!(
                "{}{}{}",
                format!(r#"<g transform="scale({scale})">"#).repeat(depth),
                r#"<circle cx="0" cy="0" r="1"/>"#,
                "</g>".repeat(depth)
            ))
        };
        assert!(draws(&nested("10", 1)));
        assert!(!draws(&nested("1000", 3)));
    }

    #[test]
    fn a_skew_is_refused() {
        let skewed = svg64(r#"<rect width="8" height="8" transform="skewX(30)"/>"#);
        assert!(!draws(&skewed));
    }

    // =========================================================
    // The root, and what strokes inherit
    // =========================================================

    #[test]
    fn a_root_without_a_view_box_needs_a_plain_width_and_height() {
        let sized = |attributes: &str| {
            format!(r#"<svg {SVG_HEAD} {attributes}><rect width="16" height="16"/></svg>"#)
        };
        assert!(draws(&sized(r#"width="16" height="16""#)));
        assert!(draws(&sized(r#"width="16px" height="16px""#)));
        // usvg sizes the picture 0.001 by 0.001 and scales it by 5e5.
        assert!(!draws(&sized(r#"width="0.001%" height="0.001%""#)));
        assert!(!draws(&sized(r#"width="1in" height="1in""#)));
        assert!(!draws(&sized(r#"width="16""#)));
        assert!(!draws(&sized("")));
    }

    #[test]
    fn a_view_box_that_is_not_four_plain_numbers_is_refused() {
        // usvg refuses these and falls back to the width and height.
        for view_box in [
            "0 0 x 64 64",
            "0 0 64px 64",
            "0 0 64",
            "0 0 64 64 64",
            "0 0 64 -1",
        ] {
            let svg = format!(
                r#"<svg {SVG_HEAD} width="16" height="16" viewBox="{view_box}"><rect width="8" height="8"/></svg>"#
            );
            assert!(!draws(&svg), "{view_box}");
        }
    }

    #[test]
    fn the_size_of_the_picture_comes_from_the_view_box_not_from_the_attributes() {
        // usvg takes the larger scale of a slice, here 64 / 1e-30.
        let circle = r#"<circle cx="32" cy="32" r="32"/>"#;
        let sliced = format!(
            r#"<svg {SVG_HEAD} viewBox="0 0 64 64" width="1e-30" height="64" preserveAspectRatio="xMidYMid slice">{circle}</svg>"#
        );
        let plain =
            format!(r#"<svg {SVG_HEAD} viewBox="0 0 64 64" width="64" height="64">{circle}</svg>"#);
        let sliced = decode_square(ImageFormat::Svg, sliced.as_bytes(), 32).expect("renders");
        let plain = decode_square(ImageFormat::Svg, plain.as_bytes(), 32).expect("renders");
        assert_eq!(sliced.as_bytes(0), plain.as_bytes(0));
    }

    #[test]
    fn an_inherited_stroke_width_is_bounded_in_the_space_it_is_used_in() {
        let svg = svg64(
            r##"<g stroke-width="62500"><g transform="scale(1000)"><path d="M0 0L1 1" stroke="#000"/></g></g>"##,
        );
        assert!(!draws(&svg));
        let plain = svg64(
            r##"<g stroke-width="6"><g transform="scale(2)"><path d="M0 0L30 30" stroke="#000"/></g></g>"##,
        );
        assert!(draws(&plain));
    }

    #[test]
    fn a_miterlimit_above_10_is_refused_also_when_inherited() {
        let miter = |value: &str| {
            svg64(&format!(
                r##"<g stroke-miterlimit="{value}"><path d="M0 0L30 30L60 0" stroke="#000" fill="none"/></g>"##
            ))
        };
        assert!(draws(&miter("10")));
        assert!(!draws(&miter("10.5")));
        assert!(!draws(&miter("10000")));
    }

    #[test]
    fn the_shift_of_a_rotation_about_a_point_counts_twice() {
        let svg = svg64(
            r#"<g transform="rotate(45 15000 15000)"><circle cx="15000" cy="15000" r="22000"/></g>"#,
        );
        assert!(!draws(&svg));
    }

    #[test]
    fn a_box_smaller_than_a_millionth_is_refused() {
        let boxed = |side: &str| {
            format!(
                r#"<svg {SVG_HEAD} viewBox="0 0 {side} {side}"><rect width="1" height="1"/></svg>"#
            )
        };
        assert!(!draws(&boxed("1e-40")));
        assert!(!draws(&boxed("9e-7")));
    }
}
