// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's icon, for the sidebar and the Gadgets page.

use gpui::{App, Entity, RenderImage};
use torchsnap_gadget_runtime::manifest::{GadgetIcon, GadgetId};
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::icon::Icon;
use torchsnap_ui::theme::IconStep;

use crate::models::gadgets::GadgetsModel;
use crate::ports::gadgets::GadgetIconRef;
use crate::ports::launcher::{IconBytes, IconFormat};
use crate::shared::launcher_parts::icons;

/// Which picture a gadget's icon names.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Picture<'a> {
    /// A Heroicon by its bare name, such as `puzzle-piece`.
    Hero(&'a str),
    /// A character drawn as text, from an `emoji:` icon.
    Emoji(&'a str),
    /// An image file in the gadget's archive, read through the gadgets
    /// model.
    Image,
    /// No picture the app can draw.
    Fallback,
}

fn picture(icon: &GadgetIconRef) -> Picture<'_> {
    match icon {
        GadgetIconRef::Iconify(name) => match name.strip_prefix("heroicons:") {
            Some(hero) => Picture::Hero(hero),
            None => Picture::Fallback,
        },
        GadgetIconRef::Manifest(GadgetIcon::HeroIcon(name)) => Picture::Hero(name),
        // The manifest parser keeps every icon that is no `heroicons:`
        // name as a string, so the other ADR 0014 prefixes arrive here.
        GadgetIconRef::Manifest(GadgetIcon::Asset(value)) => match value.strip_prefix("emoji:") {
            Some("") => Picture::Fallback,
            Some(emoji) => Picture::Emoji(emoji),
            None => Picture::Image,
        },
    }
}

/// The largest `data:` URL the app reads, the one core passes on.
pub use torchsnap_gadget_services::host_api::commands::types::MAX_DATA_URL_BYTES;

/// The image bytes inside a `data:image/...` URL, base64 or percent-encoded.
/// `None` for any other kind of URL, a base64 payload that does not decode
/// and a URL over [`MAX_DATA_URL_BYTES`].
pub fn data_url_bytes(url: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;

    if url.len() > MAX_DATA_URL_BYTES {
        return None;
    }
    let rest = url.strip_prefix("data:")?;
    let (header, payload) = rest.split_once(',')?;
    let (mime_and_parameters, base64) = match header.rsplit_once(';') {
        Some((rest, flag)) if flag.eq_ignore_ascii_case("base64") => (rest, true),
        _ => (header, false),
    };
    let mime = mime_and_parameters.split(';').next()?;
    if !mime.trim().to_ascii_lowercase().starts_with("image/") {
        return None;
    }
    if base64 {
        base64::engine::general_purpose::STANDARD
            .decode(payload.trim())
            .ok()
    } else {
        // Percent-encoding is a no-op for characters that are not escaped,
        // so an SVG pasted in plain text reads the same way.
        Some(percent_encoding::percent_decode_str(payload).collect())
    }
}

/// The largest icon file the app decodes. A manifest icon is a small
/// picture; a bigger file is refused instead of decoded.
pub use torchsnap_gadget_services::host_api::commands::types::MAX_ICON_FILE_BYTES as MAX_FILE_BYTES;

/// The longest side of an icon picture the app decodes, checked from the
/// file's header before any pixel is decoded.
pub const MAX_SIDE: u32 = 1024;

/// Whether `bytes` read as an SVG document: an `<svg` element in the
/// first 4 KiB, which leaves room for an XML declaration, a doctype and
/// comments before it. Image magic numbers do not cover SVG.
pub(crate) fn looks_like_svg(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(4096)]
        .windows(4)
        .any(|window| window == b"<svg")
}

/// A gadget's icon file as the launcher decodes it, after the checks
/// that keep a hostile file from costing memory: at most
/// [`MAX_FILE_BYTES`], a PNG, WebP, ICO, JPEG, GIF or SVG file, and for
/// the pixel formats sides of at most [`MAX_SIDE`]. An SVG is rasterised
/// at the drawn size, so its own size costs nothing. `None` with a log
/// record for a file that fails one.
pub fn checked_icon(bytes: &[u8]) -> Option<IconBytes> {
    if bytes.len() > MAX_FILE_BYTES {
        log::warn!("an icon file of {} bytes is over the limit", bytes.len());
        return None;
    }
    let format = match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => IconFormat::Png,
        Ok(image::ImageFormat::WebP) => IconFormat::Webp,
        Ok(image::ImageFormat::Ico) => IconFormat::Ico,
        Ok(image::ImageFormat::Jpeg) => IconFormat::Jpeg,
        Ok(image::ImageFormat::Gif) => IconFormat::Gif,
        _ if looks_like_svg(bytes) => {
            return Some(IconBytes {
                format: IconFormat::Svg,
                bytes: bytes.to_vec(),
            });
        }
        _ => {
            log::warn!("an icon file is no PNG, WebP, ICO, JPEG, GIF or SVG image");
            return None;
        }
    };
    // The header names the picture's size, so a decompression bomb is
    // turned away before it allocates anything.
    let dimensions = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(image::ImageError::IoError)
        .and_then(image::ImageReader::into_dimensions);
    let (width, height) = match dimensions {
        Ok(dimensions) => dimensions,
        Err(error) => {
            log::warn!("the header of an icon file is unreadable: {error}");
            return None;
        }
    };
    if width > MAX_SIDE || height > MAX_SIDE {
        log::warn!("an icon of {width}x{height} pixels is over the limit");
        return None;
    }
    Some(IconBytes {
        format,
        bytes: bytes.to_vec(),
    })
}

/// Decodes a gadget's icon file and scales it to `pixel_size` square.
/// `None` for a file [`checked_icon`] refuses or one that is broken. Runs
/// on a background thread.
pub fn decode_image(bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    icons::decode_icon(&checked_icon(bytes)?, pixel_size)
}

/// The icon of gadget `id`, as large as the icon step `size`. An image file shows
/// once the gadgets model has decoded it for this screen's `scale`;
/// until then, and for a file the app refuses, the fallback icon shows.
pub fn gadget_icon(
    assets: &HeroIconAssets,
    gadgets: &Entity<GadgetsModel>,
    id: &GadgetId,
    icon: &GadgetIconRef,
    size: IconStep,
    scale: f32,
    cx: &mut App,
) -> Icon {
    let drawn = match picture(icon) {
        Picture::Hero(name) => Icon::hero(assets, name),
        Picture::Emoji(emoji) => Icon::emoji(emoji.to_owned()),
        Picture::Image => {
            let side = f32::from(torchsnap_ui::theme::metrics(cx).icon_step(size));
            let pixel_size = (side * scale).round() as u32;
            match gadgets.update(cx, |gadgets, cx| gadgets.icon_image(id, pixel_size, cx)) {
                Some(image) => Icon::image(image),
                None => Icon::fallback(),
            }
        }
        Picture::Fallback => Icon::fallback(),
    };
    drawn.size(size)
}

#[cfg(test)]
#[path = "gadget_icon_tests.rs"]
mod tests;
