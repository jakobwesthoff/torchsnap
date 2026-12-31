// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pictures, as the host and the SDK name them.

use std::fmt;

/// The format of a picture's bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Gif,
    Tiff,
    Bmp,
    /// A format Torchsnap has no name for, as the clipboard of the system
    /// names it, such as `image/heic` on Linux or `public.heic` on macOS.
    Other(String),
}

/// The width and height of a picture in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
}

/// What a picture's file says about it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ImageInfo {
    pub format: ImageFormat,
    /// As the picture is shown, after the turn its camera noted.
    pub size: ImageSize,
    /// The format stores transparency for this picture. Its pixels may
    /// still all be opaque.
    pub has_alpha: bool,
    /// Bits of each colour channel, 8 for most pictures.
    pub bits_per_channel: u8,
    /// More than one frame. A transformation takes the first.
    pub animated: bool,
}

impl ImageInfo {
    pub fn new(
        format: ImageFormat,
        size: ImageSize,
        has_alpha: bool,
        bits_per_channel: u8,
        animated: bool,
    ) -> Self {
        Self {
            format,
            size,
            has_alpha,
            bits_per_channel,
            animated,
        }
    }
}

/// A colour without transparency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

/// How a picture is written as a JPEG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JpegOptions {
    /// 1 to 100.
    pub quality: u8,
    /// Shows where the source is transparent.
    pub background: Rgb,
}

/// The format a transformation writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    Png,
    Tiff,
    WebpLossless,
    /// With a quality from 1 to 100. Keeps transparency.
    WebpLossy(u8),
    Jpeg(JpegOptions),
}

/// Why the host does not start a transformation with these arguments,
/// whatever the picture holds. The text is what the gadget reads.
pub fn check_transform(
    output: OutputFormat,
    fit_within: Option<ImageSize>,
) -> Result<(), &'static str> {
    let quality = match output {
        OutputFormat::WebpLossy(quality) => Some(quality),
        OutputFormat::Jpeg(options) => Some(options.quality),
        OutputFormat::Png | OutputFormat::Tiff | OutputFormat::WebpLossless => None,
    };
    if quality.is_some_and(|quality| !(1..=100).contains(&quality)) {
        return Err("the quality must be 1 to 100");
    }
    if fit_within.is_some_and(|bounds| bounds.width == 0 || bounds.height == 0) {
        return Err("a side of fit-within must not be 0");
    }
    Ok(())
}

/// Why a picture could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// The bytes are no picture of a format Torchsnap reads.
    UnsupportedFormat,
    TooLarge,
    Other(String),
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat => f.write_str("the format of the picture is not supported"),
            Self::TooLarge => f.write_str("the picture is too large"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for ImageError {}

#[cfg(test)]
#[path = "images_tests.rs"]
mod tests;
