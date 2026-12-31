// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pictures. [`ImageFormat`] names the format of one, such as of a copy on
//! the clipboard. [`info`] tells what the file of a picture says about it,
//! and [`transform`] writes it as a new file in another format or a smaller
//! size. Both take a [`Blob`], so the picture need not pass through the
//! gadget's memory, and neither needs a permission.
//!
//! A preview of a copied picture, for example, is a transformation inside a
//! task:
//!
//! ```
//! use torchsnap_gadget_sdk::blobs::Blob;
//! use torchsnap_gadget_sdk::images::{self, ImageSize, OutputFormat};
//!
//! async fn preview(picture: &Blob) -> Option<Blob> {
//!     let within = ImageSize { width: 480, height: 480 };
//!     images::transform(picture, OutputFormat::WebpLossy(85), Some(within))
//!         .await
//!         .ok()
//!         .map(|preview| preview.content)
//! }
//! ```

use crate::blobs::Blob;
use crate::executor::{RequestError, awaited, settled};
use crate::imports::images as imports;
use crate::torchsnap::host::image_types as wit_types;
use crate::torchsnap::host::images as wit;

pub use torchsnap_gadget_ui::images::{
    ImageError, ImageFormat, ImageInfo, ImageSize, JpegOptions, OutputFormat, Rgb,
};

/// The new picture of a [`transform`].
#[non_exhaustive]
pub struct TransformedImage {
    pub content: Blob,
    /// The size of the new picture.
    pub size: ImageSize,
}

impl TransformedImage {
    /// What a test answers a transformation with.
    pub fn new(content: Blob, size: ImageSize) -> Self {
        Self { content, size }
    }
}

/// What the file says about the picture, read without decoding it. Bytes
/// that are no picture of a format Torchsnap reads are an
/// [`ImageError::UnsupportedFormat`].
pub fn info(image: &Blob) -> Result<ImageInfo, ImageError> {
    imports::info(&image.inner)
        .map(Into::into)
        .map_err(Into::into)
}

/// The picture written as `output`, inside a task. With `fit_within` it is
/// scaled to fit inside that size, keeping its proportions, and never made
/// larger than it is.
///
/// Limits apply to the size of the source, to how many transformations a
/// gadget has and to how long one takes. The interface `images` in the WIT
/// names them. A quality outside 1 to 100, a side of 0 and a ninth
/// transformation are a [`RequestError::Rejected`].
pub async fn transform(
    image: &Blob,
    output: OutputFormat,
    fit_within: Option<ImageSize>,
) -> Result<TransformedImage, RequestError<ImageError>> {
    let started = imports::start_transform(&image.inner, output.into(), fit_within.map(Into::into));
    settled(awaited::<Result<TransformedImage, ImageError>>(started).await)
}

impl From<ImageFormat> for wit_types::ImageFormat {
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

impl From<wit_types::ImageFormat> for ImageFormat {
    fn from(format: wit_types::ImageFormat) -> Self {
        match format {
            wit_types::ImageFormat::Png => Self::Png,
            wit_types::ImageFormat::Jpeg => Self::Jpeg,
            wit_types::ImageFormat::Webp => Self::Webp,
            wit_types::ImageFormat::Gif => Self::Gif,
            wit_types::ImageFormat::Tiff => Self::Tiff,
            wit_types::ImageFormat::Bmp => Self::Bmp,
            wit_types::ImageFormat::Other(name) => Self::Other(name),
        }
    }
}

impl From<ImageSize> for wit_types::ImageSize {
    fn from(size: ImageSize) -> Self {
        Self {
            width: size.width,
            height: size.height,
        }
    }
}

impl From<wit_types::ImageSize> for ImageSize {
    fn from(size: wit_types::ImageSize) -> Self {
        Self {
            width: size.width,
            height: size.height,
        }
    }
}

impl From<OutputFormat> for wit::OutputFormat {
    fn from(output: OutputFormat) -> Self {
        match output {
            OutputFormat::Png => Self::Png,
            OutputFormat::Tiff => Self::Tiff,
            OutputFormat::WebpLossless => Self::WebpLossless,
            OutputFormat::WebpLossy(quality) => Self::WebpLossy(quality),
            OutputFormat::Jpeg(options) => Self::Jpeg(wit::JpegOptions {
                quality: options.quality,
                background: wit::Rgb {
                    red: options.background.red,
                    green: options.background.green,
                    blue: options.background.blue,
                },
            }),
        }
    }
}

impl From<wit::OutputFormat> for OutputFormat {
    fn from(output: wit::OutputFormat) -> Self {
        match output {
            wit::OutputFormat::Png => Self::Png,
            wit::OutputFormat::Tiff => Self::Tiff,
            wit::OutputFormat::WebpLossless => Self::WebpLossless,
            wit::OutputFormat::WebpLossy(quality) => Self::WebpLossy(quality),
            wit::OutputFormat::Jpeg(options) => Self::Jpeg(JpegOptions {
                quality: options.quality,
                background: Rgb {
                    red: options.background.red,
                    green: options.background.green,
                    blue: options.background.blue,
                },
            }),
        }
    }
}

impl From<wit::ImageError> for ImageError {
    fn from(error: wit::ImageError) -> Self {
        match error {
            wit::ImageError::UnsupportedFormat => Self::UnsupportedFormat,
            wit::ImageError::TooLarge => Self::TooLarge,
            wit::ImageError::Other(why) => Self::Other(why),
        }
    }
}

impl From<ImageError> for wit::ImageError {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::UnsupportedFormat => Self::UnsupportedFormat,
            ImageError::TooLarge => Self::TooLarge,
            ImageError::Other(why) => Self::Other(why),
        }
    }
}

impl From<wit::ImageInfo> for ImageInfo {
    fn from(info: wit::ImageInfo) -> Self {
        Self::new(
            info.format.into(),
            info.size.into(),
            info.has_alpha,
            info.bits_per_channel,
            info.animated,
        )
    }
}

impl From<ImageInfo> for wit::ImageInfo {
    fn from(info: ImageInfo) -> Self {
        Self {
            format: info.format.into(),
            size: info.size.into(),
            has_alpha: info.has_alpha,
            bits_per_channel: info.bits_per_channel,
            animated: info.animated,
        }
    }
}

#[cfg(test)]
#[path = "images_tests.rs"]
mod tests;
