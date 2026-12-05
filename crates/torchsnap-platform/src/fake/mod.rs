// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A recording fake of every platform service, one file per trait. All
//! services share one [`Fake`]: a test scripts its answers through
//! [`Fake::state`] and reads what the app did from [`Fake::calls`].

mod alerts;
mod app_discovery;
mod appearance;
mod bundle;
mod clipboard;
mod hotkeys;
mod icons;
mod key_capture;
mod login_item;
mod opener;
mod resources;
mod settings_discovery;
mod single_instance;
mod system;
mod tray;
mod window;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Display;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::{
    Alert, DiscoveredApp, HotKey, HotkeyBinding, InstanceRole, KeyCode, MainThreadPlatform,
    Platform, PlatformError, PlatformResult, Rect, Screen, SettingsPane, TrayMenuItem,
};

/// Builds the error a failing fake method returns.
pub struct ErrorFactory(pub Box<dyn Fn() -> PlatformError + Send>);

impl std::fmt::Debug for ErrorFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ErrorFactory")
    }
}

/// The callback `SystemAppearance::watch_reduce_motion` registered.
pub struct ReduceMotionWatcher(pub Arc<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for ReduceMotionWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReduceMotionWatcher")
    }
}

/// What the fake answers, and what the app left in it.
#[derive(Debug)]
pub struct FakeState {
    /// Every recorded call as `Trait::method` plus its arguments, in order.
    pub calls: Vec<String>,
    /// Operations (`Trait::method`) that fail instead of succeeding.
    pub failing: BTreeSet<&'static str>,
    pub screens: Vec<Screen>,
    pub cursor: (f64, f64),
    pub scale: f64,
    /// What `NativeWindow::app_is_active` answers.
    pub app_active: bool,
    pub clipboard: Option<String>,
    pub login_enabled: bool,
    pub reduce_motion: bool,
    /// Called by `Fake::set_reduce_motion`.
    pub reduce_motion_watcher: Option<ReduceMotionWatcher>,
    pub resource_dir: Option<PathBuf>,
    pub instance_role: InstanceRole,
    pub bundle_path: Option<PathBuf>,
    /// Folders that are mount points of read-only volumes: a bundle below
    /// one of them is on a read-only volume.
    pub read_only_volumes: Vec<PathBuf>,
    /// Folders that are mount points of disk images: a bundle below one of
    /// them is on a disk image.
    pub disk_image_volumes: Vec<PathBuf>,
    /// How to make the error the `BundleInstaller` methods return instead
    /// of succeeding, by operation (`BundleInstaller::install`). A
    /// factory, because an error holds its cause and cannot be cloned.
    pub bundle_errors: BTreeMap<&'static str, ErrorFactory>,
    pub apps: Vec<DiscoveredApp>,
    pub settings_panes: Vec<SettingsPane>,
    pub file_icons: HashMap<PathBuf, Vec<u8>>,
    pub locale: Option<String>,
    pub os_version: (u32, u32, u32),
    /// The bindings `Hotkeys::replace` accepted last.
    pub hotkeys: Vec<HotkeyBinding>,
    /// The set `Hotkeys::replace` got last, refused bindings included.
    /// `resume` judges it again.
    pub hotkeys_wanted: Vec<HotkeyBinding>,
    /// The bindings the last judgement refused, with the accelerator they
    /// had and the reason.
    pub hotkeys_refusals: BTreeMap<String, (HotKey, String)>,
    /// Keys `Hotkeys::replace` refuses, with the reason.
    pub refused_hotkeys: BTreeMap<String, String>,
    pub hotkeys_paused: bool,
    pub tray_menu: Vec<TrayMenuItem>,
    pub hidden_tray_items: BTreeSet<String>,
    /// Set by `Tray::show`.
    pub tray_id: Option<String>,
    pub capturing: bool,
    pub captured_key: Option<KeyCode>,
    /// Every alert `Alerts::show` was asked to show, in order.
    pub alerts: Vec<Alert>,
}

