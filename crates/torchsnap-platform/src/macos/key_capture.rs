// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The physical key of the event GPUI is dispatching. GPUI's `Keystroke`
//! carries the character a layout produces, so a recorder that must store
//! the key by position (Cmd+Shift+Space, the same physical key on every
//! layout) reads the virtual key code from AppKit instead.

use std::cell::Cell;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventType};

use crate::{KeyCapture, KeyCode, PlatformResult};

/// Reads `NSApplication.currentEvent` while a recording is active.
pub struct MacKeyCapture {
    mtm: MainThreadMarker,
    active: Cell<bool>,
}

impl MacKeyCapture {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self {
            mtm,
            active: Cell::new(false),
        }
    }
}

impl KeyCapture for MacKeyCapture {
    fn begin(&self) -> PlatformResult<()> {
        self.active.set(true);
        Ok(())
    }

    fn end(&self) {
        self.active.set(false);
    }

    /// AppKit runs GPUI's key callbacks synchronously from `sendEvent:`, so
    /// `currentEvent` is the event being dispatched inside them. Outside a
    /// callback it is whatever event came last, which is why the code is
    /// only meant to be read from within one.
    fn current_key(&self) -> Option<KeyCode> {
        if !self.active.get() {
            return None;
        }
        let event = NSApplication::sharedApplication(self.mtm).currentEvent()?;
        key_code_of(event.r#type(), || event.keyCode())
    }

    fn key_name(&self, code: KeyCode) -> Option<&'static str> {
        accelerator_name(code)
    }
}

/// The key code of a key event. `keyCode` raises an Objective-C exception on
/// any other kind of event, so the closure runs only for key events.
fn key_code_of(kind: NSEventType, key_code: impl FnOnce() -> u16) -> Option<KeyCode> {
    match kind {
        NSEventType::KeyDown | NSEventType::KeyUp => Some(KeyCode(key_code())),
        _ => None,
    }
}

/// The accelerator name of a macOS virtual key code, in the vocabulary of
/// `HotKey::from_str` with the `Key` and `Digit` prefixes dropped (`A`, `1`).
/// `None` for modifiers and for keys `HotKey::from_str` has no name for
/// (the ISO and JIS extra keys), which no global shortcut could register.
fn accelerator_name(code: KeyCode) -> Option<&'static str> {
    let name = match code.0 {
        0x00 => "A",
        0x0B => "B",
        0x08 => "C",
        0x02 => "D",
        0x0E => "E",
        0x03 => "F",
        0x05 => "G",
        0x04 => "H",
        0x22 => "I",
        0x26 => "J",
        0x28 => "K",
        0x25 => "L",
        0x2E => "M",
        0x2D => "N",
        0x1F => "O",
        0x23 => "P",
        0x0C => "Q",
        0x0F => "R",
        0x01 => "S",
        0x11 => "T",
        0x20 => "U",
        0x09 => "V",
        0x0D => "W",
        0x07 => "X",
        0x10 => "Y",
        0x06 => "Z",
        0x1D => "0",
        0x12 => "1",
        0x13 => "2",
        0x14 => "3",
        0x15 => "4",
        0x17 => "5",
        0x16 => "6",
        0x1A => "7",
        0x1C => "8",
        0x19 => "9",
        0x32 => "Backquote",
        0x1B => "Minus",
        0x18 => "Equal",
        0x21 => "BracketLeft",
        0x1E => "BracketRight",
        0x2A => "Backslash",
        0x29 => "Semicolon",
        0x27 => "Quote",
        0x2B => "Comma",
        0x2F => "Period",
        0x2C => "Slash",
        0x31 => "Space",
        0x24 => "Enter",
        0x30 => "Tab",
        0x33 => "Backspace",
        0x75 => "Delete",
        0x35 => "Escape",
        0x72 => "Insert",
        0x73 => "Home",
        0x77 => "End",
        0x74 => "PageUp",
        0x79 => "PageDown",
        0x7B => "ArrowLeft",
        0x7C => "ArrowRight",
        0x7D => "ArrowDown",
        0x7E => "ArrowUp",
        0x7A => "F1",
        0x78 => "F2",
        0x63 => "F3",
        0x76 => "F4",
        0x60 => "F5",
        0x61 => "F6",
        0x62 => "F7",
        0x64 => "F8",
        0x65 => "F9",
        0x6D => "F10",
        0x67 => "F11",
        0x6F => "F12",
        0x69 => "F13",
        0x6B => "F14",
        0x71 => "F15",
        0x6A => "F16",
        0x40 => "F17",
        0x4F => "F18",
        0x50 => "F19",
        0x5A => "F20",
        0x52 => "Numpad0",
        0x53 => "Numpad1",
        0x54 => "Numpad2",
        0x55 => "Numpad3",
        0x56 => "Numpad4",
        0x57 => "Numpad5",
        0x58 => "Numpad6",
        0x59 => "Numpad7",
        0x5B => "Numpad8",
        0x5C => "Numpad9",
        0x41 => "NumpadDecimal",
        0x43 => "NumpadMultiply",
        0x45 => "NumpadAdd",
        0x4E => "NumpadSubtract",
        0x4B => "NumpadDivide",
        0x4C => "NumpadEnter",
        0x51 => "NumpadEqual",
        0x47 => "NumLock",
        _ => return None,
    };
    Some(name)
}

#[cfg(test)]
#[path = "key_capture_tests.rs"]
mod tests;
