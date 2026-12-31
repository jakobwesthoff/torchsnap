// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::{HotKey, HotkeyBinding, RawWindowHandle, Screens as _};

#[test]
fn the_cursor_display_is_the_screen_under_the_cursor_and_none_off_every_screen() {
    let fake = Fake::new();
    let screens = fake.main_thread().screens;
    assert_eq!(screens.cursor_display().map(|s| s.display_id), Some(1));

    fake.state().cursor = (-10.0, -10.0);
    assert_eq!(screens.cursor_display(), None);
}

/// A 1512x982 laptop screen with a 33 pt menu bar, and an external
/// 2560x1440 screen to its right whose bottom edges line up.
fn two_screens() -> Fake {
    let fake = Fake::new();
    fake.state().screens = vec![
        Screen {
            frame: Rect::new(0.0, 0.0, 1512.0, 982.0),
            work_area: Rect::new(0.0, 0.0, 1512.0, 949.0),
            scale: 2.0,
            display_id: 1,
        },
        Screen {
            frame: Rect::new(1512.0, 0.0, 2560.0, 1440.0),
            work_area: Rect::new(1512.0, 70.0, 2560.0, 1345.0),
            scale: 1.0,
            display_id: 2,
        },
    ];
    fake
}

fn cursor_display_or_primary_with_cursor(cursor: (f64, f64)) -> Option<u32> {
    let fake = two_screens();
    fake.state().cursor = cursor;
    fake.cursor_display_or_primary()
        .map(|screen| screen.display_id)
}

#[test]
fn the_screen_under_the_cursor_comes_first() {
    assert_eq!(
        cursor_display_or_primary_with_cursor((2000.0, 500.0)),
        Some(2)
    );
    assert_eq!(
        cursor_display_or_primary_with_cursor((100.0, 900.0)),
        Some(1)
    );
}

#[test]
fn the_border_between_screens_belongs_to_the_right_one() {
    assert_eq!(
        cursor_display_or_primary_with_cursor((1512.0, 10.0)),
        Some(2)
    );
}

#[test]
fn off_every_screen_the_primary_screen_takes_the_cursors_place() {
    assert_eq!(
        cursor_display_or_primary_with_cursor((-50.0, -50.0)),
        Some(1)
    );
    let fake = Fake::new();
    fake.state().screens.clear();
    assert_eq!(fake.cursor_display_or_primary(), None);
}

/// A binding whose accelerator differs per letter, so a repeated
/// combination is never the reason of a refusal.
fn hotkey_binding(key: &str, letter: char) -> HotkeyBinding {
    HotkeyBinding {
        key: key.into(),
        accelerator: format!("Alt+Key{letter}")
            .parse::<HotKey>()
            .expect("accelerator parses"),
    }
}

#[test]
fn a_scripted_refusal_reaches_the_caller() {
    let fake = Fake::new();
    fake.state()
        .refused_hotkeys
        .insert("gadget.b".into(), "taken".into());
    let refused = fake.main_thread().hotkeys.replace(vec![
        hotkey_binding("gadget.a", 'A'),
        hotkey_binding("gadget.b", 'B'),
    ]);
    assert_eq!(refused.keys().collect::<Vec<_>>(), ["gadget.b"]);
    let reason = &refused["gadget.b"];
    assert!(matches!(
        reason,
        PlatformError::Failed {
            operation: "Hotkeys::replace",
            ..
        }
    ));
    assert_eq!(
        std::error::Error::source(reason).map(ToString::to_string),
        Some("taken".to_owned())
    );
    assert_eq!(
        fake.state().live_hotkeys(),
        [hotkey_binding("gadget.a", 'A')]
    );
}

#[test]
fn a_resume_reports_a_key_that_was_refused_and_works_now() {
    let fake = Fake::new();
    fake.state()
        .refused_hotkeys
        .insert("gadget.b".into(), "taken".into());
    let hotkeys = fake.main_thread().hotkeys;
    hotkeys.replace(vec![hotkey_binding("gadget.b", 'B')]);
    hotkeys.pause().expect("fake pauses");
    fake.state().refused_hotkeys.clear();

    let resumed = hotkeys.resume().expect("fake resumes");

    assert!(resumed.refused.is_empty());
    assert_eq!(resumed.recovered, ["gadget.b"]);
}

#[test]
fn a_repeated_combination_is_refused_for_the_second_key() {
    let fake = Fake::new();
    let refused = fake.main_thread().hotkeys.replace(vec![
        hotkey_binding("gadget.a", 'A'),
        hotkey_binding("gadget.b", 'A'),
    ]);
    assert_eq!(refused.keys().collect::<Vec<_>>(), ["gadget.b"]);
}

