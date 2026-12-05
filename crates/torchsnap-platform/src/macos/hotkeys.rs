// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Global shortcuts over the `global-hotkey` crate. It registers Carbon
//! hotkeys, which work because GPUI runs the `NSApplication` event loop,
//! and its manager installs a Carbon event handler, which belongs on the
//! main thread.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::{HotKey, HotkeyBinding, HotkeyId, Hotkeys, PlatformError, PlatformResult};

pub struct MacHotkeys {
    /// Created on the first registration, so a process that registers
    /// nothing installs no Carbon handler.
    manager: RefCell<Option<GlobalHotKeyManager>>,
    registered: RefCell<Vec<HotKey>>,
    paused: Cell<bool>,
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
            manager: RefCell::new(None),
            registered: RefCell::new(Vec::new()),
            paused: Cell::new(false),
        }
    }

    fn with_manager<T>(
        &self,
        operation: &'static str,
        f: impl FnOnce(&GlobalHotKeyManager) -> T,
    ) -> PlatformResult<T> {
        let mut manager = self.manager.borrow_mut();
        if manager.is_none() {
            let created = GlobalHotKeyManager::new()
                .map_err(|error| PlatformError::failed(operation, error))?;
            *manager = Some(created);
        }
        let manager = manager
            .as_ref()
            .ok_or_else(|| PlatformError::failed(operation, "no hotkey manager"))?;
        Ok(f(manager))
    }
}

impl Hotkeys for MacHotkeys {
    /// Replaces every registration, as the Tauri host does. While paused
    /// the new set is only stored and registers on `resume`.
    fn replace(&self, bindings: Vec<HotkeyBinding>) -> BTreeMap<String, PlatformError> {
        let paused = self.paused.get();
        let result = self.with_manager("Hotkeys::replace", |manager| {
            let mut refused = BTreeMap::new();
            let mut registered = self.registered.borrow_mut();
            if !paused && let Err(error) = manager.unregister_all(&registered) {
                log::warn!("cannot unregister the old global shortcuts: {error}");
            }
            registered.clear();
            for binding in &bindings {
                if paused {
                    registered.push(binding.accelerator);
                    continue;
                }
                match manager.register(binding.accelerator) {
                    Ok(()) => registered.push(binding.accelerator),
                    Err(error) => {
                        refused.insert(
                            binding.key.clone(),
                            PlatformError::failed("Hotkeys::replace", error),
                        );
                    }
                }
            }
            refused
        });
        // One failure to start the manager is the reason for every key, and
        // an error holds its cause once, so the keys share it.
        result.unwrap_or_else(|error| {
            let shared = std::sync::Arc::new(error);
            bindings
                .into_iter()
                .map(|binding| {
                    (
                        binding.key,
                        PlatformError::failed("Hotkeys::replace", shared.clone()),
                    )
                })
                .collect()
        })
    }

    fn pause(&self) -> PlatformResult<()> {
        if self.paused.replace(true) {
            return Ok(());
        }
        self.with_manager("Hotkeys::pause", |manager| {
            manager.unregister_all(&self.registered.borrow())
        })?
        .map_err(|error| PlatformError::failed("Hotkeys::pause", error))
    }

    fn resume(&self) -> PlatformResult<()> {
        if !self.paused.replace(false) {
            return Ok(());
        }
        self.with_manager("Hotkeys::resume", |manager| {
            manager.register_all(&self.registered.borrow())
        })?
        .map_err(|error| PlatformError::failed("Hotkeys::resume", error))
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
