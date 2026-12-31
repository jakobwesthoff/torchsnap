// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which uniform type identifier of the macOS pasteboard holds the picture
//! of a copy, and which format it stands for. Nothing here asks the system.

use crate::{ImageFormat, MAX_TYPE_NAME_BYTES};

const PNG: &str = "public.png";
const WEBP: &str = "org.webmproject.webp";
const JPEG: &str = "public.jpeg";
const GIF: &str = "com.compuserve.gif";
const TIFF: &str = "public.tiff";
const BMP: &str = "com.microsoft.bmp";

/// The types with a format of their own, the one to read first.
const NAMED: [&str; 6] = [PNG, WEBP, JPEG, GIF, TIFF, BMP];

/// Finder's icon of a file.
const ICON: &str = "com.apple.icns";

/// The type the picture of a copy is read in. `own` holds the picture types
/// the writing app itself put on the pasteboard, in its order. With files in
/// the copy an icon is left out, as it shows the file and nobody copied it.
pub(crate) fn picture_type(own: &[String], files_copied: bool) -> Option<&str> {
    let offered = || {
        own.iter()
            .map(String::as_str)
            .filter(move |&name| !(files_copied && name == ICON))
    };
    NAMED
        .iter()
        .find_map(|&wanted| offered().find(|&name| name == wanted))
        // A gadget gets the name of another type, so the API's bound holds.
        .or_else(|| offered().find(|name| name.len() <= MAX_TYPE_NAME_BYTES))
}

pub(crate) fn format_of(type_name: &str) -> ImageFormat {
    match type_name {
        PNG => ImageFormat::Png,
        WEBP => ImageFormat::Webp,
        JPEG => ImageFormat::Jpeg,
        GIF => ImageFormat::Gif,
        TIFF => ImageFormat::Tiff,
        BMP => ImageFormat::Bmp,
        other => ImageFormat::Other(other.to_owned()),
    }
}

/// The type a picture of `format` goes onto the pasteboard as. The name of
/// another format is as its writer gave it, unchecked.
pub(crate) fn type_of(format: &ImageFormat) -> &str {
    match format {
        ImageFormat::Png => PNG,
        ImageFormat::Webp => WEBP,
        ImageFormat::Jpeg => JPEG,
        ImageFormat::Gif => GIF,
        ImageFormat::Tiff => TIFF,
        ImageFormat::Bmp => BMP,
        ImageFormat::Other(name) => name,
    }
}

#[cfg(test)]
#[path = "macos_picture_types_tests.rs"]
mod tests;
