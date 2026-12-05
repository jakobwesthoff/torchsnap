// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `HostServices` for core: directories, the platform's opener and
//! clipboard, the launcher shortcut and the gadgets' global shortcuts.
//!
//! The platform's `Hotkeys` reports presses by id only. The id to handler
//! map lives here in [`HotkeyHandlers`], which the press sink and this
//! adapter share. A press runs its handler on core's blocking pool: a
//! gadget's handler runs gadget code, which must not run on the main
//! thread, where a host call that asks the main thread would wait for
//! itself.
//!
//! How each `HostServices` method reaches its target (section 5.4 of the
//! architecture): directories are values captured at start; opener and
//! clipboard call the platform on the calling thread; windows and quit
//! are posted to the main thread; `emit` goes to a broadcast channel the
//! models pump; `register_shortcuts` registers directly on the main thread
//! and asks it from anywhere else.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::App;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use torchsnap_core::app_dirs::AppDirs;
use torchsnap_core::host::{HostEvent, HostServices, ShortcutRegistration};
use torchsnap_core::settings::keys;
use torchsnap_platform::{HotkeyBinding, HotkeyId, MainThreadPlatform, Platform};

use crate::app_state::AppState;
use crate::bridge::main_thread::MainThread;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;

/// What each registered hotkey does when pressed.
#[derive(Default)]
pub struct HotkeyHandlers {
    handlers: Mutex<HashMap<HotkeyId, Arc<dyn Fn() + Send + Sync>>>,
}

