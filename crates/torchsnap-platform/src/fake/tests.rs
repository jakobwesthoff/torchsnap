// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use super::*;
use crate::RawWindowHandle;

#[test]
fn calls_are_recorded_in_order_with_their_arguments() {
    let fake = Fake::new();
    let platform = fake.platform();
    platform
        .opener
        .open_url("https://example.com", &crate::OpenLimit::none())
        .expect("fake opens");
    platform
        .opener
        .reveal_path(Path::new("/tmp/a"), &crate::OpenLimit::none())
        .expect("fake reveals");
    assert_eq!(
        fake.calls(),
        [
            "Opener::open_url https://example.com",
            "Opener::reveal_path /tmp/a"
        ]
    );
}

#[test]
fn a_failing_operation_is_recorded_and_returns_its_error() {
    let fake = Fake::new();
    fake.fail("LoginItem::set_enabled");
    let result = fake.platform().login_item.set_enabled(true);
    assert!(matches!(
        result,
        Err(PlatformError::Failed {
            operation: "LoginItem::set_enabled",
            ..
        })
    ));
    assert!(!fake.state().login_enabled);
    assert_eq!(fake.calls(), ["LoginItem::set_enabled true"]);
}

#[test]
fn the_new_window_calls_are_recorded_and_the_cursor_display_follows_the_cursor() {
    let fake = Fake::new();
    let window = fake.main_thread().window;
    let handle = RawWindowHandle::AppKit(raw_window_handle::AppKitWindowHandle::new(
        std::ptr::NonNull::dangling(),
    ));
    window
        .set_collection_behavior(handle)
        .expect("fake accepts");
    window
        .set_close_enabled(handle, false)
        .expect("fake accepts");
    window.deactivate_app();
    assert_eq!(
        fake.calls(),
        [
            "NativeWindow::set_collection_behavior",
            "NativeWindow::set_close_enabled false",
            "NativeWindow::deactivate_app"
        ]
    );
    assert_eq!(window.cursor_display().map(|s| s.display_id), Some(1));
    fake.state().cursor = (-10.0, -10.0);
    assert_eq!(window.cursor_display(), None);
}

#[test]
fn unhiding_is_recorded_and_the_active_state_follows_the_test() {
    let fake = Fake::new();
    let window = fake.main_thread().window;

    window.unhide_app();
    assert_eq!(fake.calls(), ["NativeWindow::unhide_app"]);

    assert!(!window.app_is_active());
    fake.state().app_active = true;
    assert!(window.app_is_active());
}

#[test]
fn the_activation_policy_switches_are_recorded() {
    let fake = Fake::new();
    let window = fake.main_thread().window;
    window.set_regular_activation(true);
    window.set_regular_activation(false);
    assert_eq!(
        fake.calls(),
        [
            "NativeWindow::set_regular_activation true",
            "NativeWindow::set_regular_activation false"
        ]
    );
}

fn some_handle() -> RawWindowHandle {
    RawWindowHandle::AppKit(raw_window_handle::AppKitWindowHandle::new(
        std::ptr::NonNull::dangling(),
    ))
}

#[test]
fn prepare_panel_set_frame_and_show_are_recorded_with_the_frame() {
    let fake = Fake::new();
    let window = fake.main_thread().window;
    let frame = Rect::new(10.0, 20.0, 300.0, 200.0);
    window.prepare_panel(some_handle()).expect("fake accepts");
    window
        .set_frame(some_handle(), frame)
        .expect("fake accepts");
    window
        .show_without_activation(some_handle())
        .expect("fake accepts");
    assert_eq!(
        fake.calls(),
        [
            "NativeWindow::prepare_panel".to_owned(),
            format!("NativeWindow::set_frame {frame:?}"),
            "NativeWindow::show_without_activation".to_owned(),
        ]
    );
}

#[test]
fn screens_cursor_and_scale_follow_the_state_the_test_sets() {
    let fake = Fake::new();
    let window = fake.main_thread().window;
    assert_eq!(window.screens(), fake.state().screens);
    assert_eq!(window.cursor(), (720.0, 450.0));
    assert_eq!(window.main_screen_scale(), 2.0);

    fake.state().cursor = (5.0, 6.0);
    fake.state().scale = 1.0;
    fake.state().screens.clear();
    assert_eq!(window.cursor(), (5.0, 6.0));
    assert_eq!(window.main_screen_scale(), 1.0);
    assert!(window.screens().is_empty());
    assert!(
        fake.calls().is_empty(),
        "reading the display state is not a recorded call"
    );
}

