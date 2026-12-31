// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The clipboard in core's types, over the service of
//! `torchsnap-platform`, which has types of its own. A conversion takes a
//! struct apart without `..`, so a new field fails to compile here until
//! it is handed on.

use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, ClipboardChange, ContentOrigin, ImageFormat, OnChange, WatchHandle, WriteMarks,
};
use torchsnap_platform as platform;

/// Watches the platform's clipboard and calls `on_change` with each change
/// in core's types.
pub(super) fn watch(
    clipboard: &dyn platform::Clipboard,
    mut on_change: OnChange,
) -> platform::PlatformResult<WatchHandle> {
    let watch = clipboard.watch(Box::new(move |change| on_change(core_change(change))))?;
    Ok(WatchHandle::new(move || drop(watch)))
}

/// Puts core's `contents` on the platform's clipboard as one copy, with
/// `marks` beside them.
pub(super) fn write(
    clipboard: &dyn platform::Clipboard,
    contents: Vec<ClipContent>,
    marks: &WriteMarks,
) -> platform::PlatformResult<()> {
    let contents = contents.into_iter().map(platform_content).collect();
    let &WriteMarks {
        own_write,
        concealed,
    } = marks;
    let marks = platform::WriteMarks {
        own_write,
        concealed,
    };
    clipboard.write(contents, &marks)
}

fn core_change(change: platform::ClipboardChange) -> ClipboardChange {
    let platform::ClipboardChange { contents, origin } = change;
    let platform::ContentOrigin {
        own_write,
        concealed,
        transient,
        auto_generated,
        source_app,
    } = origin;
    ClipboardChange {
        contents: contents.into_iter().map(core_content).collect(),
        origin: ContentOrigin {
            own_write,
            concealed,
            transient,
            auto_generated,
            source_app,
        },
    }
}

fn core_content(content: platform::ClipContent) -> ClipContent {
    match content {
        platform::ClipContent::Text(text) => ClipContent::Text(text),
        platform::ClipContent::Html(html) => ClipContent::Html(html),
        platform::ClipContent::Rtf(rtf) => ClipContent::Rtf(rtf),
        platform::ClipContent::Files(paths) => ClipContent::Files(paths),
        platform::ClipContent::Image { format, bytes } => ClipContent::Image {
            format: core_image_format(format),
            bytes,
        },
    }
}

fn platform_content(content: ClipContent) -> platform::ClipContent {
    match content {
        ClipContent::Text(text) => platform::ClipContent::Text(text),
        ClipContent::Html(html) => platform::ClipContent::Html(html),
        ClipContent::Rtf(rtf) => platform::ClipContent::Rtf(rtf),
        ClipContent::Files(paths) => platform::ClipContent::Files(paths),
        ClipContent::Image { format, bytes } => platform::ClipContent::Image {
            format: platform_image_format(format),
            bytes,
        },
    }
}

fn core_image_format(format: platform::ImageFormat) -> ImageFormat {
    match format {
        platform::ImageFormat::Png => ImageFormat::Png,
        platform::ImageFormat::Jpeg => ImageFormat::Jpeg,
        platform::ImageFormat::Webp => ImageFormat::Webp,
        platform::ImageFormat::Gif => ImageFormat::Gif,
        platform::ImageFormat::Tiff => ImageFormat::Tiff,
        platform::ImageFormat::Bmp => ImageFormat::Bmp,
        platform::ImageFormat::Other(name) => ImageFormat::Other(name),
    }
}

fn platform_image_format(format: ImageFormat) -> platform::ImageFormat {
    match format {
        ImageFormat::Png => platform::ImageFormat::Png,
        ImageFormat::Jpeg => platform::ImageFormat::Jpeg,
        ImageFormat::Webp => platform::ImageFormat::Webp,
        ImageFormat::Gif => platform::ImageFormat::Gif,
        ImageFormat::Tiff => platform::ImageFormat::Tiff,
        ImageFormat::Bmp => platform::ImageFormat::Bmp,
        ImageFormat::Other(name) => platform::ImageFormat::Other(name),
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
