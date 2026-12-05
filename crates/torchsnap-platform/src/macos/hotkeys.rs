// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Global shortcuts over the `global-hotkey` crate. It registers Carbon
//! hotkeys, which work because GPUI runs the `NSApplication` event loop,
//! and its manager installs a Carbon event handler, which belongs on the
//! main thread.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::hotkey_ledger::{HotkeyLedger, HotkeyRegistrar};
use crate::{HotKey, HotkeyBinding, HotkeyId, Hotkeys, PlatformError, PlatformResult};

pub struct MacHotkeys {
    ledger: RefCell<HotkeyLedger<LazyManager>>,
}

/// The `global-hotkey` manager, created on the first call that needs it,
/// so a process that registers nothing installs no Carbon handler.
struct LazyManager {
    manager: RefCell<Option<GlobalHotKeyManager>>,
}

impl LazyManager {
    fn with<T>(
        &self,
        f: impl FnOnce(&GlobalHotKeyManager) -> global_hotkey::Result<T>,
    ) -> global_hotkey::Result<T> {
        self.start()?;
        let manager = self.manager.borrow();
        f(manager.as_ref().expect("start created the manager"))
    }
}

impl HotkeyRegistrar for LazyManager {
    fn start(&self) -> global_hotkey::Result<()> {
        let mut manager = self.manager.borrow_mut();
        if manager.is_none() {
            *manager = Some(GlobalHotKeyManager::new()?);
        }
        Ok(())
    }

    fn register(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
        self.with(|manager| manager.register(hotkey))
    }

    fn unregister(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
        self.with(|manager| manager.unregister(hotkey))
    }
}

impl MacHotkeys {
    /// Routes every press to `on_press`. The crate's event handler is
    /// process-wide, so only one `MacHotkeys` may exist.
    pub fn new(on_press: Arc<dyn Fn(HotkeyId) + Send + Sync>) -> Self {
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                on_press(event.id);
            }
        }));
        Self {
            ledger: RefCell::new(HotkeyLedger::new(LazyManager {
                manager: RefCell::new(None),
            })),
        }
    }
}

impl Hotkeys for MacHotkeys {
    /// Replaces every registration at once. While paused
    /// the new set is only stored and registers on `resume`.
    fn replace(&self, bindings: Vec<HotkeyBinding>) -> BTreeMap<String, PlatformError> {
        self.ledger.borrow_mut().replace(bindings)
    }

    fn pause(&self) -> PlatformResult<()> {
        self.ledger.borrow_mut().pause()
    }

    fn resume(&self) -> PlatformResult<BTreeMap<String, PlatformError>> {
        Ok(self.ledger.borrow_mut().resume())
    }
}

/// Parses an accelerator in the host's syntax (`CmdOrCtrl+Shift+Space`).
pub fn parse_accelerator(text: &str) -> Option<HotKey> {
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use global_hotkey::hotkey::{Code, Modifiers};

    #[test]
    fn parses_the_hosts_accelerator_syntax() {
        let default = parse_accelerator("CmdOrCtrl+Shift+Space").expect("default parses");
        assert_eq!(
            default,
            HotKey::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Space)
        );
        let setting = parse_accelerator("CommandOrControl+Space").expect("setting parses");
        assert_eq!(setting, HotKey::new(Some(Modifiers::SUPER), Code::Space));
        assert!(parse_accelerator("Nonsense+++").is_none());
    }
}
