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
/// reads SUPER and META as one modifier.
fn same_combination(a: HotKey, b: HotKey) -> bool {
    let command = Modifiers::SUPER | Modifiers::META;
    let modifiers = |hotkey: HotKey| {
        (
            hotkey.mods.contains(Modifiers::SHIFT),
            hotkey.mods.intersects(command),
            hotkey.mods.contains(Modifiers::ALT),
            hotkey.mods.contains(Modifiers::CONTROL),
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

    /// Replaces every registration at once. Returns the keys the OS
    /// refused. While paused the OS is not asked: a key whose combination
    /// the last judgement refused keeps its refusal, so the host does not
    /// show it as working. Any other key waits for `resume` to judge it.
    pub fn replace(&mut self, bindings: Vec<HotkeyBinding>) -> BTreeMap<String, PlatformError> {
        for error in self.unregister_live() {
            log::warn!("cannot unregister an old global shortcut: {error}");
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
                        log::debug!("cannot unregister a refused global shortcut: {unregister}");
                    }
                    refused.push(refuse(binding, Box::new(error)));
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
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use global_hotkey::hotkey::{Code, Modifiers};

    use super::*;
    use crate::error_summary::chain;

    /// Logs every call the ledger makes to the OS and answers like the
    /// `global-hotkey` manager: it refuses the combinations it was told
    /// another app owns, and it refuses a combination it holds already
    /// (`AlreadyRegistered`). A failed unregistration leaves the
    /// combination held. With `holds_refused` a refused registration
    /// leaves the combination held too, as the manager does for a media
    /// key whose event tap did not start.
    #[derive(Default)]
    struct Recorder {
        calls: RefCell<Vec<String>>,
        starts: Cell<usize>,
        live: RefCell<Vec<HotKey>>,
        refusing: RefCell<Vec<HotKey>>,
        failing_unregister: RefCell<Vec<HotKey>>,
        start_fails: Cell<bool>,
        holds_refused: Cell<bool>,
    }

    impl Recorder {
        fn log(&self, call: &str, hotkey: HotKey) {
            self.calls
                .borrow_mut()
                .push(format!("{call} {}", name(hotkey)));
        }

        fn refuse(&self, letter: char) {
            self.refusing.borrow_mut().push(accelerator(letter));
        }

        fn free(&self, letter: char) {
            self.refusing
                .borrow_mut()
                .retain(|hotkey| *hotkey != accelerator(letter));
        }

        fn fail_unregister(&self, letter: char) {
            self.failing_unregister
                .borrow_mut()
                .push(accelerator(letter));
        }
    }

    impl HotkeyRegistrar for Rc<Recorder> {
        fn start(&self) -> global_hotkey::Result<()> {
            self.starts.set(self.starts.get() + 1);
            if self.start_fails.get() {
                return Err(global_hotkey::Error::OsError(std::io::Error::other(
                    "no event handler installed",
                )));
            }
            Ok(())
        }
        fn register(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
            self.log("register", hotkey);
            if self.live.borrow().contains(&hotkey) {
                return Err(global_hotkey::Error::AlreadyRegistered(hotkey));
            }
            if self.refusing.borrow().contains(&hotkey) {
                if self.holds_refused.get() {
                    self.live.borrow_mut().push(hotkey);
                }
                return Err(global_hotkey::Error::FailedToRegister("taken".into()));
            }
            self.live.borrow_mut().push(hotkey);
            Ok(())
        }
        fn unregister(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
            self.log("unregister", hotkey);
            if self.failing_unregister.borrow().contains(&hotkey) {
                return Err(global_hotkey::Error::FailedToUnRegister(hotkey));
            }
            self.live.borrow_mut().retain(|live| *live != hotkey);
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
        ledger.resume();

        assert_eq!(
            calls(&recorder),
            ["register a", "unregister a", "register b"]
        );
    }

    #[test]
    fn resume_without_a_pause_does_nothing() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![binding("one", 'a')]);
        ledger.resume();

        assert_eq!(calls(&recorder), ["register a"]);
    }

    #[test]
    fn the_repeated_key_is_refused_with_its_own_reason() {
        let (mut ledger, _recorder) = ledger();

        let refused = ledger.replace(vec![binding("one", 'a'), binding("again", 'a')]);

        assert_eq!(refused.keys().collect::<Vec<_>>(), ["again"]);
        assert_eq!(
            chain(&refused["again"]),
            "Hotkeys::replace failed: the combination is repeated in this registration"
        );
    }

    #[test]
    fn a_pause_reports_the_shortcut_that_may_still_fire() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![binding("one", 'a')]);
        recorder.fail_unregister('a');

        let error = ledger.pause().expect_err("the unregistration failed");

        let text = chain(&error);
        assert!(
            text.starts_with("Hotkeys::pause failed: Failed to unregister hotkey"),
            "{text}"
        );
        assert!(
            text.ends_with("; the shortcut may still fire during the recording"),
            "{text}"
        );
    }

    #[test]
    fn a_manager_that_cannot_start_refuses_every_key_on_replace_with_one_reason() {
        let (mut ledger, recorder) = ledger();
        recorder.start_fails.set(true);

        let refused = ledger.replace(vec![binding("one", 'a'), binding("two", 'b')]);

        assert_eq!(refused.keys().collect::<Vec<_>>(), ["one", "two"]);
        for (key, error) in &refused {
            assert_eq!(
                chain(error),
                "Hotkeys::replace failed: no event handler installed",
                "{key}"
            );
        }
        assert!(calls(&recorder).is_empty());
    }

    #[test]
    fn a_manager_that_cannot_start_refuses_every_key_on_resume_and_keeps_them() {
        let (mut ledger, recorder) = ledger();
        recorder.start_fails.set(true);
        ledger.pause().expect("pause succeeds");
        ledger.replace(vec![binding("one", 'a')]);

        let refused = ledger.resume().refused;

        assert_eq!(
            chain(&refused["one"]),
            "Hotkeys::resume failed: no event handler installed"
        );
        assert!(calls(&recorder).is_empty());
        recorder.start_fails.set(false);
        ledger.pause().expect("pause succeeds");
        assert!(ledger.resume().refused.is_empty());
        assert_eq!(calls(&recorder), ["register a"]);
    }

    #[test]
    fn nothing_is_live_while_paused() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![binding("one", 'a')]);
        ledger.pause().expect("pause succeeds");
        ledger.replace(vec![binding("two", 'b')]);

        assert!(recorder.live.borrow().is_empty());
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
        ledger.resume();

        assert_eq!(calls(&recorder), ["register a", "unregister a"]);
    }

    #[test]
    fn resume_goes_on_after_a_refused_binding() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');
        ledger.pause().expect("pause succeeds");
        ledger.replace(vec![
            binding("one", 'a'),
            binding("bad", 'b'),
            binding("two", 'c'),
        ]);
        ledger.resume();

        assert_eq!(
            calls(&recorder),
            ["register a", "register b", "unregister b", "register c"]
        );
    }

    #[test]
    fn resume_reports_the_refused_key_with_the_reason() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');
        ledger.pause().expect("pause succeeds");
        ledger.replace(vec![
            binding("one", 'a'),
            binding("bad", 'b'),
            binding("two", 'c'),
        ]);

        let refused = ledger.resume().refused;

        assert_eq!(refused.keys().collect::<Vec<_>>(), ["bad"]);
        assert_eq!(
            chain(&refused["bad"]),
            "Hotkeys::resume failed: Unable to register hotkey: taken"
        );
        assert_eq!(
            *recorder.live.borrow(),
            [accelerator('a'), accelerator('c')]
        );
    }

    #[test]
    fn a_binding_refused_on_resume_is_tried_again_by_the_next_resume() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');
        ledger.pause().expect("pause succeeds");
        ledger.replace(vec![binding("bad", 'b'), binding("two", 'c')]);
        ledger.resume();
        recorder.calls.borrow_mut().clear();
        ledger.pause().expect("pause succeeds");
        ledger.resume();

        assert_eq!(
            calls(&recorder),
            ["unregister c", "register b", "unregister b", "register c"]
        );
    }

    #[test]
    fn pause_unregisters_every_key_even_when_one_fails() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![
            binding("one", 'a'),
            binding("two", 'b'),
            binding("three", 'c'),
        ]);
        recorder.calls.borrow_mut().clear();
        recorder.fail_unregister('b');

        let paused = ledger.pause();

        assert_eq!(
            calls(&recorder),
            ["unregister a", "unregister b", "unregister c"]
        );
        assert!(paused.is_err(), "the failed unregister is reported");
    }

    #[test]
    fn replace_unregisters_every_old_key_even_when_one_fails() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![
            binding("one", 'a'),
            binding("two", 'b'),
            binding("three", 'c'),
        ]);
        recorder.calls.borrow_mut().clear();
        recorder.fail_unregister('b');

        ledger.replace(Vec::new());

        assert_eq!(
            calls(&recorder),
            ["unregister a", "unregister b", "unregister c"]
        );
    }

    #[test]
    fn nothing_starts_the_manager_when_there_is_nothing_to_register() {
        let (mut ledger, recorder) = ledger();
        ledger.pause().expect("pause succeeds");
        ledger.resume();

        assert_eq!(recorder.starts.get(), 0);
    }

    #[test]
    fn a_refused_register_is_followed_by_an_unregister_of_the_same_key() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');

        ledger.replace(vec![binding("bad", 'b')]);

        assert_eq!(calls(&recorder), ["register b", "unregister b"]);
    }

    #[test]
    fn a_repeated_accelerator_is_registered_once() {
        let (mut ledger, recorder) = ledger();

        ledger.replace(vec![binding("one", 'a'), binding("again", 'a')]);

        assert_eq!(calls(&recorder), ["register a"]);
    }

    #[test]
    fn a_key_refused_on_resume_registers_once_its_combination_is_free_again() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');
        let set = || {
            vec![
                binding("one", 'a'),
                binding("bad", 'b'),
                binding("two", 'c'),
            ]
        };
        ledger.pause().expect("pause succeeds");
        ledger.replace(set());
        assert_eq!(ledger.resume().refused.keys().collect::<Vec<_>>(), ["bad"]);

        // The host registers the shortcuts again after the refusal.
        let again = ledger.replace(set());
        assert_eq!(again.keys().collect::<Vec<_>>(), ["bad"]);

        recorder.free('b');
        ledger.pause().expect("pause succeeds");
        let refused = ledger.resume().refused;

        assert!(refused.is_empty(), "{:?}", refused.keys());
        assert_eq!(
            *recorder.live.borrow(),
            [accelerator('a'), accelerator('b'), accelerator('c')]
        );
    }

    #[test]
    fn a_replace_while_paused_repeats_the_refusals_of_unchanged_shortcuts() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');
        ledger.replace(vec![binding("one", 'a'), binding("bad", 'b')]);
        ledger.pause().expect("pause succeeds");

        let refused = ledger.replace(vec![
            binding("one", 'a'),
            binding("bad", 'b'),
            binding("new", 'c'),
        ]);

        assert_eq!(refused.keys().collect::<Vec<_>>(), ["bad"]);
        assert_eq!(
            chain(&refused["bad"]),
            "Hotkeys::replace failed: Unable to register hotkey: taken"
        );
    }

    #[test]
    fn a_replace_while_paused_leaves_a_changed_shortcut_to_the_resume() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');
        ledger.replace(vec![binding("bad", 'b')]);
        ledger.pause().expect("pause succeeds");

        let refused = ledger.replace(vec![binding("bad", 'c')]);

        assert!(refused.is_empty());
    }

    #[test]
    fn super_and_meta_are_one_combination() {
        let (mut ledger, recorder) = ledger();
        // `HotKey::new` turns META into SUPER, but the fields are public.
        let meta = HotKey {
            mods: Modifiers::META,
            key: Code::KeyA,
            id: 0,
        };

        let refused = ledger.replace(vec![
            binding("super", 'a'),
            HotkeyBinding {
                key: "meta".to_string(),
                accelerator: meta,
            },
        ]);

        assert_eq!(refused.keys().collect::<Vec<_>>(), ["meta"]);
        assert_eq!(calls(&recorder), ["register a"]);
    }

    #[test]
    fn a_pause_whose_unregistration_failed_is_followed_by_a_register_the_os_judges() {
        let (mut ledger, recorder) = ledger();
        ledger.replace(vec![binding("one", 'a')]);
        recorder.fail_unregister('a');
        ledger.pause().expect_err("the unregistration failed");

        let refused = ledger.resume().refused;

        // The OS still holds the combination, so the double refuses it
        // as it would refuse a second registration.
        assert_eq!(refused.keys().collect::<Vec<_>>(), ["one"]);
        assert_eq!(
            calls(&recorder),
            ["register a", "unregister a", "register a", "unregister a"]
        );
    }

    #[test]
    fn a_refused_key_the_manager_holds_can_register_later() {
        let (mut ledger, recorder) = ledger();
        recorder.holds_refused.set(true);
        recorder.refuse('b');
        let set = || vec![binding("bad", 'b')];
        assert_eq!(ledger.replace(set()).keys().collect::<Vec<_>>(), ["bad"]);

        recorder.free('b');
        let refused = ledger.replace(set());

        assert!(refused.is_empty(), "{:?}", refused.keys());
    }

    #[test]
    fn a_key_refused_before_and_registered_by_the_resume_is_reported_as_recovered() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');
        ledger.replace(vec![binding("one", 'a'), binding("bad", 'b')]);
        ledger.pause().expect("pause succeeds");
        recorder.free('b');

        let resumed = ledger.resume();

        assert!(resumed.refused.is_empty());
        assert_eq!(resumed.recovered, ["bad"]);
    }

    #[test]
    fn a_key_that_stays_refused_is_not_recovered() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');
        ledger.replace(vec![binding("bad", 'b')]);
        ledger.pause().expect("pause succeeds");

        let resumed = ledger.resume();

        assert_eq!(resumed.refused.keys().collect::<Vec<_>>(), ["bad"]);
        assert!(resumed.recovered.is_empty());
    }

    #[test]
    fn a_key_refused_before_and_dropped_while_paused_is_not_recovered() {
        let (mut ledger, recorder) = ledger();
        recorder.refuse('b');
        ledger.replace(vec![binding("bad", 'b')]);
        ledger.pause().expect("pause succeeds");
        ledger.replace(vec![binding("one", 'a')]);

        let resumed = ledger.resume();

        assert!(resumed.recovered.is_empty());
    }
}
