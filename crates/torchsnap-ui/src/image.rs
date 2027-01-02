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
/// is refused. The `'static` bound is there for data compiled into the
/// app (`include_bytes!`): what is read at run time does not meet it
/// unless it is leaked.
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
    let decoded = decode_bounded(format, bytes, DECODE_LIMITS).ok()?;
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
/// decoded, a PNG in a box aside.
pub const MAX_DECODE_SIDE: u32 = 4096;

/// The most the decoder may allocate for one such picture: a picture at
/// the side limit in RGBA. In [`decode_box`] no later step allocates more
/// at once: the RGBA copy for drawing and the picture scaled into its box
/// are each at most one such frame.
pub const MAX_DECODE_BYTES: u64 = 64 * 1024 * 1024;

/// The widest and tallest PNG that [`decode_box`] decodes.
pub const MAX_BOX_PNG_SIDE: u32 = 16_384;

/// The most the pixels of such a PNG may take. A colour profile in the file
/// may take as much again.
const MAX_BOX_PNG_BYTES: u64 = 256 * 1024 * 1024;

/// What the header of a picture is checked against before its pixels are
/// decoded.
#[derive(Clone, Copy)]
struct DecodeLimits {
    side: u32,
    bytes: u64,
}

const DECODE_LIMITS: DecodeLimits = DecodeLimits {
    side: MAX_DECODE_SIDE,
    bytes: MAX_DECODE_BYTES,
};

/// The PNG decoder refuses pixels beyond its limit before it allocates them,
/// so a PNG in a box may be larger than other pictures. A screenshot of
/// several screens is wider than [`MAX_DECODE_SIDE`]. A colour profile in the
/// file may take as much memory again as the pixels.
const BOX_PNG_LIMITS: DecodeLimits = DecodeLimits {
    side: MAX_BOX_PNG_SIDE,
    bytes: MAX_BOX_PNG_BYTES,
};

/// Why a picture was not decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeRefusal {
    /// No decoder for the format is enabled (BMP, TIFF, PNM).
    Unsupported,
    /// The header declares a picture wider, taller or larger to decode
    /// than its format's limits allow.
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
    DecodeLimits { side, bytes: alloc }: DecodeLimits,
) -> Result<image::DynamicImage, DecodeRefusal> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(alloc);
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    reader.limits(limits);
    reader.decode().map_err(|error| {
        log::debug!("Could not decode an image: {error}");
        match error {
            image::ImageError::Limits(_) => DecodeRefusal::TooLarge,
            _ => DecodeRefusal::Undecodable,
        }
    })
}

/// The widest and tallest box [`decode_box`] fits a picture into, and so the
/// largest picture it returns.
const MAX_BOX_SIDE: u32 = 4096;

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
        box_px.0.clamp(1, MAX_BOX_SIDE),
        box_px.1.clamp(1, MAX_BOX_SIDE),
    );
    let rgba = match format {
        ImageFormat::Svg => {
            let tree = parse_untrusted_svg(bytes).map_err(|refusal| {
                log::warn!("Could not draw an SVG image: {refusal}");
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
            let limits = match format {
                image::ImageFormat::Png => BOX_PNG_LIMITS,
                _ => DECODE_LIMITS,
            };
            let decoded = with_8_bit_channels(decode_bounded(format, bytes, limits)?);
            let source = (decoded.width(), decoded.height());
            let (width, height) = fitted_size(source, box_px, fit, Scaling::DownOnly, MAX_BOX_SIDE);
            // Scaled in the picture's own pixel format and converted to
            // RGBA after, so a large grey picture is never four times its
            // size in memory.
            let scaled = if (width, height) == source {
                decoded
            } else {
                decoded.thumbnail_exact(width, height)
            };
            crop_to_box(scaled.into_rgba8(), box_px, fit)
        }
    };
    Ok(render_image_from_rgba(rgba))
}

/// `image` with 8 bits a channel, in the same layout. The scaling sums the
/// source pixels of each output pixel in 32 bits, which 16-bit channels
/// overflow from 65,536 pixels on. 8-bit channels do from about 16.8
/// million, which takes a box under about 4 pixels a side.
fn with_8_bit_channels(image: image::DynamicImage) -> image::DynamicImage {
    use image::DynamicImage;

    match image {
        DynamicImage::ImageLuma16(_) => DynamicImage::ImageLuma8(image.into_luma8()),
        DynamicImage::ImageLumaA16(_) => DynamicImage::ImageLumaA8(image.into_luma_alpha8()),
        DynamicImage::ImageRgb16(_) => DynamicImage::ImageRgb8(image.into_rgb8()),
        DynamicImage::ImageRgba16(_) => DynamicImage::ImageRgba8(image.into_rgba8()),
        other => other,
    }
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

/// The usvg resolvers of the app: no `<image href>` resolves, whatever it
/// names. The allowlist leaves no `<image>` in a document from outside, so
/// this is a second guard there and the only one for the app's own SVG.
fn svg_resolvers() -> resvg::usvg::Resolvers<'static> {
    use resvg::usvg;

    usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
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
    usvg::Tree::from_str(&clean, &usvg::Options::default(), &svg_resolvers())
        .map_err(|error| Refusal::Unparsable(error.to_string()))
}

fn rasterise_untrusted_svg(bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    let tree = parse_untrusted_svg(bytes)
        .inspect_err(|refusal| log::warn!("Could not draw an SVG image: {refusal}"))
        .ok()?;
    render_tree(&tree, pixel_size, MAX_UNTRUSTED_RASTER_SIDE)
}

fn rasterise_trusted_svg(bytes: &'static [u8], pixel_size: u32) -> Option<RenderImage> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &options, &svg_resolvers())
        .inspect_err(|error| log::warn!("Could not parse an SVG of the app: {error}"))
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
pub const MAX_UNREADY_ENTRIES: usize = 256;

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
        while self.unready > MAX_UNREADY_ENTRIES {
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
#[path = "image_tests.rs"]
mod tests;