#[test]
fn a_pause_that_fails_leaves_the_hotkeys_paused() {
    let fake = Fake::new();
    let hotkeys = fake.main_thread().hotkeys;
    hotkeys.replace(vec![hotkey_binding("gadget.a", 'A')]);
    fake.fail("Hotkeys::pause");
    hotkeys.pause().expect_err("set to fail");
    fake.state()
        .refused_hotkeys
        .insert("gadget.a".into(), "taken".into());

    // Only a resume that follows a pause asks the OS again.
    let resumed = hotkeys.resume().expect("fake resumes");

    assert_eq!(resumed.refused.keys().collect::<Vec<_>>(), ["gadget.a"]);
}

#[test]
fn tray_keeps_the_menu_and_relabels_and_hides_items() {
    let fake = Fake::new();
    let tray = fake.main_thread().tray;
    let item = |id: &str, label: &str| TrayMenuItem::Item {
        id: id.into(),
        label: label.into(),
        accelerator: Some("CmdOrCtrl+Q".into()),
    };
    tray.show(b"png", vec![item("quit", "Quit"), TrayMenuItem::Separator])
        .expect("fake shows");
    tray.set_label("quit", "Leave").expect("fake relabels");
    tray.set_visible("quit", false).expect("fake hides");
    assert_eq!(
        fake.state().tray_menu,
        vec![item("quit", "Leave"), TrayMenuItem::Separator]
    );
    assert!(fake.state().hidden_tray_items.contains("quit"));
    tray.set_visible("quit", true).expect("fake shows again");
    assert!(fake.state().hidden_tray_items.is_empty());
}

#[test]
fn tray_has_an_id_only_while_shown() {
    let fake = Fake::new();
    let tray = fake.main_thread().tray;
    assert_eq!(tray.id(), None);
    tray.show(b"png", Vec::new()).expect("fake shows");
    assert!(tray.id().is_some());
}

/// A window the way GPUI's test windows are: it has no AppKit handle.
struct WindowWithoutHandle;

impl raw_window_handle::HasWindowHandle for WindowWithoutHandle {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::Unavailable)
    }
}

#[test]
fn the_fake_hands_a_window_without_a_handle_a_stand_in_and_the_default_hands_it_none() {
    let fake = Fake::new();
    let main_thread = fake.main_thread();

    assert!(matches!(
        main_thread.overlay.handle_of(&WindowWithoutHandle),
        Some(RawWindowHandle::AppKit(_))
    ));
    assert!(matches!(
        main_thread.auxiliary_window.handle_of(&WindowWithoutHandle),
        Some(RawWindowHandle::AppKit(_))
    ));
    assert!(
        crate::OverlayWindow::handle_of(&crate::unsupported::Unsupported, &WindowWithoutHandle)
            .is_none(),
        "a platform that does not override the method asks the window"
    );
    assert!(
        crate::AuxiliaryWindow::handle_of(&crate::unsupported::Unsupported, &WindowWithoutHandle)
            .is_none(),
        "a platform that does not override the method asks the window"
    );
}

/// A window with an AppKit handle, as GPUI's own windows have.
struct WindowWithHandle(RawWindowHandle);

impl raw_window_handle::HasWindowHandle for WindowWithHandle {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        // SAFETY: the handle points at nothing that is ever read, and the
        // window outlives the borrow.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(self.0) })
    }
}

#[test]
fn a_window_with_a_handle_keeps_it_on_the_fake_and_on_the_default() {
    static NS_VIEW: u8 = 0;
    let view = std::ptr::NonNull::from(&NS_VIEW).cast();
    let handle = RawWindowHandle::AppKit(raw_window_handle::AppKitWindowHandle::new(view));
    let window = WindowWithHandle(handle);

    let fake = Fake::new();
    assert_eq!(fake.main_thread().overlay.handle_of(&window), Some(handle));
    assert_eq!(
        fake.main_thread().auxiliary_window.handle_of(&window),
        Some(handle)
    );
    assert_eq!(
        crate::OverlayWindow::handle_of(&crate::unsupported::Unsupported, &window),
        Some(handle)
    );
    assert_eq!(
        crate::AuxiliaryWindow::handle_of(&crate::unsupported::Unsupported, &window),
        Some(handle)
    );
}

#[test]
fn a_clipboard_watch_stopped_during_a_copy_is_not_called_again() {
    use crate::{ClipboardChange, WatchHandle};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let fake = Fake::new();
    let clipboard = fake.platform().clipboard;
    let second: Arc<Mutex<Option<WatchHandle>>> = Arc::default();
    let stops = Arc::clone(&second);
    // The first watch's callback stops the second one.
    let _first = clipboard
        .watch(Box::new(move |_| {
            drop(stops.lock().expect("not poisoned").take());
        }))
        .expect("the fake watches");
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let watch = clipboard
        .watch(Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
        }))
        .expect("the fake watches");
    *second.lock().expect("not poisoned") = Some(watch);

    fake.copy(ClipboardChange {
        contents: Vec::new(),
        origin: Default::default(),
    });

    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(fake.state().clipboard_watchers.len(), 1);
}