#[test]
fn every_fallible_window_call_fails_when_set_to_fail_and_is_still_recorded() {
    let fake = Fake::new();
    let window = fake.main_thread().window;
    let frame = Rect::new(0.0, 0.0, 1.0, 1.0);
    for operation in [
        "NativeWindow::prepare_panel",
        "NativeWindow::set_frame",
        "NativeWindow::show_without_activation",
        "NativeWindow::set_collection_behavior",
        "NativeWindow::set_close_enabled",
    ] {
        fake.fail(operation);
    }
    let results = [
        ("prepare_panel", window.prepare_panel(some_handle())),
        ("set_frame", window.set_frame(some_handle(), frame)),
        (
            "show_without_activation",
            window.show_without_activation(some_handle()),
        ),
        (
            "set_collection_behavior",
            window.set_collection_behavior(some_handle()),
        ),
        (
            "set_close_enabled",
            window.set_close_enabled(some_handle(), true),
        ),
    ];
    for (name, result) in results {
        assert!(
            matches!(
                &result,
                Err(PlatformError::Failed { operation, .. })
                    if *operation == format!("NativeWindow::{name}")
            ),
            "{name} fails with its own operation name, got {result:?}"
        );
    }
    assert_eq!(fake.calls().len(), 5, "a failed call is still logged");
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
fn hotkeys_keep_the_accepted_bindings_and_report_refused_ones() {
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
    assert_eq!(fake.state().hotkeys, vec![hotkey_binding("gadget.a", 'A')]);
}

#[test]
fn a_replace_while_paused_is_live_and_judged_only_after_the_resume() {
    let fake = Fake::new();
    fake.state()
        .refused_hotkeys
        .insert("gadget.b".into(), "taken".into());
    let hotkeys = fake.main_thread().hotkeys;
    hotkeys.pause().expect("fake pauses");

    let refused = hotkeys.replace(vec![
        hotkey_binding("gadget.a", 'A'),
        hotkey_binding("gadget.b", 'B'),
    ]);

    assert!(refused.is_empty(), "the OS is not asked while paused");
    assert!(fake.state().live_hotkeys().is_empty());

    let resumed = hotkeys.resume().expect("fake resumes");

    assert_eq!(resumed.refused.keys().collect::<Vec<_>>(), ["gadget.b"]);
    assert!(matches!(
        resumed.refused["gadget.b"],
        PlatformError::Failed {
            operation: "Hotkeys::resume",
            ..
        }
    ));
    assert_eq!(
        fake.state().live_hotkeys(),
        [hotkey_binding("gadget.a", 'A')]
    );
    assert_eq!(fake.state().hotkeys_wanted.len(), 2);
}

#[test]
fn a_replace_while_paused_repeats_the_refusal_of_an_unchanged_binding() {
    let fake = Fake::new();
    fake.state()
        .refused_hotkeys
        .insert("gadget.b".into(), "taken".into());
    let hotkeys = fake.main_thread().hotkeys;
    hotkeys.replace(vec![hotkey_binding("gadget.b", 'B')]);
    hotkeys.pause().expect("fake pauses");

    let unchanged = hotkeys.replace(vec![hotkey_binding("gadget.b", 'B')]);
    let changed = hotkeys.replace(vec![hotkey_binding("gadget.b", 'C')]);

    assert_eq!(unchanged.keys().collect::<Vec<_>>(), ["gadget.b"]);
    assert!(changed.is_empty());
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
fn a_resume_without_a_pause_refuses_nothing() {
    let fake = Fake::new();
    fake.state()
        .refused_hotkeys
        .insert("gadget.b".into(), "taken".into());

    let resumed = fake.main_thread().hotkeys.resume().expect("fake resumes");

    assert!(resumed.refused.is_empty());
    assert!(resumed.recovered.is_empty());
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

#[test]
fn the_clipboard_offers_the_types_a_test_set() {
    let fake = Fake::new();
    fake.state()
        .clipboard_types
        .insert("org.example.marker".to_owned());
    let clipboard = fake.platform().clipboard;

    assert!(
        clipboard
            .has_type("org.example.marker")
            .expect("fake answers")
    );
    assert!(
        !clipboard
            .has_type("org.example.other")
            .expect("fake answers")
    );
    assert_eq!(
        fake.calls(),
        [
            "Clipboard::has_type org.example.marker",
            "Clipboard::has_type org.example.other"
        ]
    );
}

#[test]
fn an_application_is_found_by_its_bundle_identifier() {
    let fake = Fake::new();
    fake.state().applications.insert(
        "com.example.app".to_owned(),
        PathBuf::from("/Applications/App.app"),
    );
    let applications = fake.platform().applications;

    assert_eq!(
        applications
            .path_for_bundle_identifier("com.example.app")
            .expect("fake answers"),
        Some(PathBuf::from("/Applications/App.app"))
    );
    assert_eq!(
        applications
            .path_for_bundle_identifier("com.example.missing")
            .expect("fake answers"),
        None
    );
}

#[test]
fn a_script_answers_with_the_output_a_test_set_and_fails_without_one() {
    let fake = Fake::new();
    fake.state()
        .script_outputs
        .insert("return 1".to_owned(), "1".to_owned());
    let scripts = fake.platform().scripts;

    assert_eq!(scripts.run_apple_script("return 1").expect("set"), "1");
    assert!(matches!(
        scripts.run_apple_script("return 2"),
        Err(PlatformError::Failed {
            operation: "Scripts::run_apple_script",
            ..
        })
    ));
}

#[test]
fn the_unsupported_services_refuse_the_new_calls() {
    let platform = Platform::unsupported();

    assert!(matches!(
        platform.clipboard.has_type("x"),
        Err(PlatformError::Unsupported {
            operation: "Clipboard::has_type"
        })
    ));
    assert!(matches!(
        platform.applications.path_for_bundle_identifier("x"),
        Err(PlatformError::Unsupported {
            operation: "ApplicationLookup::path_for_bundle_identifier"
        })
    ));
    assert!(matches!(
        platform.scripts.run_apple_script("x"),
        Err(PlatformError::Unsupported {
            operation: "Scripts::run_apple_script"
        })
    ));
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
        main_thread.window.handle_of(&WindowWithoutHandle),
        Some(RawWindowHandle::AppKit(_))
    ));
    assert!(
        crate::NativeWindow::handle_of(&crate::unsupported::Unsupported, &WindowWithoutHandle)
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
    assert_eq!(fake.main_thread().window.handle_of(&window), Some(handle));
    assert_eq!(
        crate::NativeWindow::handle_of(&crate::unsupported::Unsupported, &window),
        Some(handle)
    );
}
