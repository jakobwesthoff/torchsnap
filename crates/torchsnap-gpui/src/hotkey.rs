// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The global shortcut that toggles the launcher. GPUI has no hotkey API;
//! the `global-hotkey` crate registers a Carbon hotkey, which works because
//! GPUI runs the `NSApplication` event loop.
//!
//! The shortcut is read once at start from the `globalShortcut` setting.
//! TODO: re-register when the setting changes, as the Tauri build does.

use std::str::FromStr as _;

use futures::StreamExt as _;
use futures::channel::mpsc;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::App;

use crate::shell;

/// The host's default (`lib.rs`), in Tauri's accelerator syntax, which
/// `global-hotkey` parses as well.
pub const DEFAULT_SHORTCUT: &str = "CmdOrCtrl+Shift+Space";

pub fn parse_shortcut(text: &str) -> Option<HotKey> {
    HotKey::from_str(text).ok()
}

/// Registers the shortcut and toggles the launcher on each press. Must run
/// on the main thread inside GPUI's `run` closure; the manager lives in the
/// spawned task, since dropping it unregisters the hotkey.
pub fn register(shortcut: &str, cx: &mut App) -> Result<(), String> {
    let hotkey = parse_shortcut(shortcut)
        .ok_or_else(|| format!("cannot parse the shortcut {shortcut:?}"))?;
    let manager =
        GlobalHotKeyManager::new().map_err(|error| format!("no hotkey manager: {error}"))?;
    manager
        .register(hotkey)
        .map_err(|error| format!("cannot register {shortcut:?}: {error}"))?;

    // The handler runs wherever global-hotkey sends events from, so it only
    // forwards into a channel that a foreground task drains.
    let (sender, mut receiver) = mpsc::unbounded::<GlobalHotKeyEvent>();
    GlobalHotKeyEvent::set_event_handler(Some(move |event| {
        sender.unbounded_send(event).ok();
    }));

    let hotkey_id = hotkey.id();
    cx.spawn(async move |cx| {
        let _manager = manager;
        while let Some(event) = receiver.next().await {
            if event.id == hotkey_id && event.state == HotKeyState::Pressed {
                cx.update(shell::toggle);
            }
        }
    })
    .detach();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use global_hotkey::hotkey::{Code, Modifiers};

    #[test]
    fn parses_the_hosts_accelerator_syntax() {
        let default = parse_shortcut(DEFAULT_SHORTCUT).expect("default parses");
        assert_eq!(
            default,
            HotKey::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Space)
        );
        let setting = parse_shortcut("CommandOrControl+Space").expect("setting parses");
        assert_eq!(setting, HotKey::new(Some(Modifiers::SUPER), Code::Space));
        assert!(parse_shortcut("Nonsense+++").is_none());
    }
}
