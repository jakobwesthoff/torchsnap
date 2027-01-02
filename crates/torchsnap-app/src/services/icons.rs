// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The decoding of a result's icon.

use gpui::{ImageFormat, RenderImage};
use torchsnap_ui::image::decode_square;

use crate::ports::launcher::{IconBytes, IconFormat};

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
#[path = "icons_tests.rs"]
mod tests;
