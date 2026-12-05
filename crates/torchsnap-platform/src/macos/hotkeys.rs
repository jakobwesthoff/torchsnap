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
        result.unwrap_or_else(|error| refuse_all(bindings, error))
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

/// The refusal of every key when the manager did not start. One failure
/// is the reason for all of them, and an error holds its cause once, so
/// the keys share the cause of `error`: the OS's reason, without a second
/// `Hotkeys::replace failed` around it.
fn refuse_all(
    bindings: Vec<HotkeyBinding>,
    error: PlatformError,
) -> BTreeMap<String, PlatformError> {
    let shared = Arc::new(SharedCause(error.into_cause()));
    bindings
        .into_iter()
        .map(|binding| {
            (
                binding.key,
                PlatformError::failed("Hotkeys::replace", Arc::clone(&shared)),
            )
        })
        .collect()
}

/// A cause that several errors hold. A `Box<dyn Error>` is not `Clone`, so
/// the keys share it behind an `Arc`. `Display` and `source` forward to
/// it, which keeps this wrapper out of the chain.
#[derive(Debug)]
struct SharedCause(crate::Cause);

impl std::fmt::Display for SharedCause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for SharedCause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.source()
    }
}

/// Parses an accelerator in the host's syntax (`CmdOrCtrl+Shift+Space`).
pub fn parse_accelerator(text: &str) -> Option<HotKey> {
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error_summary::chain;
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

    fn binding(key: &str) -> HotkeyBinding {
        HotkeyBinding {
            key: key.to_string(),
            accelerator: HotKey::new(Some(Modifiers::SUPER), Code::Space),
        }
    }

    #[test]
    fn a_manager_that_did_not_start_refuses_every_key_with_the_reason_once() {
        let error = PlatformError::failed(
            "Hotkeys::replace",
            std::io::Error::other("no event handler installed"),
        );

        let refused = refuse_all(vec![binding("launcher"), binding("gadget")], error);

        assert_eq!(refused.len(), 2);
        for (key, error) in &refused {
            assert_eq!(
                chain(error),
                "Hotkeys::replace failed: no event handler installed",
                "{key}"
            );
        }
    }
}
