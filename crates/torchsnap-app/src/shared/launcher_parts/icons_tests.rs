// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn bytes(format: IconFormat) -> IconBytes {
    let mut bytes = Vec::new();
    let encoder = match format {
        IconFormat::Png => image::ImageFormat::Png,
        IconFormat::Webp => image::ImageFormat::WebP,
        IconFormat::Ico => image::ImageFormat::Ico,
        IconFormat::Jpeg => image::ImageFormat::Jpeg,
        IconFormat::Gif => image::ImageFormat::Gif,
        IconFormat::Svg => unreachable!("the test encodes rasters"),
    };
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        16,
        16,
        image::Rgba([10, 20, 30, 255]),
    ))
    .write_to(&mut std::io::Cursor::new(&mut bytes), encoder)
    .expect("encoding to memory cannot fail");
    IconBytes { format, bytes }
}

#[test]
fn every_icon_format_of_the_port_decodes_at_the_drawn_size() {
    for format in [
        IconFormat::Png,
        IconFormat::Webp,
        IconFormat::Ico,
        IconFormat::Jpeg,
        IconFormat::Gif,
    ] {
        let image =
            decode_icon(&bytes(format), 8).unwrap_or_else(|| panic!("{format:?} did not decode"));
        assert_eq!(image.size(0).width.0, 8, "{format:?}");
    }
    let svg = IconBytes {
        format: IconFormat::Svg,
        bytes: br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#.to_vec(),
    };
    assert!(decode_icon(&svg, 8).is_some());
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
        records[0].message.starts_with("an image did not decode: "),
        "{}",
        records[0].message
    );
}

#[test]
fn only_an_asset_icon_under_the_template_scheme_is_a_template_icon() {
    let svg = Path::new("/usr/share/icons/Adwaita/symbolic/display-symbolic.svg");
    let template = Icon::AssetIcon(torchsnap_gadget_services::images::icons::template_icon_url(
        svg,
    ));
    assert_eq!(template_icon_file(&template), Some(svg));
    for other in [
        Icon::AssetIcon("/cache/app.webp".into()),
        Icon::HeroIcon("cog".into()),
        Icon::DataUrl("data:image/png;base64,AA==".into()),
    ] {
        assert_eq!(template_icon_file(&other), None, "{other:?}");
    }
}
