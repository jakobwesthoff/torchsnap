// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shortcut recorder's key source over the platform services.

use std::rc::Rc;
use torchsnap_core::error::Chain;

use torchsnap_platform::macos::key_capture::accelerator_name;
use torchsnap_platform::{Hotkeys, KeyCapture};
use torchsnap_ui::controls::shortcut_recorder::KeySource;

/// Joins the two platform services a recording uses. A recording is
/// bracketed by `pause_hotkeys` and `resume_hotkeys`, so those also start and
/// stop the key capture.
pub struct PlatformKeySource {
    capture: Rc<dyn KeyCapture>,
    hotkeys: Rc<dyn Hotkeys>,
}

impl PlatformKeySource {
    pub fn new(capture: Rc<dyn KeyCapture>, hotkeys: Rc<dyn Hotkeys>) -> Self {
        Self { capture, hotkeys }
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
    fn resume_hotkeys(&self) {
        self.capture.end();
        if let Err(error) = self.hotkeys.resume() {
            log::warn!(
                "cannot resume the global shortcuts after recording: {}",
                Chain(&error)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use torchsnap_platform::KeyCode;
    use torchsnap_platform::fake::Fake;

    use super::*;

    fn source(fake: &Fake) -> PlatformKeySource {
        let platform = fake.main_thread();
        PlatformKeySource::new(platform.key_capture, platform.hotkeys)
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
}
