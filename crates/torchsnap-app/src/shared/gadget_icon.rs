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
        GadgetIconRef::Manifest(GadgetIcon::Asset(_)) => Picture::Image,
    }
}

/// The largest icon file the app decodes. A manifest icon is a small
/// picture; a bigger file is refused instead of decoded.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;

/// The longest side of an icon picture the app decodes, checked from the
/// file's header before any pixel is decoded.
pub const MAX_EDGE: u32 = 1024;

/// Decodes a gadget's icon file and scales it to `pixel_size` square.
/// `None` for a file that is too big, no PNG, WebP or ICO image, or
/// broken. Runs on a background thread.
pub fn decode_image(bytes: &[u8], pixel_size: u32) -> Option<RenderImage> {
    if bytes.len() > MAX_FILE_BYTES {
        return None;
    }
    let format = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => IconFormat::Png,
        image::ImageFormat::WebP => IconFormat::Webp,
        image::ImageFormat::Ico => IconFormat::Ico,
        _ => return None,
    };
    // The header names the picture's size, so a decompression bomb is
    // turned away before it allocates anything.
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if width > MAX_EDGE || height > MAX_EDGE {
        return None;
    }
    let icon = IconBytes {
        format,
        bytes: bytes.to_vec(),
    };
    icons::decode_icon(&icon, pixel_size)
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