impl Default for FakeState {
    /// One 1440x900 screen with a menu bar, the cursor in its middle, a
    /// Retina scale and a first instance.
    fn default() -> Self {
        let frame = Rect::new(0.0, 0.0, 1440.0, 900.0);
        Self {
            calls: Vec::new(),
            failing: BTreeSet::new(),
            screens: vec![Screen {
                frame,
                work_area: Rect::new(0.0, 0.0, 1440.0, 875.0),
                scale: 2.0,
                display_id: 1,
            }],
            cursor: (720.0, 450.0),
            scale: 2.0,
            app_active: false,
            clipboard: None,
            login_enabled: false,
            reduce_motion: false,
            reduce_motion_watcher: None,
            resource_dir: None,
            instance_role: InstanceRole::Primary,
            bundle_path: None,
            read_only_volumes: Vec::new(),
            disk_image_volumes: Vec::new(),
            bundle_errors: BTreeMap::new(),
            apps: Vec::new(),
            settings_panes: Vec::new(),
            file_icons: HashMap::new(),
            locale: Some("en-US".to_owned()),
            os_version: (15, 0, 0),
            hotkeys: Vec::new(),
            hotkeys_wanted: Vec::new(),
            hotkeys_refusals: BTreeMap::new(),
            refused_hotkeys: BTreeMap::new(),
            hotkeys_paused: false,
            tray_menu: Vec::new(),
            hidden_tray_items: BTreeSet::new(),
            tray_id: None,
            capturing: false,
            captured_key: None,
            alerts: Vec::new(),
        }
    }
}

/// The recording fake. Clones share one state.
#[derive(Debug, Clone, Default)]
pub struct Fake {
    state: Arc<Mutex<FakeState>>,
}

impl Fake {
    pub fn new() -> Self {
        Self::default()
    }

    /// The `Send + Sync` services, all backed by this fake.
    pub fn platform(&self) -> Platform {
        Platform {
            opener: Arc::new(self.clone()),
            clipboard: Arc::new(self.clone()),
            login_item: Arc::new(self.clone()),
            appearance: Arc::new(self.clone()),
            resources: Arc::new(self.clone()),
            single_instance: Arc::new(self.clone()),
            bundle: Arc::new(self.clone()),
            app_discovery: Arc::new(self.clone()),
            settings_discovery: Arc::new(self.clone()),
            icons: Arc::new(self.clone()),
            system: Arc::new(self.clone()),
        }
    }

    /// The main-thread services, all backed by this fake.
    pub fn main_thread(&self) -> MainThreadPlatform {
        MainThreadPlatform {
            window: Rc::new(self.clone()),
            hotkeys: Rc::new(self.clone()),
            tray: Rc::new(self.clone()),
            key_capture: Rc::new(self.clone()),
            alerts: Rc::new(self.clone()),
        }
    }

    pub fn state(&self) -> MutexGuard<'_, FakeState> {
        // A test that panicked while holding the lock has failed already;
        // its state is still the best evidence for the next assertion.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn calls(&self) -> Vec<String> {
        self.state().calls.clone()
    }

    /// Makes `operation` (`Trait::method`) fail from now on.
    pub fn fail(&self, operation: &'static str) {
        self.state().failing.insert(operation);
    }

    /// Makes a `BundleInstaller` method return the error `make` builds,
    /// a new one for each call.
    pub fn fail_bundle(
        &self,
        operation: &'static str,
        make: impl Fn() -> PlatformError + Send + 'static,
    ) {
        self.state()
            .bundle_errors
            .insert(operation, ErrorFactory(Box::new(make)));
    }

    /// Records a call of a method that has no way to report a failure
    /// (`()` or a map of refusals). A failure set with `fail` still
    /// shows in the call log; the call itself carries on.
    fn record_infallible(&self, operation: &'static str, detail: impl Display) {
        #[expect(
            clippy::unused_result_ok,
            reason = "the method cannot report an injected failure; the call log has it"
        )]
        self.record(operation, detail).ok();
    }

    fn record(&self, operation: &'static str, detail: impl Display) -> PlatformResult<()> {
        let mut state = self.state();
        let detail = detail.to_string();
        state.calls.push(if detail.is_empty() {
            operation.to_owned()
        } else {
            format!("{operation} {detail}")
        });
        if state.failing.contains(operation) {
            return Err(PlatformError::failed(operation, "set to fail by the test"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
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
}
