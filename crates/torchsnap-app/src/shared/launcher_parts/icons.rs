// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Result icons: the launcher's bounded cache of decoded icons, keyed by
//! the entry's icon and the pixel size, built on `torchsnap_ui::image`.
//!
//! Hero icons are drawn by `svg()` from `torchsnap_ui::assets`.

use gpui::{ImageFormat, RenderImage};
use torchsnap_ui::image::{ImageCache, ImageKey, ImageState, decode_square};

use crate::ports::launcher::{EntryIcon, IconBytes, IconFormat};

pub type IconCache = ImageCache<EntryIcon>;
pub type IconKey = ImageKey<EntryIcon>;
pub type IconState = ImageState;

/// Decodes an icon and scales it to `pixel_size` square. Runs on a
/// background thread.
pub fn decode_icon(icon: &IconBytes, pixel_size: u32) -> Option<RenderImage> {
    let format = match icon.format {
        IconFormat::Png => ImageFormat::Png,
        IconFormat::Webp => ImageFormat::Webp,
        IconFormat::Ico => ImageFormat::Ico,
        IconFormat::Jpeg => ImageFormat::Jpeg,
        IconFormat::Gif => ImageFormat::Gif,
        IconFormat::Svg => ImageFormat::Svg,
    };
    decode_square(format, &icon.bytes, pixel_size)
}

#[cfg(test)]
mod tests {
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
            let image = decode_icon(&bytes(format), 8)
                .unwrap_or_else(|| panic!("{format:?} did not decode"));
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
}
