// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

use crate::{Clipboard, PlatformError, PlatformResult};

pub struct MacClipboard;

impl Clipboard for MacClipboard {
    fn write_text(&self, text: &str) -> PlatformResult<()> {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        // SAFETY: `NSPasteboardTypeString` is an immutable AppKit constant.
        let string_type = unsafe { NSPasteboardTypeString };
        if pasteboard.setString_forType(&NSString::from_str(text), string_type) {
            Ok(())
        } else {
            Err(PlatformError::failed(
                "Clipboard::write_text",
                "the pasteboard refused the text",
            ))
        }
    }

    fn has_type(&self, type_name: &str) -> PlatformResult<bool> {
        // The clipboard watcher asks on every clipboard change, from a
        // background thread without a run loop to drain its autorelease pool.
        objc2::rc::autoreleasepool(|_| {
            let Some(types) = NSPasteboard::generalPasteboard().types() else {
                return Ok(false);
            };
            let target = NSString::from_str(type_name);
            Ok(types.iter().any(|offered| offered.isEqualToString(&target)))
        })
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
