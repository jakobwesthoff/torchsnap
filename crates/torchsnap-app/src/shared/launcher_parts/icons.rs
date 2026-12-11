// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Result icons: the launcher's bounded cache of decoded icons, keyed by
//! the entry's icon and the pixel size, built on `torchsnap_ui::image`.
//!
//! Hero icons are drawn by `svg()` from `torchsnap_ui::assets`, and
//! template icons by `svg()` from their file, neither through the cache.

use std::path::Path;

use gpui::{ImageFormat, RenderImage};
use torchsnap_ui::image::{ImageCache, ImageKey, ImageState, decode_square};
use torchsnap_ui_kit::Icon;

use crate::ports::launcher::{IconBytes, IconFormat};

pub type IconCache = ImageCache<Icon>;
pub type IconKey = ImageKey<Icon>;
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

/// The SVG file of a template icon, which a built-in gadget names as an
/// asset icon under the host's template icon scheme. `None` for any other
/// icon.
pub fn template_icon_file(icon: &Icon) -> Option<&Path> {
    match icon {
        Icon::AssetIcon(asset) => {
            torchsnap_gadget_services::images::icons::template_icon_file(asset)
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
