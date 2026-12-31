// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pictures, as the host and the SDK name them.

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
