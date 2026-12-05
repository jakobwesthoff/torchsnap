// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's icon, for the sidebar and the Gadgets page.

use gpui::{App, Entity, RenderImage};
use torchsnap_core::wasm::manifest::GadgetIcon;
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::icon::Icon;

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
        // name as a string, so the other ADR 0027 prefixes arrive here.
        GadgetIconRef::Manifest(GadgetIcon::Asset(value)) => match value.strip_prefix("emoji:") {
            Some("") => Picture::Fallback,
            Some(emoji) => Picture::Emoji(emoji),
            None => Picture::Image,
        },
    }
}

/// The largest `data:` URL the app reads: a base64 payload of
/// [`MAX_FILE_BYTES`] plus its header.
pub const MAX_DATA_URL_BYTES: usize = MAX_FILE_BYTES / 3 * 4 + 4 + 256;

/// The image bytes inside a `data:image/...;base64,` URL. `None` for any
/// other kind of URL, a payload that is no base64 and a URL over
/// [`MAX_DATA_URL_BYTES`].
pub fn data_url_bytes(url: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;

    if url.len() > MAX_DATA_URL_BYTES {
        return None;
    }
    let rest = url.strip_prefix("data:")?;
    let (header, payload) = rest.split_once(',')?;
    let (mime_and_parameters, base64) = header.rsplit_once(';')?;
    if !base64.eq_ignore_ascii_case("base64") {
        return None;
    }
    // Only images are icons. A percent-encoded payload would be an SVG,
    // which the app cannot draw, so base64 is the one encoding read.
    let mime = mime_and_parameters.split(';').next()?;
    if !mime.trim().to_ascii_lowercase().starts_with("image/") {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .ok()
}

/// The largest icon file the app decodes. A manifest icon is a small
/// picture; a bigger file is refused instead of decoded.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;

/// The longest side of an icon picture the app decodes, checked from the
/// file's header before any pixel is decoded.
pub const MAX_EDGE: u32 = 1024;

/// A gadget's icon file as the launcher decodes it, after the checks
/// that keep a hostile file from costing memory: at most
/// [`MAX_FILE_BYTES`], a PNG, WebP or ICO header, and sides of at most
/// [`MAX_EDGE`]. `None` with a log record for a file that fails one.
pub fn checked_icon(bytes: &[u8]) -> Option<IconBytes> {
    if bytes.len() > MAX_FILE_BYTES {
        log::warn!("an icon file of {} bytes is over the limit", bytes.len());
        return None;
    }
    let format = match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => IconFormat::Png,
        Ok(image::ImageFormat::WebP) => IconFormat::Webp,
        Ok(image::ImageFormat::Ico) => IconFormat::Ico,
        _ => {
            log::warn!("an icon file is no PNG, WebP or ICO image");
            return None;
        }
    };
    // The header names the picture's size, so a decompression bomb is
    // turned away before it allocates anything.
    let dimensions = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok());
    let Some((width, height)) = dimensions else {
        log::warn!("the header of an icon file is unreadable");
        return None;
    };
    if width > MAX_EDGE || height > MAX_EDGE {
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

/// The icon of gadget `id`, `size` points square. An image file shows
/// once the gadgets model has decoded it for this screen's `scale`;
/// until then, and for a file the app refuses, the fallback icon shows.
pub fn gadget_icon(
    assets: &HeroIconAssets,
    gadgets: &Entity<GadgetsModel>,
    id: &str,
    icon: &GadgetIconRef,
    size: f32,
    scale: f32,
    cx: &mut App,
) -> Icon {
    let drawn = match picture(icon) {
        Picture::Hero(name) => Icon::hero(assets, name),
        Picture::Emoji(emoji) => Icon::emoji(emoji.to_owned()),
        Picture::Image => {
            let pixel_size = (size * scale).round() as u32;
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
mod tests {
    use super::*;

    #[test]
    fn a_native_gadgets_iconify_name_names_a_heroicon() {
        let icon = GadgetIconRef::Iconify("heroicons:cog-8-tooth");
        assert_eq!(picture(&icon), Picture::Hero("cog-8-tooth"));
    }

    #[test]
    fn an_iconify_name_of_another_set_has_no_picture() {
        let icon = GadgetIconRef::Iconify("mdi:cog");
        assert_eq!(picture(&icon), Picture::Fallback);
    }

    #[test]
    fn a_manifests_heroicon_names_a_heroicon() {
        let icon = GadgetIconRef::Manifest(GadgetIcon::HeroIcon("calculator".to_owned()));
        assert_eq!(picture(&icon), Picture::Hero("calculator"));
    }

    #[test]
    fn a_manifests_image_asset_names_an_image_file() {
        let icon = GadgetIconRef::Manifest(GadgetIcon::Asset("assets/icon.webp".to_owned()));
        assert_eq!(picture(&icon), Picture::Image);
    }

    fn base64_of(bytes: &[u8]) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn a_manifests_emoji_icon_names_a_character() {
        let icon = GadgetIconRef::Manifest(GadgetIcon::Asset("emoji:🧮".to_owned()));
        assert_eq!(picture(&icon), Picture::Emoji("🧮"));
    }

    #[test]
    fn an_emoji_icon_without_a_character_has_no_picture() {
        let icon = GadgetIconRef::Manifest(GadgetIcon::Asset("emoji:".to_owned()));
        assert_eq!(picture(&icon), Picture::Fallback);
    }

    #[test]
    fn a_manifests_data_url_names_an_image() {
        let icon =
            GadgetIconRef::Manifest(GadgetIcon::Asset("data:image/png;base64,AAAA".to_owned()));
        assert_eq!(picture(&icon), Picture::Image);
    }

    #[test]
    fn a_data_url_yields_the_bytes_of_its_payload() {
        for (mime, format) in [
            ("png", image::ImageFormat::Png),
            ("webp", image::ImageFormat::WebP),
            ("x-icon", image::ImageFormat::Ico),
        ] {
            let file = encoded(8, 8, format);
            let url = format!("data:image/{mime};base64,{}", base64_of(&file));
            assert_eq!(data_url_bytes(&url), Some(file), "{mime}");
        }
    }

    #[test]
    fn a_data_url_may_carry_parameters_and_an_upper_case_mime_type() {
        let url = format!("data:Image/PNG;charset=utf-8;base64,{}", base64_of(b"abc"));
        assert_eq!(data_url_bytes(&url), Some(b"abc".to_vec()));
    }

    #[test]
    fn a_data_url_that_is_no_base64_image_is_refused() {
        let payload = base64_of(b"abc");
        for url in [
            format!("data:text/plain;base64,{payload}"),
            "data:image/svg+xml,%3Csvg%3E".to_owned(),
            "data:image/png;base64,!!not base64!!".to_owned(),
            "data:image/png;base64".to_owned(),
            format!("https://example.org/a.png?{payload}"),
            payload,
        ] {
            assert_eq!(data_url_bytes(&url), None, "{url}");
        }
    }

    #[test]
    fn a_data_url_over_the_length_limit_is_refused_and_one_at_it_is_not() {
        let header = "data:image/png;base64,";
        // Base64 comes in groups of four characters.
        let payload_len = (MAX_DATA_URL_BYTES - header.len()) / 4 * 4;
        let at_limit = format!("{header}{}", "A".repeat(payload_len));
        assert!(data_url_bytes(&at_limit).is_some());
        let over = format!("{at_limit}AAAA");
        assert_eq!(data_url_bytes(&over), None);
    }

    fn encoded(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .expect("encoding to memory cannot fail");
        bytes
    }

    #[test]
    fn png_webp_and_ico_files_decode_at_the_drawn_size() {
        for format in [
            image::ImageFormat::Png,
            image::ImageFormat::WebP,
            image::ImageFormat::Ico,
        ] {
            let image = decode_image(&encoded(48, 48, format), 36)
                .unwrap_or_else(|| panic!("{format:?} decodes"));
            let size = image.size(0);
            assert_eq!((size.width.0, size.height.0), (36, 36), "{format:?}");
        }
    }

    #[test]
    fn a_file_that_is_no_image_is_refused() {
        assert!(decode_image(b"<svg xmlns='http://www.w3.org/2000/svg'/>", 36).is_none());
        assert!(decode_image(&[], 36).is_none());
    }

    #[test]
    fn a_truncated_image_is_refused() {
        let png = encoded(48, 48, image::ImageFormat::Png);
        assert!(decode_image(&png[..png.len() / 2], 36).is_none());
    }

    #[test]
    fn a_file_over_the_byte_limit_is_refused() {
        let mut png = encoded(48, 48, image::ImageFormat::Png);
        png.resize(MAX_FILE_BYTES + 1, 0);
        assert!(decode_image(&png, 36).is_none());
    }

    #[test]
    fn a_picture_over_the_edge_limit_is_refused_and_one_at_it_is_not() {
        let at_limit = encoded(MAX_EDGE, 1, image::ImageFormat::Png);
        assert!(decode_image(&at_limit, 36).is_some());
        let over = encoded(MAX_EDGE + 1, 1, image::ImageFormat::Png);
        assert!(decode_image(&over, 36).is_none());
    }
}
