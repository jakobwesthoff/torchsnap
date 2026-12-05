// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which global shortcuts are registered and which wait for a recording to
//! end. The OS manager sits behind [`HotkeyRegistrar`], so this logic runs
//! in tests without registering a real system hotkey, and it compiles
//! where the `macos` module does not.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::{HotKey, HotkeyBinding, PlatformError, PlatformResult};

/// The OS side of a registration. The error is the one of the
/// `global-hotkey` crate, which the macOS manager returns.
pub trait HotkeyRegistrar {
    /// Makes the manager ready. The first call installs the OS event
    /// handler; later calls do nothing.
    fn start(&self) -> global_hotkey::Result<()>;
    fn register(&self, hotkey: HotKey) -> global_hotkey::Result<()>;
    fn unregister(&self, hotkey: HotKey) -> global_hotkey::Result<()>;
}

/// The registrations and the paused flag. While paused, a replacement set
/// is only stored and registers when the recording ends.
pub struct HotkeyLedger<R: HotkeyRegistrar> {
    registrar: R,
    registered: Vec<HotKey>,
    paused: bool,
}

impl<R: HotkeyRegistrar> HotkeyLedger<R> {
    pub fn new(registrar: R) -> Self {
        Self {
            registrar,
            registered: Vec::new(),
            paused: false,
        }
    }

    /// Replaces every registration at once. Returns the keys the OS
    /// refused.
    pub fn replace(&mut self, bindings: Vec<HotkeyBinding>) -> BTreeMap<String, PlatformError> {
        if let Err(error) = self.registrar.start() {
            return refuse_all(bindings, PlatformError::failed("Hotkeys::replace", error));
        }
        let mut refused = BTreeMap::new();
        if !self.paused
            && let Err(error) = self.unregister_all()
        {
            log::warn!("cannot unregister the old global shortcuts: {error}");
        }
        self.registered.clear();
        for binding in &bindings {
            if self.paused {
                self.registered.push(binding.accelerator);
                continue;
            }
            match self.registrar.register(binding.accelerator) {
                Ok(()) => self.registered.push(binding.accelerator),
                Err(error) => {
                    refused.insert(
                        binding.key.clone(),
                        PlatformError::failed("Hotkeys::replace", error),
                    );
                }
            }
        }
        refused
    }

    pub fn pause(&mut self) -> PlatformResult<()> {
        if std::mem::replace(&mut self.paused, true) {
            return Ok(());
        }
        self.registrar
            .start()
            .map_err(|error| PlatformError::failed("Hotkeys::pause", error))?;
        self.unregister_all()
            .map_err(|error| PlatformError::failed("Hotkeys::pause", error))
    }

    pub fn resume(&mut self) -> PlatformResult<()> {
        if !std::mem::replace(&mut self.paused, false) {
            return Ok(());
        }
        self.registrar
            .start()
            .map_err(|error| PlatformError::failed("Hotkeys::resume", error))?;
        self.register_all()
            .map_err(|error| PlatformError::failed("Hotkeys::resume", error))
    }

    fn unregister_all(&self) -> global_hotkey::Result<()> {
        for hotkey in &self.registered {
            self.registrar.unregister(*hotkey)?;
        }
        Ok(())
    }

    fn register_all(&self) -> global_hotkey::Result<()> {
        for hotkey in &self.registered {
            self.registrar.register(*hotkey)?;
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use global_hotkey::hotkey::{Code, Modifiers};

    use super::*;
    use crate::error_summary::chain;

    /// Logs every call the ledger makes to the OS.
    #[derive(Default)]
    struct Recorder {
        calls: RefCell<Vec<String>>,
    }

    impl Recorder {
        fn log(&self, call: &str, hotkey: HotKey) {
            self.calls
                .borrow_mut()
                .push(format!("{call} {}", name(hotkey)));
        }
    }

    impl HotkeyRegistrar for Rc<Recorder> {
        fn start(&self) -> global_hotkey::Result<()> {
            Ok(())
        }
        fn register(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
            self.log("register", hotkey);
            Ok(())
        }
        fn unregister(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
            self.log("unregister", hotkey);
            Ok(())
        }
    }

    /// A distinct combination per letter, so the call log reads by key.
    fn accelerator(letter: char) -> HotKey {
        let code = match letter {
            'a' => Code::KeyA,
            'b' => Code::KeyB,
            'c' => Code::KeyC,
            other => panic!("no test key for {other}"),
        };
        HotKey::new(Some(Modifiers::SUPER), code)
    }

    fn name(hotkey: HotKey) -> char {
        ['a', 'b', 'c']
            .into_iter()
            .find(|letter| accelerator(*letter) == hotkey)
            .expect("only test keys are registered")
    }

    fn binding(key: &str, letter: char) -> HotkeyBinding {
        HotkeyBinding {
            key: key.to_string(),
            accelerator: accelerator(letter),
        }
    }

    fn ledger() -> (HotkeyLedger<Rc<Recorder>>, Rc<Recorder>) {
        let recorder = Rc::new(Recorder::default());
        (HotkeyLedger::new(Rc::clone(&recorder)), recorder)
    }

    fn calls(recorder: &Recorder) -> Vec<String> {
        recorder.calls.borrow().clone()
    }

    #[test]
    fn a_replace_while_paused_registers_nothing() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![binding("one", 'a')]);
        ledger.pause().expect("pause succeeds");
        ledger.replace(vec![binding("two", 'b')]);

        assert_eq!(calls(&recorder), ["register a", "unregister a"]);
    }

    #[test]
    fn resume_registers_the_set_stored_while_paused() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![binding("one", 'a')]);
        ledger.pause().expect("pause succeeds");
        ledger.replace(vec![binding("two", 'b')]);
        ledger.resume().expect("resume succeeds");

        assert_eq!(
            calls(&recorder),
            ["register a", "unregister a", "register b"]
        );
    }

    #[test]
    fn resume_without_a_pause_does_nothing() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![binding("one", 'a')]);
        ledger.resume().expect("resume succeeds");

        assert_eq!(calls(&recorder), ["register a"]);
    }

    #[test]
    fn pausing_twice_unregisters_once() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![binding("one", 'a')]);
        ledger.pause().expect("first pause succeeds");
        ledger.pause().expect("second pause succeeds");

        assert_eq!(calls(&recorder), ["register a", "unregister a"]);
    }

    #[test]
    fn an_empty_replace_while_paused_drops_what_was_registered() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![binding("one", 'a')]);
        ledger.pause().expect("pause succeeds");
        ledger.replace(Vec::new());
        ledger.resume().expect("resume succeeds");

        assert_eq!(calls(&recorder), ["register a", "unregister a"]);
    }

    #[test]
    fn a_manager_that_did_not_start_refuses_every_key_with_the_reason_once() {
        let error = PlatformError::failed(
            "Hotkeys::replace",
            std::io::Error::other("no event handler installed"),
        );

        let refused = refuse_all(
            vec![binding("launcher", 'a'), binding("gadget", 'b')],
            error,
        );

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
