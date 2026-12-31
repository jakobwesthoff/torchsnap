// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pictures. [`ImageFormat`] names the format of one, such as of a copy on
//! the clipboard.

use crate::torchsnap::host::image_types as wit;

pub use torchsnap_gadget_ui::images::ImageFormat;

impl From<ImageFormat> for wit::ImageFormat {
    fn from(format: ImageFormat) -> Self {
        match format {
            ImageFormat::Png => Self::Png,
            ImageFormat::Jpeg => Self::Jpeg,
            ImageFormat::Webp => Self::Webp,
            ImageFormat::Gif => Self::Gif,
            ImageFormat::Tiff => Self::Tiff,
            ImageFormat::Bmp => Self::Bmp,
            ImageFormat::Other(name) => Self::Other(name),
        }
    }
}

impl From<wit::ImageFormat> for ImageFormat {
    fn from(format: wit::ImageFormat) -> Self {
        match format {
            wit::ImageFormat::Png => Self::Png,
            wit::ImageFormat::Jpeg => Self::Jpeg,
            wit::ImageFormat::Webp => Self::Webp,
            wit::ImageFormat::Gif => Self::Gif,
            wit::ImageFormat::Tiff => Self::Tiff,
            wit::ImageFormat::Bmp => Self::Bmp,
            wit::ImageFormat::Other(name) => Self::Other(name),
        }
    }
}
