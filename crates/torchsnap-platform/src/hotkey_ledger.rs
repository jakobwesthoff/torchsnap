// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which global shortcuts are registered and which wait for a recording to
//! end. The OS manager sits behind [`HotkeyRegistrar`], so this logic runs
//! in tests without registering a real system hotkey, and it compiles
//! where the `macos` module does not.

use std::collections::BTreeMap;
use std::sync::Arc;

use global_hotkey::hotkey::Modifiers;

use crate::{HotKey, HotkeyBinding, PlatformError, PlatformResult, Resumed};

/// The OS side of a registration. The error is the one of the
/// `global-hotkey` crate, which the macOS manager returns.
pub trait HotkeyRegistrar {
    /// Makes the manager ready. The first call installs the OS event
    /// handler; later calls do nothing.
    fn start(&self) -> global_hotkey::Result<()>;
    fn register(&self, hotkey: HotKey) -> global_hotkey::Result<()>;
    fn unregister(&self, hotkey: HotKey) -> global_hotkey::Result<()>;
}

/// What is registered and what should be. `wanted` is the set the host
/// asked for last, refused keys included, so every `resume` tries them
/// again. `live` is what the OS holds right now. While paused, `live` is
/// empty and a replacement set only lands in `wanted`. No combination is
/// in `live` twice, because the OS manager overwrites the reference of
/// the first registration and nothing can unregister it again.
#[derive(Debug)]
pub struct HotkeyLedger<R: HotkeyRegistrar> {
    registrar: R,
    wanted: Vec<HotkeyBinding>,
    live: Vec<HotKey>,
    /// The refusals of the last judgement: an unpaused `replace` or a
    /// `resume`.
    refused: Vec<Refusal>,
    paused: bool,
}

/// A key the OS refused, with the reason, so a `replace` while paused can
/// repeat it.
#[derive(Debug)]
struct Refusal {
    key: String,
    accelerator: HotKey,
    operation: &'static str,
    cause: Arc<SharedCause>,
}

impl Refusal {
    fn error(&self) -> PlatformError {
        PlatformError::failed(self.operation, Arc::clone(&self.cause))
    }
}

fn report(refusals: &[Refusal]) -> BTreeMap<String, PlatformError> {
    refusals
        .iter()
        .map(|refusal| (refusal.key.clone(), refusal.error()))
        .collect()
}

/// Whether the OS manager registers both as the same combination. It
/// reads the legacy SUPER modifier and META as one.
fn same_combination(a: HotKey, b: HotKey) -> bool {
    let modifiers = |hotkey: HotKey| {
        // `HotKey::new` writes SUPER as META; a value built field by field
        // may still carry it.
        let mods = HotKey::new(Some(hotkey.mods), hotkey.key).mods;
        (
            mods.contains(Modifiers::SHIFT),
            mods.contains(Modifiers::META),
            mods.contains(Modifiers::ALT),
            mods.contains(Modifiers::CONTROL),
        )
    };
    a.key == b.key && modifiers(a) == modifiers(b)
}

impl<R: HotkeyRegistrar> HotkeyLedger<R> {
    pub fn new(registrar: R) -> Self {
        Self {
            registrar,
            wanted: Vec::new(),
            live: Vec::new(),
            refused: Vec::new(),
            paused: false,
        }
    }

    /// The registrar, for one that is told what to refuse.
    pub(crate) fn registrar_mut(&mut self) -> &mut R {
        &mut self.registrar
    }

    /// The bindings the next judgement is about.
    pub(crate) fn wanted(&self) -> &[HotkeyBinding] {
        &self.wanted
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.paused
    }

    /// The bindings the OS holds now: the accepted ones, none while paused.
    pub(crate) fn live_bindings(&self) -> Vec<HotkeyBinding> {
        if self.paused {
            return Vec::new();
        }
        self.wanted
            .iter()
            .filter(|binding| {
                self.refused
                    .iter()
                    .all(|refusal| refusal.key != binding.key)
            })
            .cloned()
            .collect()
    }

    /// Replaces every registration at once. Returns the keys the OS
    /// refused. While paused the OS is not asked: a key whose combination
    /// the last judgement refused keeps its refusal, so the host does not
    /// show it as working. Any other key waits for `resume` to judge it.
    pub fn replace(&mut self, bindings: Vec<HotkeyBinding>) -> BTreeMap<String, PlatformError> {
        for error in self.unregister_live() {
            log::warn!(reason:% = error; "Could not unregister an old global shortcut: {error}");
        }
        if self.paused {
            self.refused.retain(|refusal| {
                bindings.iter().any(|binding| {
                    binding.key == refusal.key && binding.accelerator == refusal.accelerator
                })
            });
            self.wanted = bindings;
            return report(&self.refused);
        }
        self.refused = self.register(&bindings, "Hotkeys::replace");
        self.wanted = bindings;
        report(&self.refused)
    }

