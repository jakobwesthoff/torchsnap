// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
    assert_eq!(source.physical_key(), None);
}

#[test]
fn a_recording_reads_the_code_and_the_key_the_platform_names() {
    let fake = Fake::new();
    let source = source(&fake);
    source.pause_hotkeys();
    fake.state().captured_key = Some(KeyCode(0x31));
    fake.state().key_names.insert(KeyCode(0x31), "Space");
    assert_eq!(source.physical_code(), Some(0x31));
    assert_eq!(source.physical_key(), Some(PhysicalKey::Space));
}

#[test]
fn a_modifier_has_a_code_but_no_name() {
    let fake = Fake::new();
    let source = source(&fake);
    source.pause_hotkeys();
    fake.state().captured_key = Some(KeyCode(0x38));
    assert_eq!(source.physical_code(), Some(0x38));
    assert_eq!(source.physical_key(), None);
}

#[test]
fn a_name_no_physical_key_stands_for_is_no_key() {
    let fake = Fake::new();
    let source = source(&fake);
    source.pause_hotkeys();
    fake.state().captured_key = Some(KeyCode(0x90));
    fake.state().key_names.insert(KeyCode(0x90), "MediaPlay");
    assert_eq!(source.physical_code(), Some(0x90));
    assert_eq!(source.physical_key(), None);
}

#[test]
fn pausing_stops_the_hotkeys_and_starts_the_capture() {
    let fake = Fake::new();
    source(&fake).pause_hotkeys();
    assert_eq!(fake.calls(), ["Hotkeys::pause", "KeyCapture::begin"]);
    assert!(fake.state().hotkeys_paused());
    assert!(fake.state().capturing);
}

#[test]
fn resuming_stops_the_capture_and_restores_the_hotkeys() {
    let fake = Fake::new();
    let source = source(&fake);
    source.pause_hotkeys();
    source.resume_hotkeys();
    assert!(!fake.state().hotkeys_paused());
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
    assert!(!fake.state().hotkeys_paused());
}

#[test]
fn a_failing_capture_begin_keeps_the_hotkeys_paused() {
    let fake = Fake::new();
    fake.fail("KeyCapture::begin");
    source(&fake).pause_hotkeys();
    assert!(fake.state().hotkeys_paused());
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
