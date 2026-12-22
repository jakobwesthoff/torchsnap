// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The clipboard gadgets copy to on Linux, over GPUI's.
//!
//! A Wayland compositor takes a new clipboard content only from the
//! connection whose window has the focus, with the serial of the key or
//! button press behind it. GPUI owns that connection, so the text goes
//! through it, as the text fields' own copies do. On X11, GPUI's clipboard
//! serves the text from its own thread.

use gpui::ClipboardItem;
use torchsnap_platform::{Clipboard, PlatformError, PlatformResult};

use crate::bridge::main_thread::{BridgeError, MainThread};

/// Writes the clipboard from any thread by queueing the write for the GPUI
/// foreground.
pub struct GpuiClipboard {
    main_thread: MainThread,
}

impl GpuiClipboard {
    pub fn new(main_thread: MainThread) -> Self {
        Self { main_thread }
    }
}

impl Clipboard for GpuiClipboard {
    /// Returns once the write is queued, since a gadget's call must not wait
    /// for the foreground. The launcher closes only after that call has
    /// answered, so its window still has the focus when the write runs.
    /// GPUI reports no failure of the write itself, it only logs one.
    fn write_text(&self, text: &str) -> PlatformResult<()> {
        if self.main_thread.is_closing() {
            return Err(PlatformError::failed(
                "Clipboard::write_text",
                BridgeError::ShuttingDown,
            ));
        }
        let item = ClipboardItem::new_string(text.to_owned());
        self.main_thread.post(move |cx| cx.write_to_clipboard(item));
        Ok(())
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
