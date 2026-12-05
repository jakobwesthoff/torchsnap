// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shortcut recorder's key source over the platform services.

use std::rc::Rc;
use std::sync::Arc;
use torchsnap_core::error::Chain;

use torchsnap_platform::macos::key_capture::accelerator_name;
use torchsnap_platform::{Hotkeys, KeyCapture};
use torchsnap_ui::controls::shortcut_recorder::KeySource;

use crate::ports::shortcuts::ShortcutsPort;

/// Joins the two platform services a recording uses. A recording is
/// bracketed by `pause_hotkeys` and `resume_hotkeys`, so those also start and
/// stop the key capture. The shortcuts port is how a shortcut the OS refuses
/// when the recording ends reaches Settings: the host registers the
/// shortcuts again and shows the refusal.
pub struct PlatformKeySource {
    capture: Rc<dyn KeyCapture>,
    hotkeys: Rc<dyn Hotkeys>,
    shortcuts: Arc<dyn ShortcutsPort>,
}

impl PlatformKeySource {
    pub fn new(
        capture: Rc<dyn KeyCapture>,
        hotkeys: Rc<dyn Hotkeys>,
        shortcuts: Arc<dyn ShortcutsPort>,
    ) -> Self {
        Self {
            capture,
            hotkeys,
            shortcuts,
        }
    }
}

impl KeySource for PlatformKeySource {
    fn physical_code(&self) -> Option<u16> {
        self.capture.current_key().map(|key| key.0)
    }

