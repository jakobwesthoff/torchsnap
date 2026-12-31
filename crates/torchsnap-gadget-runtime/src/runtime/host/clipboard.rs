// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard host import
//
// Thin bridge layer converting between WIT types and the
// native `ClipboardCap`. Read access is intentionally not
// exposed, see the `clipboard` interface doc in the WIT. Hearing of the
// user's copies is `clipboard_watch.rs`.
// =========================================================

use crate::bindings::torchsnap::host::clipboard as wit;
use crate::bindings::torchsnap::host::image_types as wit_images;
use torchsnap_base::blob::{BlobError, read_all};
use torchsnap_gadget_services::caps::ClipboardCapError;
use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, ClipFormat, ImageFormat, WriteMarks,
};
use torchsnap_gadget_ui::clipboard::{ContentError, check, check_list, decode_paths};

use super::super::GadgetState;

impl From<ClipboardCapError> for wit::ClipboardError {
    fn from(e: ClipboardCapError) -> Self {
        match e {
            ClipboardCapError::Denied(_) => Self::Denied(e.guest_message()),
            ClipboardCapError::Refused(_) | ClipboardCapError::BackendFailure(_) => {
                Self::Other(e.guest_message())
            }
        }
    }
}

impl From<wit::ClipFormat> for ClipFormat {
    fn from(format: wit::ClipFormat) -> Self {
        match format {
            wit::ClipFormat::Text => Self::Text,
            wit::ClipFormat::Files => Self::Files,
            wit::ClipFormat::Html => Self::Html,
            wit::ClipFormat::Rtf => Self::Rtf,
            wit::ClipFormat::Image(format) => Self::Image(format.into()),
        }
    }
}

impl From<wit_images::ImageFormat> for ImageFormat {
    fn from(format: wit_images::ImageFormat) -> Self {
        match format {
            wit_images::ImageFormat::Png => Self::Png,
            wit_images::ImageFormat::Jpeg => Self::Jpeg,
            wit_images::ImageFormat::Webp => Self::Webp,
            wit_images::ImageFormat::Gif => Self::Gif,
            wit_images::ImageFormat::Tiff => Self::Tiff,
            wit_images::ImageFormat::Bmp => Self::Bmp,
            wit_images::ImageFormat::Other(name) => Self::Other(name),
        }
    }
}

impl From<ImageFormat> for wit_images::ImageFormat {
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

impl From<wit::WriteMarks> for WriteMarks {
    fn from(marks: wit::WriteMarks) -> Self {
        Self {
            own_write: marks.own_write,
            concealed: marks.concealed,
        }
    }
}

impl wit::Host for GadgetState {
    fn write(
        &mut self,
        contents: Vec<wit::WriteItem>,
        marks: wit::WriteMarks,
    ) -> wasmtime::Result<Result<(), wit::ClipboardError>> {
        let written = match self.require_user_action() {
            Ok(()) => self
                .read_copy(&contents)?
                .and_then(|contents| self.caps().clipboard().write(contents, &marks.into())),
            Err(why) => Err(ClipboardCapError::Denied(why)),
        };
        Ok(self
            .logged("gadget.cap.clipboard", "write", written)
            .map_err(Into::into))
    }
}

impl GadgetState {
    /// The content of a write, read from its blobs. A list the clipboard
    /// does not take is refused by the sizes alone, before any read. The
    /// outer error ends the gadget's call.
    fn read_copy(
        &self,
        items: &[wit::WriteItem],
    ) -> wasmtime::Result<Result<Vec<ClipContent>, ClipboardCapError>> {
        let blobs = items
            .iter()
            .map(|item| {
                Ok((
                    ClipFormat::from(item.format.clone()),
                    self.blob(&item.content)?,
                ))
            })
            .collect::<wasmtime::Result<Vec<_>>>()?;
        let sizes: Vec<_> = blobs
            .iter()
            .map(|(format, blob)| (format.clone(), blob.size_bytes()))
            .collect();
        if let Err(error) = check_list(&sizes) {
            return Ok(Err(refused(&error)));
        }

        let bounds = self.call_bounds();
        let mut contents = Vec::with_capacity(blobs.len());
        for (format, blob) in blobs {
            let bytes = match read_all(&*blob, &bounds) {
                Ok(bytes) => bytes,
                // The call ran out of time or the gadget was turned off.
                Err(BlobError::Stopped) => return Err(wasmtime::Trap::Interrupt.into()),
                Err(error) => return Ok(Err(refused(&error))),
            };
            match content_of(format, bytes) {
                Ok(content) => contents.push(content),
                Err(error) => return Ok(Err(refused(&error))),
            }
        }
        Ok(Ok(contents))
    }
}

fn refused(why: &dyn std::fmt::Display) -> ClipboardCapError {
    ClipboardCapError::Refused(why.to_string())
}

/// Checks `bytes` against `format` and decodes them. The SDK's test fake runs
/// the same check item by item, so both name the same fault.
fn content_of(format: ClipFormat, bytes: Vec<u8>) -> Result<ClipContent, ContentError> {
    check(&format, &bytes)?;
    let text = |bytes| String::from_utf8(bytes).expect("a checked text is UTF-8");
    Ok(match format {
        ClipFormat::Text => ClipContent::Text(text(bytes)),
        ClipFormat::Html => ClipContent::Html(text(bytes)),
        ClipFormat::Rtf => ClipContent::Rtf(text(bytes)),
        ClipFormat::Files => {
            ClipContent::Files(decode_paths(&bytes)?.into_iter().map(Into::into).collect())
        }
        ClipFormat::Image(format) => ClipContent::Image { format, bytes },
    })
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
