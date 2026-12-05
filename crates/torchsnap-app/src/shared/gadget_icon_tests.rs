// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
    let icon = GadgetIconRef::Manifest(GadgetIcon::Asset("data:image/png;base64,AAAA".to_owned()));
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

/// An SVG icon whose `<image>` names `href`.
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
fn an_svg_icon_of_shapes_draws_and_one_naming_a_local_png_shows_the_fallback() {
    let shapes = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16"/></svg>"#;
    let drawn = decode_image(shapes, 16).expect("a rect icon decodes");
    assert!(has_ink(&drawn), "the control does not draw");

    let png = encoded(8, 8, image::ImageFormat::Png);
    let dir = tempfile::tempdir().expect("a temp dir");
    let foreign = dir.path().join("foreign.png");
    std::fs::write(&foreign, &png).expect("the temp dir is writable");
    let icon = svg_icon_naming(&foreign.to_string_lossy());
    assert!(decode_image(&icon, 16).is_none(), "the file was drawn");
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
    assert!(decode_image(&bytes, 16).is_none(), "the file was drawn");
}