impl HotkeyHandlers {
    /// Runs the handler of `id` on core's blocking pool, if one is
    /// registered. The handle is for tests; the press sink drops it.
    pub fn press(&self, id: HotkeyId) -> Option<JoinHandle<()>> {
        let handler = self.lock().get(&id).cloned()?;
        Some(torchsnap_core::runtime::spawn_blocking(move || handler()))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<HotkeyId, Arc<dyn Fn() + Send + Sync>>> {
        // A handler that panicked while the map was locked cannot leave it
        // half-written: inserts and clears are single calls.
        self.handlers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub struct GpuiHostServices {
    dirs: AppDirs,
    resource_dir: Option<PathBuf>,
    main_thread: MainThread,
    platform: Platform,
    hotkeys: Arc<HotkeyHandlers>,
    events: broadcast::Sender<HostEvent>,
}

impl GpuiHostServices {
    pub fn new(
        dirs: AppDirs,
        resource_dir: Option<PathBuf>,
        main_thread: MainThread,
        platform: Platform,
        hotkeys: Arc<HotkeyHandlers>,
        events: broadcast::Sender<HostEvent>,
    ) -> Self {
        Self {
            dirs,
            resource_dir,
            main_thread,
            platform,
            hotkeys,
            events,
        }
    }
}

/// Registers `registrations` with the platform and remembers their
/// handlers. Runs on the main thread.
fn replace_hotkeys(
    platform: Option<MainThreadPlatform>,
    handlers: &HotkeyHandlers,
    registrations: Vec<ShortcutRegistration>,
) -> BTreeMap<String, String> {
    let Some(platform) = platform else {
        return registrations
            .into_iter()
            .map(|registration| {
                (
                    registration.settings_key,
                    "no main-thread platform services".to_owned(),
                )
            })
            .collect();
    };
    let mut map = handlers.lock();
    map.clear();
    let bindings = registrations
        .into_iter()
        .map(|registration| {
            map.insert(registration.shortcut.id(), registration.on_press);
            HotkeyBinding {
                key: registration.settings_key,
                accelerator: registration.shortcut,
            }
        })
        .collect();
    drop(map);
    platform.hotkeys.replace(bindings)
}

/// `devConsole.enabled`, read from the settings model so a switch flipped
/// a moment ago counts before it is saved.
fn dev_console_enabled(cx: &App) -> bool {
    cx.try_global::<AppState>()
        .and_then(|state| state.models.as_ref())
        .is_some_and(|models| models.settings.read(cx).get::<keys::DevConsoleEnabled>())
}

impl HostServices for GpuiHostServices {
    fn home_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.home_dir.clone())
    }
    fn config_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.config_dir.clone())
    }
    fn data_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.data_dir.clone())
    }
    fn app_data_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.app_data_dir.clone())
    }
    fn app_cache_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.app_cache_dir.clone())
    }
    fn resource_dir(&self) -> Option<PathBuf> {
        self.resource_dir.clone()
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        self.platform
            .opener
            .open_url(url)
            .map_err(|error| error.to_string())
    }
    fn open_path(&self, path: &str) -> Result<(), String> {
        self.platform
            .opener
            .open_path(Path::new(path))
            .map_err(|error| error.to_string())
    }
    fn reveal_path(&self, path: &str) -> Result<(), String> {
        self.platform
            .opener
            .reveal_path(Path::new(path))
            .map_err(|error| error.to_string())
    }

    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        self.platform
            .clipboard
            .write_text(text)
            .map_err(|error| error.to_string())
    }

    fn quit(&self) {
        self.main_thread.post(crate::app_state::quit);
    }

    // A window that is not registered yet (S1, WC) makes `open` log and
    // do nothing.
    fn show_settings(&self, gadget_id: Option<&str>) {
        let section = gadget_id.map(str::to_owned);
        self.main_thread.post(move |cx| {
            registry::open(OpenRequest::Settings { section }, cx).ok();
        });
    }
    /// The console does not exist while `devConsole.enabled` is off, so a
    /// gadget's request for it is dropped then (D22).
    fn show_devtools(&self) {
        self.main_thread.post(|cx| {
            if dev_console_enabled(cx) {
                registry::open(OpenRequest::Console, cx).ok();
            } else {
                log::info!("developer tools requested while the dev console is off");
            }
        });
    }
    // TODO: open the gadget-view window once it exists.
    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &str,
        view: &str,
        _data: Option<serde_json::Value>,
    ) {
        log::warn!("gadget view {gadget_id}/{view} requested, not available");
    }

    fn on_launcher_shortcut(&self) {
        self.main_thread.post(|cx| {
            if let Some(launcher) = registry::launcher_control(cx) {
                (launcher.toggle)(cx);
            }
        });
    }

    /// Core calls this on the main thread during start and from its
    /// tokio threads afterwards.
    fn register_shortcuts(
        &self,
        registrations: Vec<ShortcutRegistration>,
    ) -> BTreeMap<String, String> {
        if self.main_thread.is_current() {
            return replace_hotkeys(MainThreadPlatform::current(), &self.hotkeys, registrations);
        }
        let keys: Vec<String> = registrations
            .iter()
            .map(|registration| registration.settings_key.clone())
            .collect();
        let handlers = self.hotkeys.clone();
        self.main_thread
            .ask(move |_| replace_hotkeys(MainThreadPlatform::current(), &handlers, registrations))
            .unwrap_or_else(|error| {
                keys.into_iter()
                    .map(|key| (key, error.to_string()))
                    .collect()
            })
    }

    /// Nobody listening is not an error: the models subscribe after core
    /// started.
    fn emit(&self, event: HostEvent) {
        self.events.send(event).ok();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures::executor::block_on;
    use gpui::TestAppContext;
    use torchsnap_platform::HotKey;
    use torchsnap_platform::fake::Fake;

    use super::*;
    use crate::bridge::main_thread::Recorder;
    use crate::shell::spec::{OpenRequest, WindowId};

    fn dirs() -> AppDirs {
        AppDirs {
            home_dir: "/Users/jane".into(),
            config_dir: "/Users/jane/Library/Application Support".into(),
            data_dir: "/Users/jane/Library/Application Support".into(),
            app_data_dir: "/Users/jane/Library/Application Support/app.torchsnap".into(),
            app_cache_dir: "/Users/jane/Library/Caches/app.torchsnap".into(),
        }
    }

    /// The adapter over a fake platform and a recording `MainThread`.
    fn services(
        fake: &Fake,
        main_thread: MainThread,
    ) -> (Arc<GpuiHostServices>, broadcast::Receiver<HostEvent>) {
        let (events, received) = broadcast::channel(8);
        let services = Arc::new(GpuiHostServices::new(
            dirs(),
            None,
            main_thread,
            fake.platform(),
            Arc::new(HotkeyHandlers::default()),
            events,
        ));
        (services, received)
    }

    fn registration(
        key: &str,
        accelerator: &str,
        presses: &Arc<AtomicUsize>,
    ) -> ShortcutRegistration {
        let presses = presses.clone();
        ShortcutRegistration {
            settings_key: key.into(),
            shortcut: accelerator.parse::<HotKey>().expect("accelerator parses"),
            on_press: Arc::new(move || {
                presses.fetch_add(1, Ordering::Relaxed);
            }),
        }
    }

    #[test]
    fn a_press_runs_the_handler_of_its_hotkey_only() {
        let fake = Fake::new();
        let handlers = HotkeyHandlers::default();
        let first = Arc::new(AtomicUsize::new(0));
        let second = Arc::new(AtomicUsize::new(0));
        let refused = replace_hotkeys(
            Some(fake.main_thread()),
            &handlers,
            vec![
                registration("gadget.a", "Alt+KeyA", &first),
                registration("gadget.b", "Alt+KeyB", &second),
            ],
        );
        assert!(refused.is_empty());
        let id = "Alt+KeyB".parse::<HotKey>().expect("parses").id();
        block_on(handlers.press(id).expect("the hotkey has a handler")).expect("the handler ran");
        assert_eq!(first.load(Ordering::Relaxed), 0);
        assert_eq!(second.load(Ordering::Relaxed), 1);
        assert_eq!(fake.state().hotkeys.len(), 2);
    }

    #[test]
    fn a_press_runs_its_handler_off_the_pressing_thread() {
        let fake = Fake::new();
        let handlers = HotkeyHandlers::default();
        let ran_on = Arc::new(std::sync::Mutex::new(None));
        let record = ran_on.clone();
        replace_hotkeys(
            Some(fake.main_thread()),
            &handlers,
            vec![ShortcutRegistration {
                settings_key: "gadget.a".into(),
                shortcut: "Alt+KeyA".parse::<HotKey>().expect("parses"),
                on_press: Arc::new(move || {
                    *record.lock().expect("no panics while held") =
                        Some(std::thread::current().id());
                }),
            }],
        );
        let press = handlers
            .press("Alt+KeyA".parse::<HotKey>().expect("parses").id())
            .expect("the hotkey has a handler");
        block_on(press).expect("the handler ran");
        let ran_on = *ran_on.lock().expect("no panics while held");
        assert_ne!(ran_on, Some(std::thread::current().id()));
        assert!(ran_on.is_some());
    }

    #[test]
    fn a_replace_forgets_the_earlier_handlers() {
        let handlers = HotkeyHandlers::default();
        let presses = Arc::new(AtomicUsize::new(0));
        let fake = Fake::new();
        replace_hotkeys(
            Some(fake.main_thread()),
            &handlers,
            vec![registration("gadget.a", "Alt+KeyA", &presses)],
        );
        replace_hotkeys(Some(fake.main_thread()), &handlers, Vec::new());
        assert!(
            handlers
                .press("Alt+KeyA".parse::<HotKey>().expect("parses").id())
                .is_none()
        );
        assert_eq!(presses.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn without_main_thread_services_every_shortcut_is_refused() {
        let presses = Arc::new(AtomicUsize::new(0));
        let refused = replace_hotkeys(
            None,
            &HotkeyHandlers::default(),
            vec![registration("globalShortcut", "Alt+Space", &presses)],
        );
        assert_eq!(refused.keys().collect::<Vec<_>>(), ["globalShortcut"]);
    }

    /// Section 5.4: a gadget shortcut whose handler writes the clipboard
    /// runs entirely off the main thread.
    #[gpui::test]
    fn a_gadget_hotkey_that_writes_the_clipboard_never_reaches_the_main_thread(
        cx: &mut TestAppContext,
    ) {
        let fake = Fake::new();
        let (main_thread, mut recorder): (MainThread, Recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);
        let host: Arc<dyn HostServices> = services.clone();
        let registration = ShortcutRegistration {
            settings_key: "gadgets.clipboard-manager.shortcut.open-clipboard".into(),
            shortcut: "Alt+KeyV".parse::<HotKey>().expect("parses"),
            on_press: Arc::new(move || {
                host.write_clipboard("copied by a gadget").ok();
            }),
        };
        replace_hotkeys(
            Some(fake.main_thread()),
            &services.hotkeys,
            vec![registration],
        );

        let press = services
            .hotkeys
            .press("Alt+KeyV".parse::<HotKey>().expect("parses").id())
            .expect("the hotkey has a handler");
        block_on(press).expect("the handler ran");

        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
        assert_eq!(recorder.received(), 0);
        assert_eq!(
            fake.state().clipboard.as_deref(),
            Some("copied by a gadget")
        );
    }

    #[gpui::test]
    fn register_shortcuts_on_the_main_thread_registers_directly(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.main_thread().install();
        let (main_thread, mut recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread.claiming_the_main_thread());
        let presses = Arc::new(AtomicUsize::new(0));

        let refused = services.register_shortcuts(vec![registration(
            "globalShortcut",
            "Alt+Space",
            &presses,
        )]);

        assert!(refused.is_empty());
        assert_eq!(fake.state().hotkeys.len(), 1);
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
    }

    #[gpui::test]
    fn register_shortcuts_off_the_main_thread_asks_it(cx: &mut TestAppContext) {
        let fake = Fake::new();
        // The closure runs on this thread, which plays the main thread.
        fake.main_thread().install();
        let (main_thread, mut recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);
        let presses = Arc::new(AtomicUsize::new(0));
        let registrations = vec![registration("globalShortcut", "Alt+Space", &presses)];

        let caller = std::thread::spawn(move || services.register_shortcuts(registrations));
        assert!(cx.update(|cx| recorder.run_next(cx)));

        assert!(caller.join().expect("the caller did not panic").is_empty());
        assert_eq!(fake.state().hotkeys.len(), 1);
    }

    #[gpui::test]
    fn register_shortcuts_reports_every_key_when_the_main_thread_is_closing(
        cx: &mut TestAppContext,
    ) {
        let fake = Fake::new();
        let (main_thread, mut recorder) = MainThread::recording();
        main_thread.begin_closing();
        let (services, _events) = services(&fake, main_thread);
        let presses = Arc::new(AtomicUsize::new(0));
        let registrations = vec![registration("globalShortcut", "Alt+Space", &presses)];

        let refused = std::thread::spawn(move || services.register_shortcuts(registrations))
            .join()
            .expect("the caller did not panic");

        assert_eq!(refused.keys().collect::<Vec<_>>(), ["globalShortcut"]);
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
    }

    thread_local! {
        static OPENED: std::cell::RefCell<Vec<OpenRequest>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// The services over a recording main thread, with recording openers
    /// for the settings and console windows and the models over fakes
    /// whose `devConsole.enabled` is `dev_console`.
    fn services_with_windows(
        dev_console: bool,
        cx: &mut TestAppContext,
    ) -> (Arc<GpuiHostServices>, crate::bridge::main_thread::Recorder) {
        use crate::test_support::gadgets::FakeGadgets;
        use crate::test_support::settings::FakeSettings;

        let fake = Fake::new();
        let (main_thread, recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);
        OPENED.with_borrow_mut(Vec::clear);
        cx.update(|cx| {
            cx.set_global(crate::app_state::AppState::new(fake.platform()));
            let store = FakeSettings::new([("devConsole.enabled", serde_json::json!(dev_console))]);
            crate::models::init(store, FakeGadgets::new(Vec::new()), cx);
            for id in [WindowId::Settings, WindowId::Console] {
                registry::register_opener(
                    id,
                    |request, _| {
                        OPENED.with_borrow_mut(|opened| opened.push(request));
                        Ok(())
                    },
                    cx,
                );
            }
        });
        (services, recorder)
    }

    fn opened() -> Vec<OpenRequest> {
        OPENED.with_borrow(Clone::clone)
    }

    #[gpui::test]
    fn the_settings_window_opens_on_the_gadget_a_gadget_names(cx: &mut TestAppContext) {
        let (services, mut recorder) = services_with_windows(false, cx);

        services.show_settings(None);
        services.show_settings(Some("clipboard-manager"));
        cx.update(|cx| recorder.run_pending(cx));

        assert_eq!(
            opened(),
            [
                OpenRequest::Settings { section: None },
                OpenRequest::Settings {
                    section: Some("clipboard-manager".to_owned())
                },
            ]
        );
    }

    #[gpui::test]
    fn the_console_opens_only_while_the_dev_console_is_on(cx: &mut TestAppContext) {
        let (services, mut recorder) = services_with_windows(false, cx);
        services.show_devtools();
        cx.update(|cx| recorder.run_pending(cx));
        assert_eq!(opened(), []);

        let (services, mut recorder) = services_with_windows(true, cx);
        services.show_devtools();
        cx.update(|cx| recorder.run_pending(cx));
        assert_eq!(opened(), [OpenRequest::Console]);
    }

    #[test]
    fn emit_reaches_the_models_broadcast() {
        let fake = Fake::new();
        let (main_thread, _recorder) = MainThread::recording();
        let (services, mut events) = services(&fake, main_thread);
        services.emit(HostEvent::GadgetEnableFailuresChanged);
        assert_eq!(
            events.try_recv(),
            Ok(HostEvent::GadgetEnableFailuresChanged)
        );
    }
}