    /// Unregisters everything. Every key is tried even when one fails. A
    /// failure is reported after the last key: that shortcut stays
    /// registered with the OS and may fire during the recording. The
    /// ledger does not track it any more, so the `resume` registers it
    /// again and the OS decides whether that works.
    pub fn pause(&mut self) -> PlatformResult<()> {
        if std::mem::replace(&mut self.paused, true) {
            return Ok(());
        }
        match self.unregister_live().into_iter().next() {
            None => Ok(()),
            Some(error) => Err(PlatformError::failed(
                "Hotkeys::pause",
                StillRegistered(error),
            )),
        }
    }

    /// Registers the stored set one key at a time and returns the keys the
    /// OS refused. A refused key stays stored, so the next resume tries it
    /// again.
    pub fn resume(&mut self) -> Resumed {
        if !std::mem::replace(&mut self.paused, false) {
            return Resumed::default();
        }
        let before = std::mem::take(&mut self.refused);
        let wanted = self.wanted.clone();
        self.refused = self.register(&wanted, "Hotkeys::resume");
        let recovered = before
            .into_iter()
            .map(|refusal| refusal.key)
            .filter(|key| self.refused.iter().all(|refusal| refusal.key != *key))
            .collect();
        Resumed {
            refused: report(&self.refused),
            recovered,
        }
    }

    /// Unregisters every live key and empties `live`: a key whose
    /// unregistration failed is not tracked any more either, since the
    /// OS manager forgets a key before it asks the OS to drop it. Returns
    /// the failures.
    fn unregister_live(&mut self) -> Vec<global_hotkey::Error> {
        std::mem::take(&mut self.live)
            .into_iter()
            .filter_map(|hotkey| self.registrar.unregister(hotkey).err())
            .collect()
    }

    /// Registers `bindings` one at a time and returns the refusals. The
    /// manager starts once and only when there is something to register,
    /// so a process without shortcuts installs no OS handler.
    fn register(&mut self, bindings: &[HotkeyBinding], operation: &'static str) -> Vec<Refusal> {
        if bindings.is_empty() {
            return Vec::new();
        }
        let refuse = |binding: &HotkeyBinding, cause: crate::Cause| Refusal {
            key: binding.key.clone(),
            accelerator: binding.accelerator,
            operation,
            cause: Arc::new(SharedCause(cause)),
        };
        if let Err(error) = self.registrar.start() {
            // One failure is the reason for every key, and an error holds
            // its cause once, so the keys share it.
            let cause = Arc::new(SharedCause(Box::new(error)));
            return bindings
                .iter()
                .map(|binding| Refusal {
                    key: binding.key.clone(),
                    accelerator: binding.accelerator,
                    operation,
                    cause: Arc::clone(&cause),
                })
                .collect();
        }
        let mut refused = Vec::new();
        for binding in bindings {
            if self
                .live
                .iter()
                .any(|live| same_combination(*live, binding.accelerator))
            {
                refused.push(refuse(binding, Box::new(RepeatedInRegistration)));
                continue;
            }
            match self.registrar.register(binding.accelerator) {
                Ok(()) => self.live.push(binding.accelerator),
                Err(error) => {
                    // The manager can hold a key whose registration
                    // failed (a media key whose event tap did not start),
                    // and then refuses it as registered for good.
                    if let Err(unregister) = self.registrar.unregister(binding.accelerator) {
                        log::debug!(reason:% = unregister; "Could not unregister a refused global shortcut: {unregister}");
                    }
                    let cause: crate::Cause = match error {
                        // The crate's text holds the debug form of the
                        // shortcut, and Settings shows the cause to the user.
                        global_hotkey::Error::AlreadyRegistered(_) => Box::new(AlreadyHeld),
                        other => Box::new(other),
                    };
                    refused.push(refuse(binding, cause));
                }
            }
        }
        refused
    }
}

/// The failure of an unregistration during a pause.
#[derive(Debug, thiserror::Error)]
#[error("{0}; the shortcut may still fire during the recording")]
struct StillRegistered(global_hotkey::Error);

/// Why a key was not registered although the OS did not refuse it.
#[derive(Debug, thiserror::Error)]
#[error("the combination is repeated in this registration")]
struct RepeatedInRegistration;

/// The system answered that the combination is registered already.
#[derive(Debug, thiserror::Error)]
#[error("the shortcut is already registered")]
struct AlreadyHeld;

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

#[cfg(test)]
#[path = "hotkey_ledger_tests.rs"]
mod tests;
