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
pub fn accelerator_name(code: KeyCode) -> Option<&'static str> {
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
mod tests {
    use std::cell::Cell;
    use std::str::FromStr;

    use global_hotkey::hotkey::HotKey;

    use super::*;

    /// Every row of the table: virtual key code, accelerator name. The
    /// codes are the `kVK_*` constants of `Carbon/HIToolbox/Events.h`.
    const ROWS: &[(u16, &str)] = &[
        (0x00, "A"),
        (0x0B, "B"),
        (0x08, "C"),
        (0x02, "D"),
        (0x0E, "E"),
        (0x03, "F"),
        (0x05, "G"),
        (0x04, "H"),
        (0x22, "I"),
        (0x26, "J"),
        (0x28, "K"),
        (0x25, "L"),
        (0x2E, "M"),
        (0x2D, "N"),
        (0x1F, "O"),
        (0x23, "P"),
        (0x0C, "Q"),
        (0x0F, "R"),
        (0x01, "S"),
        (0x11, "T"),
        (0x20, "U"),
        (0x09, "V"),
        (0x0D, "W"),
        (0x07, "X"),
        (0x10, "Y"),
        (0x06, "Z"),
        (0x1D, "0"),
        (0x12, "1"),
        (0x13, "2"),
        (0x14, "3"),
        (0x15, "4"),
        (0x17, "5"),
        (0x16, "6"),
        (0x1A, "7"),
        (0x1C, "8"),
        (0x19, "9"),
        (0x32, "Backquote"),
        (0x1B, "Minus"),
        (0x18, "Equal"),
        (0x21, "BracketLeft"),
        (0x1E, "BracketRight"),
        (0x2A, "Backslash"),
        (0x29, "Semicolon"),
        (0x27, "Quote"),
        (0x2B, "Comma"),
        (0x2F, "Period"),
        (0x2C, "Slash"),
        (0x31, "Space"),
        (0x24, "Enter"),
        (0x30, "Tab"),
        (0x33, "Backspace"),
        (0x75, "Delete"),
        (0x35, "Escape"),
        (0x72, "Insert"),
        (0x73, "Home"),
        (0x77, "End"),
        (0x74, "PageUp"),
        (0x79, "PageDown"),
        (0x7B, "ArrowLeft"),
        (0x7C, "ArrowRight"),
        (0x7D, "ArrowDown"),
        (0x7E, "ArrowUp"),
        (0x7A, "F1"),
        (0x78, "F2"),
        (0x63, "F3"),
        (0x76, "F4"),
        (0x60, "F5"),
        (0x61, "F6"),
        (0x62, "F7"),
        (0x64, "F8"),
        (0x65, "F9"),
        (0x6D, "F10"),
        (0x67, "F11"),
        (0x6F, "F12"),
        (0x69, "F13"),
        (0x6B, "F14"),
        (0x71, "F15"),
        (0x6A, "F16"),
        (0x40, "F17"),
        (0x4F, "F18"),
        (0x50, "F19"),
        (0x5A, "F20"),
        (0x52, "Numpad0"),
        (0x53, "Numpad1"),
        (0x54, "Numpad2"),
        (0x55, "Numpad3"),
        (0x56, "Numpad4"),
        (0x57, "Numpad5"),
        (0x58, "Numpad6"),
        (0x59, "Numpad7"),
        (0x5B, "Numpad8"),
        (0x5C, "Numpad9"),
        (0x41, "NumpadDecimal"),
        (0x43, "NumpadMultiply"),
        (0x45, "NumpadAdd"),
        (0x4E, "NumpadSubtract"),
        (0x4B, "NumpadDivide"),
        (0x4C, "NumpadEnter"),
        (0x51, "NumpadEqual"),
        (0x47, "NumLock"),
    ];

    /// The virtual key codes of the modifier keys. A modifier is never the
    /// key of a shortcut.
    const MODIFIERS: &[u16] = &[0x36, 0x37, 0x38, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E];

    #[test]
    fn every_row_maps_its_code_to_its_name() {
        for &(code, name) in ROWS {
            assert_eq!(
                accelerator_name(KeyCode(code)),
                Some(name),
                "code {code:#04x}"
            );
        }
    }

    #[test]
    fn letters_and_digits_drop_the_dom_prefixes() {
        assert_eq!(accelerator_name(KeyCode(0x00)), Some("A"));
        assert_eq!(accelerator_name(KeyCode(0x12)), Some("1"));
    }

    #[test]
    fn function_keys_f1_to_f20_are_present() {
        for n in 1..=20 {
            let name = format!("F{n}");
            assert!(
                ROWS.iter().any(|&(_, row)| row == name),
                "{name} has no row"
            );
        }
    }

    #[test]
    fn no_two_rows_share_a_code_or_a_name() {
        for (i, &(code, name)) in ROWS.iter().enumerate() {
            for &(other_code, other_name) in &ROWS[i + 1..] {
                assert_ne!(code, other_code, "{name} and {other_name}");
                assert_ne!(name, other_name, "{code:#04x} and {other_code:#04x}");
            }
        }
    }

    #[test]
    fn every_name_is_accepted_by_the_hotkey_parser() {
        let rejected: Vec<_> = ROWS
            .iter()
            .filter(|&&(_, name)| HotKey::from_str(&format!("Control+Alt+{name}")).is_err())
            .map(|&(_, name)| name)
            .collect();
        assert!(rejected.is_empty(), "the parser rejects {rejected:?}");
    }

    #[test]
    fn modifier_keys_have_no_name() {
        for &code in MODIFIERS {
            assert_eq!(accelerator_name(KeyCode(code)), None, "code {code:#04x}");
        }
    }

    #[test]
    fn keys_the_hotkey_parser_rejects_have_no_name() {
        // ISO section, JIS yen, JIS underscore and the JIS keypad comma.
        for code in [0x0A, 0x5D, 0x5E, 0x5F] {
            assert_eq!(accelerator_name(KeyCode(code)), None, "code {code:#04x}");
        }
    }

    #[test]
    fn unknown_codes_have_no_name() {
        assert_eq!(accelerator_name(KeyCode(0x34)), None);
        assert_eq!(accelerator_name(KeyCode(0xFFFF)), None);
    }

    #[test]
    fn key_down_and_key_up_report_the_code() {
        assert_eq!(key_code_of(NSEventType::KeyDown, || 49), Some(KeyCode(49)));
        assert_eq!(key_code_of(NSEventType::KeyUp, || 49), Some(KeyCode(49)));
    }

    #[test]
    fn other_events_never_read_the_code() {
        let read = Cell::new(false);
        for kind in [
            NSEventType::FlagsChanged,
            NSEventType::LeftMouseDown,
            NSEventType::MouseMoved,
            NSEventType::ScrollWheel,
        ] {
            let found = key_code_of(kind, || {
                read.set(true);
                0
            });
            assert_eq!(found, None);
        }
        assert!(!read.get(), "keyCode would raise on a non-key event");
    }
}
