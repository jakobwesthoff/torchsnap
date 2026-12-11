// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! File icons as Finder draws them (`NSWorkspace.iconForFile`), the way
//! the host gets app icons too.

use std::path::Path;

use objc2::AnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

use crate::{IconImage, Icons, PlatformError, PlatformResult};

pub struct MacIcons;

impl Icons for MacIcons {
    /// The representation AppKit picks for `size` x `size` pixels, as PNG.
    fn file_icon(&self, path: &Path, size: u32) -> PlatformResult<IconImage> {
        // Icon passes loop over every app and pane on a worker thread that
        // has no run loop to drain its autorelease pool. Without a pool per
        // icon, the images and bitmap objects AppKit autoreleases while
        // drawing all stay alive until the thread ends.
        objc2::rc::autoreleasepool(|_| Self::draw_png(path, size)).map(IconImage::Png)
    }
}

impl MacIcons {
    fn draw_png(path: &Path, size: u32) -> PlatformResult<Vec<u8>> {
        const OPERATION: &str = "Icons::file_icon";
        let workspace = NSWorkspace::sharedWorkspace();
        let image = workspace.iconForFile(&NSString::from_str(&path.to_string_lossy()));
        let side = f64::from(size);
        let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side));
        // SAFETY: `rect` outlives the call; no context or hints are passed.
        let cg_image = unsafe { image.CGImageForProposedRect_context_hints(&mut rect, None, None) }
            .ok_or_else(|| PlatformError::failed(OPERATION, "no image for the icon"))?;
        let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg_image);
        // SAFETY: an empty property dictionary is valid for PNG encoding.
        let data = unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }
        .ok_or_else(|| PlatformError::failed(OPERATION, "PNG encoding failed"))?;
        Ok(data.to_vec())
    }
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