    fn physical_name(&self) -> Option<&'static str> {
        self.capture.current_key().and_then(accelerator_name)
    }

    /// A failure is logged and the recording goes on: the recorder still
    /// works for every combination that no registered shortcut owns.
    fn pause_hotkeys(&self) {
        if let Err(error) = self.hotkeys.pause() {
            log::warn!(
                "cannot pause the global shortcuts while recording: {}",
                Chain(&error)
            );
        }
        if let Err(error) = self.capture.begin() {
            log::warn!(
                "cannot capture physical key codes while recording: {}",
                Chain(&error)
            );
        }
    }

    /// The shortcuts come back even if the capture was never started, so a
    /// recording never leaves the launcher shortcut dead.
    ///
    /// Settings does not read the refusals from here. Asking the host to
    /// register again makes its next round the one that reports them, and
    /// that round's refusals are what the rows show. The round also
    /// clears the row of a key an earlier round refused and this resume
    /// registered. The log lines below name the reason for the console.
    fn resume_hotkeys(&self) {
        self.capture.end();
        match self.hotkeys.resume() {
            Ok(resumed) if resumed.refused.is_empty() && resumed.recovered.is_empty() => {}
            Ok(resumed) => {
                for (key, error) in &resumed.refused {
                    log::warn!(
                        "cannot register the global shortcut {key} after recording: {}",
                        Chain(error)
                    );
                }
                self.shortcuts.reregister();
            }
            Err(error) => {
                log::warn!(
                    "cannot resume the global shortcuts after recording: {}",
                    Chain(&error)
                );
                self.shortcuts.reregister();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use torchsnap_platform::fake::Fake;
    use torchsnap_platform::{HotkeyBinding, KeyCode};

    use crate::test_support::shortcuts::FakeShortcuts;

    use super::*;

    fn source(fake: &Fake) -> PlatformKeySource {
        source_with(fake, FakeShortcuts::new([]))
    }

    fn source_with(fake: &Fake, shortcuts: Arc<FakeShortcuts>) -> PlatformKeySource {
        let platform = fake.main_thread();
        PlatformKeySource::new(platform.key_capture, platform.hotkeys, shortcuts)
    }

    fn binding(key: &str, accelerator: &str) -> HotkeyBinding {
        HotkeyBinding {
            key: key.into(),
            accelerator: accelerator.parse().expect("accelerator parses"),
        }
    }

    #[test]
    fn nothing_is_read_before_a_recording_starts() {
        let fake = Fake::new();
        fake.state().captured_key = Some(KeyCode(0x31));
        let source = source(&fake);
        assert_eq!(source.physical_code(), None);
        assert_eq!(source.physical_name(), None);
    }

    #[test]
    fn a_recording_reads_the_code_and_the_accelerator_name() {
        let fake = Fake::new();
        let source = source(&fake);
        source.pause_hotkeys();
        fake.state().captured_key = Some(KeyCode(0x31));
        assert_eq!(source.physical_code(), Some(0x31));
        assert_eq!(source.physical_name(), Some("Space"));
    }

    #[test]
    fn a_modifier_has_a_code_but_no_name() {
        let fake = Fake::new();
        let source = source(&fake);
        source.pause_hotkeys();
        fake.state().captured_key = Some(KeyCode(0x38));
        assert_eq!(source.physical_code(), Some(0x38));
        assert_eq!(source.physical_name(), None);
    }

    #[test]
    fn pausing_stops_the_hotkeys_and_starts_the_capture() {
        let fake = Fake::new();
        source(&fake).pause_hotkeys();
        assert_eq!(fake.calls(), ["Hotkeys::pause", "KeyCapture::begin"]);
        assert!(fake.state().hotkeys_paused);
        assert!(fake.state().capturing);
    }

    #[test]
    fn resuming_stops_the_capture_and_restores_the_hotkeys() {
        let fake = Fake::new();
        let source = source(&fake);
        source.pause_hotkeys();
        source.resume_hotkeys();
        assert!(!fake.state().hotkeys_paused);
        assert!(!fake.state().capturing);
        assert_eq!(
            fake.calls(),
            [
                "Hotkeys::pause",
                "KeyCapture::begin",
                "KeyCapture::end",
                "Hotkeys::resume"
            ]
        );
    }

    #[test]
    fn a_failing_pause_still_starts_the_capture() {
        let fake = Fake::new();
        fake.fail("Hotkeys::pause");
        source(&fake).pause_hotkeys();
        assert!(fake.state().capturing);
    }

    #[test]
    fn a_failing_capture_end_still_resumes_the_hotkeys() {
        let fake = Fake::new();
        fake.fail("KeyCapture::end");
        let source = source(&fake);
        source.pause_hotkeys();
        source.resume_hotkeys();
        assert!(!fake.state().hotkeys_paused);
    }

    #[test]
    fn a_failing_capture_begin_keeps_the_hotkeys_paused() {
        let fake = Fake::new();
        fake.fail("KeyCapture::begin");
        source(&fake).pause_hotkeys();
        assert!(fake.state().hotkeys_paused);
        assert_eq!(fake.state().captured_key, None);
    }

    #[test]
    fn a_shortcut_the_os_refuses_after_recording_asks_the_host_to_register_again() {
        let fake = Fake::new();
        fake.state()
            .refused_hotkeys
            .insert("gadget.bad".into(), "taken".into());
        let shortcuts = FakeShortcuts::new([]);
        let source = source_with(&fake, Arc::clone(&shortcuts));
        source.pause_hotkeys();
        fake.main_thread().hotkeys.replace(vec![
            binding("launcher", "Alt+KeyA"),
            binding("gadget.bad", "Alt+KeyB"),
        ]);

        source.resume_hotkeys();

        assert_eq!(shortcuts.reregisters(), 1);
        assert_eq!(
            fake.state().live_hotkeys(),
            [binding("launcher", "Alt+KeyA")]
        );
    }

    #[test]
    fn a_resume_without_a_refusal_leaves_the_host_alone() {
        let fake = Fake::new();
        let shortcuts = FakeShortcuts::new([]);
        let source = source_with(&fake, Arc::clone(&shortcuts));
        source.pause_hotkeys();
        fake.main_thread()
            .hotkeys
            .replace(vec![binding("launcher", "Alt+KeyA")]);

        source.resume_hotkeys();

        assert_eq!(shortcuts.reregisters(), 0);
    }

    #[test]
    fn a_failing_resume_asks_the_host_to_register_again() {
        let fake = Fake::new();
        fake.fail("Hotkeys::resume");
        let shortcuts = FakeShortcuts::new([]);
        let source = source_with(&fake, Arc::clone(&shortcuts));
        source.pause_hotkeys();

        source.resume_hotkeys();

        assert_eq!(shortcuts.reregisters(), 1);
    }

    #[test]
    fn a_refusal_the_recording_cleared_asks_the_host_to_register_again() {
        let fake = Fake::new();
        fake.state()
            .refused_hotkeys
            .insert("gadget.bad".into(), "taken".into());
        let hotkeys = fake.main_thread().hotkeys;
        hotkeys.replace(vec![binding("gadget.bad", "Alt+KeyB")]);
        let shortcuts = FakeShortcuts::new([]);
        let source = source_with(&fake, Arc::clone(&shortcuts));
        source.pause_hotkeys();
        // The other app let go of the combination during the recording.
        fake.state().refused_hotkeys.clear();

        source.resume_hotkeys();

        assert_eq!(shortcuts.reregisters(), 1);
        assert_eq!(
            fake.state().live_hotkeys(),
            [binding("gadget.bad", "Alt+KeyB")]
        );
    }
}
