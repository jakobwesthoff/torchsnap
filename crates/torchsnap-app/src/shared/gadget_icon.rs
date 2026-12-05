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
pub const MAX_FILE_BYTES: usize = 1024 * 1024;

/// The longest side of an icon picture the app decodes, checked from the
/// file's header before any pixel is decoded.
pub const MAX_EDGE: u32 = 1024;

/// Whether `bytes` read as an SVG document: an `<svg` element in the
/// first 4 KiB, which leaves room for an XML declaration, a doctype and
/// comments before it. Image magic numbers do not cover SVG.
fn looks_like_svg(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(4096)]
        .windows(4)
        .any(|window| window == b"<svg")
}

/// A gadget's icon file as the launcher decodes it, after the checks
/// that keep a hostile file from costing memory: at most
/// [`MAX_FILE_BYTES`], a PNG, WebP, ICO, JPEG, GIF or SVG file, and for
/// the pixel formats sides of at most [`MAX_EDGE`]. An SVG is rasterised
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

    #[test]
    fn an_icon_with_an_unreadable_header_is_logged_with_the_cause() {
        let truncated_png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

        let records = crate::test_support::log_capture::logged_during(|| {
            assert!(checked_icon(&truncated_png).is_none());
        });

        assert_eq!(records.len(), 1, "{records:?}");
        let message = &records[0].message;
        assert!(
            message.starts_with("the header of an icon file is unreadable: "),
            "{message}"
        );
        assert!(!message.trim_end().ends_with(": "), "{message}");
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
    fn a_percent_encoded_data_url_yields_the_bytes_of_its_payload() {
        let url = "data:image/svg+xml;charset=utf-8,%3Csvg%20a%3D%22b%22%2F%3E";
        assert_eq!(data_url_bytes(url), Some(br#"<svg a="b"/>"#.to_vec()));
        let plain = "data:image/svg+xml,<svg/>";
        assert_eq!(data_url_bytes(plain), Some(b"<svg/>".to_vec()));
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

    const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="24">
        <rect width="48" height="24" fill="#0a141e"/></svg>"##;

    fn assert_drawn_at(image: Option<RenderImage>, side: i32, what: &str) {
        let image = image.unwrap_or_else(|| panic!("{what} decodes"));
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (side, side), "{what}");
    }

    #[test]
    fn a_jpeg_file_decodes_at_the_drawn_size() {
        let jpeg = encoded(48, 48, image::ImageFormat::Jpeg);
        assert_drawn_at(decode_image(&jpeg, 36), 36, "jpeg");
    }

    #[test]
    fn a_gif_file_decodes_at_the_drawn_size_from_its_first_frame() {
        let gif = encoded(48, 48, image::ImageFormat::Gif);
        assert_drawn_at(decode_image(&gif, 36), 36, "gif");
    }

    #[test]
    fn an_svg_file_is_rasterised_at_the_drawn_size() {
        assert_drawn_at(decode_image(SVG, 36), 36, "svg");
        let with_declaration = [b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\n".as_slice(), SVG].concat();
        assert_drawn_at(
            decode_image(&with_declaration, 36),
            36,
            "svg with declaration",
        );
    }

    #[test]
    fn an_svg_that_is_broken_or_over_the_byte_limit_is_refused() {
        assert!(decode_image(b"<svg xmlns='http://www.w3.org/2000/svg'", 36).is_none());
        assert!(decode_image(b"<html><svg></svg></html>", 36).is_none());
        let mut long = SVG.to_vec();
        long.resize(MAX_FILE_BYTES + 1, b' ');
        assert!(decode_image(&long, 36).is_none());
    }

    #[test]
    fn a_file_that_is_no_image_is_refused() {
        assert!(decode_image(b"plain text", 36).is_none());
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

    /// An SVG icon whose `<image>` names the PNG at `href`. A control with
    /// the same picture as a data URL proves the SVG draws when nothing
    /// is refused.
    fn svg_icon_naming(href: &str) -> Vec<u8> {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><image x="0" y="0" width="16" height="16" href="{href}"/></svg>"#
        )
        .into_bytes()
    }

    fn has_ink(image: &gpui::RenderImage) -> bool {
        image
            .as_bytes(0)
            .is_some_and(|bytes| bytes.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 0))
    }

    #[test]
    fn an_svg_icon_file_naming_a_local_png_draws_nothing_of_it() {
        let png = encoded(8, 8, image::ImageFormat::Png);
        let control = svg_icon_naming(&format!("data:image/png;base64,{}", base64_of(&png)));
        let control = decode_image(&control, 16).expect("the control icon decodes");
        assert!(has_ink(&control), "the control does not draw");

        let dir = tempfile::tempdir().expect("a temp dir");
        let foreign = dir.path().join("foreign.png");
        std::fs::write(&foreign, &png).expect("the temp dir is writable");
        let icon = svg_icon_naming(&foreign.to_string_lossy());
        let drawn = decode_image(&icon, 16);
        assert!(
            !drawn.is_some_and(|image| has_ink(&image)),
            "the file was drawn"
        );
    }

    #[test]
    fn a_data_url_svg_icon_naming_a_local_png_draws_nothing_of_it() {
        let png = encoded(8, 8, image::ImageFormat::Png);
        let dir = tempfile::tempdir().expect("a temp dir");
        let foreign = dir.path().join("foreign.png");
        std::fs::write(&foreign, &png).expect("the temp dir is writable");
        let svg = svg_icon_naming(&foreign.to_string_lossy());
        let url = format!("data:image/svg+xml;base64,{}", base64_of(&svg));

        let bytes = data_url_bytes(&url).expect("the data URL decodes");
        let drawn = decode_image(&bytes, 16);
        assert!(
            !drawn.is_some_and(|image| has_ink(&image)),
            "the file was drawn"
        );
    }
}
