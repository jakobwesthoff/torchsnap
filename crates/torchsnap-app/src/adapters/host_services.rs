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
use torchsnap_core::error::SharedError;
use torchsnap_core::gadgets::UserStamp;

use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use torchsnap_core::app_dirs::AppDirs;
use torchsnap_core::host::OpenLimit as HostOpenLimit;
use torchsnap_core::host::{HostError, HostEvent, HostServices, ShortcutRegistration};
use torchsnap_platform::{
    HotkeyBinding, HotkeyId, MainThreadPlatform, OpenLimit, Platform, PlatformError,
};

use crate::bridge::main_thread::MainThread;
use crate::interaction::InteractionCounter;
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
    interactions: InteractionCounter,
}

impl GpuiHostServices {
    pub fn new(
        dirs: AppDirs,
        resource_dir: Option<PathBuf>,
        main_thread: MainThread,
        platform: Platform,
        hotkeys: Arc<HotkeyHandlers>,
        events: broadcast::Sender<HostEvent>,
        interactions: InteractionCounter,
    ) -> Self {
        Self {
            dirs,
            resource_dir,
            main_thread,
            platform,
            hotkeys,
            events,
            interactions,
        }
    }
}

/// Registers `registrations` with the platform and remembers their
/// handlers. Runs on the main thread.
fn replace_hotkeys(
    platform: Option<MainThreadPlatform>,
    handlers: &HotkeyHandlers,
    registrations: Vec<ShortcutRegistration>,
) -> BTreeMap<String, SharedError> {
    let Some(platform) = platform else {
        return registrations
            .into_iter()
            .map(|registration| {
                (
                    registration.settings_key,
                    SharedError::msg("no main-thread platform services"),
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
    platform
        .hotkeys
        .replace(bindings)
        .into_iter()
        .map(|(key, error)| (key, refusal(error)))
        .collect()
}

/// What Settings shows for a refused shortcut: the OS's reason without
/// the platform call's name, or the error itself when it has no cause.
fn refusal(error: PlatformError) -> SharedError {
    match error {
        PlatformError::Failed { source, .. } | PlatformError::NotReplaced { source, .. } => {
            SharedError::from(anyhow::Error::from_boxed(source))
        }
        other => SharedError::new(other),
    }
}

/// Core's open limit in the platform's terms: the same deadline and the
/// same cancel flag.
fn platform_limit(limit: &HostOpenLimit) -> OpenLimit {
    OpenLimit {
        deadline: limit.deadline,
        cancel: limit.cancel.clone(),
    }
}

impl HostServices for GpuiHostServices {
    fn home_dir(&self) -> Result<PathBuf, HostError> {
        Ok(self.dirs.home_dir.clone())
    }
    fn config_dir(&self) -> Result<PathBuf, HostError> {
        Ok(self.dirs.config_dir.clone())
    }
    fn data_dir(&self) -> Result<PathBuf, HostError> {
        Ok(self.dirs.data_dir.clone())
    }
    fn app_data_dir(&self) -> Result<PathBuf, HostError> {
        Ok(self.dirs.app_data_dir.clone())
    }
    fn app_cache_dir(&self) -> Result<PathBuf, HostError> {
        Ok(self.dirs.app_cache_dir.clone())
    }
    fn resource_dir(&self) -> Option<PathBuf> {
        self.resource_dir.clone()
    }

    fn open_url(&self, url: &str, limit: &HostOpenLimit) -> Result<(), HostError> {
        self.platform
            .opener
            .open_url(url, &platform_limit(limit))
            .map_err(|error| HostError::OpenUrl(error.into()))
    }
    fn open_path(&self, path: &str, limit: &HostOpenLimit) -> Result<(), HostError> {
        self.platform
            .opener
            .open_path(Path::new(path), &platform_limit(limit))
            .map_err(|error| HostError::OpenPath(error.into()))
    }
    fn reveal_path(&self, path: &str, limit: &HostOpenLimit) -> Result<(), HostError> {
        self.platform
            .opener
            .reveal_path(Path::new(path), &platform_limit(limit))
            .map_err(|error| HostError::RevealPath(error.into()))
    }

    fn write_clipboard(&self, text: &str) -> Result<(), HostError> {
        self.platform
            .clipboard
            .write_text(text)
            .map_err(|error| HostError::Clipboard(error.into()))
    }

    fn quit(&self) {
        self.main_thread.post(crate::app_state::quit);
    }

    fn show_settings(&self, gadget_id: Option<&str>) {
        let section = gadget_id.map(str::to_owned);
        self.main_thread.post(move |cx| {
            // `open` logs a failure itself.
            torchsnap_core::best_effort::discard(
                registry::open(OpenRequest::Settings { section }, cx),
                "open logs its own failure",
            );
        });
    }
    fn show_devtools(&self) {
        self.main_thread.post(|cx| {
            // A refusal is logged by the registry: the console opens only
            // while its setting is on.
            torchsnap_core::best_effort::discard(
                registry::open(crate::shell::spec::OpenRequest::Console, cx),
                "open logs its own failure",
            );
        });
    }
    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &str,
        request: torchsnap_core::commands::types::ViewRequest,
    ) {
        let gadget = gadget_id.to_owned();
        self.main_thread.post(move |cx| {
            crate::windows::launcher::show_with_view(gadget, request, cx);
        });
    }

    fn on_launcher_shortcut(&self) {
        self.main_thread.post(|cx| {
            // On the welcome's last page the press finishes the welcome,
            // which shows the launcher itself.
            if crate::welcome::launcher_shortcut_pressed(cx) {
                return;
            }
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
    ) -> Result<BTreeMap<String, SharedError>, HostError> {
        if self.main_thread.is_current() {
            return Ok(replace_hotkeys(
                MainThreadPlatform::current(),
                &self.hotkeys,
                registrations,
            ));
        }
        let handlers = self.hotkeys.clone();
        self.main_thread
            .ask(move |_| replace_hotkeys(MainThreadPlatform::current(), &handlers, registrations))
            .map_err(|error| HostError::Shortcuts(Box::new(error)))
    }

    /// Nobody listening is not an error: the models subscribe after core
    /// started.
    fn emit(&self, event: HostEvent) {
        torchsnap_core::best_effort::discard(self.events.send(event), "the receiver may be gone");
    }

    fn interaction_stamp(&self) -> Option<UserStamp> {
        Some(self.interactions.bump())
    }

    fn apply_gadget_effects(
        &self,
        gadget_id: &str,
        stamp: Option<UserStamp>,
        effects: Vec<torchsnap_core::commands::types::Effect>,
    ) {
        let gadget_id = gadget_id.to_owned();
        self.main_thread.post(move |cx| {
            crate::windows::launcher::apply_gadget_effects(&gadget_id, stamp, effects, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures::executor::block_on;
    use gpui::TestAppContext;
    use torchsnap_platform::HotKey;
    use torchsnap_platform::fake::Fake;

    use super::*;
    use crate::bridge::main_thread::{BridgeError, Recorder};

    fn dirs() -> AppDirs {
        AppDirs {
            home_dir: "/Users/jane".into(),
            config_dir: "/Users/jane/Library/Application Support".into(),
            data_dir: "/Users/jane/Library/Application Support".into(),
            app_data_dir: "/Users/jane/Library/Application Support/app.torchsnap".into(),
            app_cache_dir: "/Users/jane/Library/Caches/app.torchsnap".into(),
            log_dir: "/Users/jane/Library/Logs/Torchsnap".into(),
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
            InteractionCounter::default(),
        ));
        (services, received)
    }

    /// An opener that records the limit of each call.
    #[derive(Default)]
    struct LimitRecorder {
        limits: Mutex<Vec<OpenLimit>>,
    }

    impl LimitRecorder {
        fn record(&self, limit: &OpenLimit) -> torchsnap_platform::PlatformResult<()> {
            self.limits
                .lock()
                .expect("a test thread never panics holding the lock")
                .push(limit.clone());
            Ok(())
        }
    }

    impl torchsnap_platform::Opener for LimitRecorder {
        fn open_url(&self, _: &str, limit: &OpenLimit) -> torchsnap_platform::PlatformResult<()> {
            self.record(limit)
        }
        fn open_path(&self, _: &Path, limit: &OpenLimit) -> torchsnap_platform::PlatformResult<()> {
            self.record(limit)
        }
        fn reveal_path(
            &self,
            _: &Path,
            limit: &OpenLimit,
        ) -> torchsnap_platform::PlatformResult<()> {
            self.record(limit)
        }
    }

    #[test]
    fn every_open_hands_its_deadline_and_cancel_flag_to_the_platform() {
        let fake = Fake::new();
        let recorder = Arc::new(LimitRecorder::default());
        let mut platform = fake.platform();
        platform.opener = Arc::clone(&recorder) as Arc<dyn torchsnap_platform::Opener>;
        let (main_thread, _main) = MainThread::recording();
        let (events, _received) = broadcast::channel(8);
        let services = GpuiHostServices::new(
            dirs(),
            None,
            main_thread,
            platform,
            Arc::new(HotkeyHandlers::default()),
            events,
            InteractionCounter::default(),
        );
        let deadline = std::time::Instant::now();
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let limit = HostOpenLimit {
            deadline: Some(deadline),
            cancel: Some(Arc::clone(&cancel)),
        };

        services
            .open_url("https://torchsnap.app", &limit)
            .expect("opens");
        services.open_path("/tmp/file", &limit).expect("opens");
        services.reveal_path("/tmp/file", &limit).expect("reveals");

        let limits = recorder.limits.lock().expect("the calls have returned");
        assert_eq!(limits.len(), 3);
        for seen in limits.iter() {
            assert_eq!(seen.deadline, Some(deadline));
            let seen_cancel = seen.cancel.as_ref().expect("the open can be cancelled");
            assert!(Arc::ptr_eq(seen_cancel, &cancel));
        }
    }

    #[test]
    fn a_shortcut_press_is_the_next_interaction() {
        let (main_thread, _recorder) = MainThread::recording();
        let (services, _received) = services(&Fake::new(), main_thread);

        let first = services.interaction_stamp().expect("the app keeps a count");
        let second = services.interaction_stamp().expect("the app keeps a count");

        assert_eq!((first.value, second.value), (1, 2));
        assert_eq!(services.interactions.current(), 2);
    }

    #[gpui::test]
    fn the_effects_of_a_background_call_go_to_the_main_thread(cx: &mut TestAppContext) {
        let (main_thread, mut recorder) = MainThread::recording();
        let (services, _received) = services(&Fake::new(), main_thread);

        services.apply_gadget_effects(
            "calc",
            None,
            vec![torchsnap_core::commands::types::Effect::Dismiss],
        );

        assert_eq!(recorder.received(), 0, "nothing runs on the calling thread");
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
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

    thread_local! {
        static TOGGLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// An app whose launcher counts toggles and whose welcome is on its
    /// last page when `ready`.
    fn app_with_welcome(ready: bool, cx: &mut TestAppContext) {
        TOGGLES.set(0);
        use crate::ports::welcome::WelcomePort as _;
        let port = crate::test_support::welcome::FakeWelcome::new();
        if ready {
            port.ready_to_finish(true);
        }
        cx.update(|cx| {
            crate::welcome::init(port, cx);
            registry::register_launcher_control(
                registry::LauncherControl {
                    show: |_| {},
                    hide: |_| {},
                    toggle: |_| TOGGLES.set(TOGGLES.get() + 1),
                    dismiss: |_| {},
                    set_query: |_, _| {},
                    status: |_| unreachable!("a press reads no status"),
                    snapshot: |_| unreachable!("a press takes no snapshot"),
                },
                cx,
            );
        });
    }

    /// The welcome's finishing needs the models, so these tests stop at
    /// whether the press is consumed: the launcher does not toggle.
    #[gpui::test]
    fn the_launcher_shortcut_toggles_the_launcher_before_the_last_welcome_page(
        cx: &mut TestAppContext,
    ) {
        app_with_welcome(false, cx);
        let fake = Fake::new();
        let (main_thread, mut recorder): (MainThread, Recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);

        services.on_launcher_shortcut();
        cx.update(|cx| recorder.run_pending(cx));

        assert_eq!(TOGGLES.get(), 1);
    }

    #[gpui::test]
    fn the_launcher_shortcut_that_finishes_the_welcome_does_not_toggle_the_launcher(
        cx: &mut TestAppContext,
    ) {
        app_with_welcome(true, cx);
        cx.update(|cx| {
            let settings = crate::test_support::settings::settings_model(
                crate::test_support::settings::FakeSettings::new([]),
                cx,
            );
            let gadgets = crate::test_support::gadgets::gadgets_model(
                crate::test_support::gadgets::FakeGadgets::new(Vec::new()),
                settings.clone(),
                cx,
            );
            let launcher_session = gpui::AppContext::new(cx, |_| {
                crate::models::launcher_session::LauncherSession::default()
            });
            let mut state =
                crate::app_state::AppState::new(torchsnap_platform::Platform::unsupported());
            state.models = Some(crate::app_state::Models {
                settings,
                gadgets,
                launcher_session,
            });
            cx.set_global(state);
        });
        let fake = Fake::new();
        let (main_thread, mut recorder): (MainThread, Recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);

        services.on_launcher_shortcut();
        cx.update(|cx| recorder.run_pending(cx));

        assert_eq!(TOGGLES.get(), 0);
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
                torchsnap_core::best_effort::discard(
                    host.write_clipboard("copied by a gadget"),
                    "the test reads the event, not the result",
                );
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

    /// The text a gadget and a log line carry is the platform's, as it was
    /// before the host services returned `HostError`.
    #[test]
    fn a_failing_platform_service_keeps_its_cause_and_its_text() {
        let fake = Fake::new();
        let (main_thread, _recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);
        for operation in [
            "Opener::open_url",
            "Opener::open_path",
            "Opener::reveal_path",
            "Clipboard::write_text",
        ] {
            fake.fail(operation);
        }

        let errors = [
            services
                .open_url("https://torchsnap.app", &HostOpenLimit::none())
                .expect_err("fails"),
            services
                .open_path("/tmp/file", &HostOpenLimit::none())
                .expect_err("fails"),
            services
                .reveal_path("/tmp/file", &HostOpenLimit::none())
                .expect_err("fails"),
            services.write_clipboard("text").expect_err("fails"),
        ];

        assert!(matches!(errors[0], HostError::OpenUrl(_)));
        assert!(matches!(errors[1], HostError::OpenPath(_)));
        assert!(matches!(errors[2], HostError::RevealPath(_)));
        assert!(matches!(errors[3], HostError::Clipboard(_)));
        for (error, operation) in errors.iter().zip([
            "Opener::open_url",
            "Opener::open_path",
            "Opener::reveal_path",
            "Clipboard::write_text",
        ]) {
            assert_eq!(
                error.reported(),
                format!("{operation} failed: set to fail by the test")
            );
            assert!(
                torchsnap_core::error::find_source::<PlatformError>(error).is_some(),
                "{}",
                torchsnap_core::error::Chain(error)
            );
        }
    }

    #[gpui::test]
    fn register_shortcuts_on_the_main_thread_registers_directly(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.main_thread().install();
        let (main_thread, mut recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);
        let presses = Arc::new(AtomicUsize::new(0));

        let refused = services
            .register_shortcuts(vec![registration("globalShortcut", "Alt+Space", &presses)])
            .expect("the main thread answers itself");

        assert!(refused.is_empty());
        assert_eq!(fake.state().hotkeys.len(), 1);
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
    }

    /// Settings shows the OS's reason, not the platform call's name.
    #[gpui::test]
    fn a_refused_shortcut_reports_the_reason_of_the_os(_cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.state()
            .refused_hotkeys
            .insert("globalShortcut".into(), "HotKey already registered".into());
        fake.main_thread().install();
        let (main_thread, _recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);
        let presses = Arc::new(AtomicUsize::new(0));

        let refused = services
            .register_shortcuts(vec![registration("globalShortcut", "Alt+Space", &presses)])
            .expect("the main thread answers itself");

        assert_eq!(
            refused.get("globalShortcut").map(ToString::to_string),
            Some("HotKey already registered".to_owned())
        );
    }

    /// A round that lands while a recording holds the shortcuts paused
    /// reports the refusal of a shortcut that did not change, so Settings
    /// keeps showing it until the resume judges it.
    #[gpui::test]
    fn a_round_during_a_recording_keeps_the_refusal_of_an_unchanged_shortcut(
        _cx: &mut TestAppContext,
    ) {
        let fake = Fake::new();
        fake.state()
            .refused_hotkeys
            .insert("globalShortcut".into(), "HotKey already registered".into());
        fake.main_thread().install();
        let (main_thread, _recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);
        let presses = Arc::new(AtomicUsize::new(0));
        let round = || {
            services
                .register_shortcuts(vec![registration("globalShortcut", "Alt+Space", &presses)])
                .expect("the main thread answers itself")
        };
        assert_eq!(round().len(), 1);
        fake.main_thread().hotkeys.pause().expect("fake pauses");

        let during_the_recording = round();

        assert_eq!(
            during_the_recording
                .get("globalShortcut")
                .map(ToString::to_string),
            Some("HotKey already registered".to_owned())
        );
    }

    /// When the hotkey manager did not start, the platform refuses every
    /// key with errors that share one cause behind an `Arc`. Settings
    /// shows each key that cause alone, and the chain holds the reason
    /// once.
    #[test]
    fn keys_refused_with_one_shared_cause_show_that_cause() {
        let shared: Arc<io::Error> = Arc::new(io::Error::other("no event handler installed"));

        for _key in ["launcher", "gadget"] {
            let refused = refusal(PlatformError::failed(
                "Hotkeys::replace",
                Arc::clone(&shared),
            ));

            assert_eq!(refused.to_string(), "no event handler installed");
            assert_eq!(
                format!("{:#}", *refused),
                "no event handler installed",
                "the chain names neither the platform call nor the reason twice"
            );
        }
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

        let refused = caller
            .join()
            .expect("the caller did not panic")
            .expect("the main thread answered");
        assert!(refused.is_empty());
        assert_eq!(fake.state().hotkeys.len(), 1);
    }

    /// The bridge failure behind the `Err` of `register_shortcuts`.
    fn bridge_failure(error: &HostError) -> BridgeError {
        *torchsnap_core::error::find_source::<BridgeError>(error)
            .expect("the host error carries the bridge failure")
    }

    #[gpui::test]
    fn register_shortcuts_reports_a_closing_main_thread_as_one_error(cx: &mut TestAppContext) {
        let fake = Fake::new();
        let (main_thread, mut recorder) = MainThread::recording();
        main_thread.begin_closing();
        let (services, _events) = services(&fake, main_thread);
        let presses = Arc::new(AtomicUsize::new(0));
        let registrations = vec![
            registration("globalShortcut", "Alt+Space", &presses),
            registration("gadgets.notes.shortcut.new", "Alt+KeyN", &presses),
        ];

        let error = std::thread::spawn(move || services.register_shortcuts(registrations))
            .join()
            .expect("the caller did not panic")
            .expect_err("a closing main thread registers nothing");

        assert!(matches!(error, HostError::Shortcuts(_)));
        assert_eq!(bridge_failure(&error), BridgeError::ShuttingDown);
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
    }

    #[gpui::test]
    fn register_shortcuts_reports_a_timeout_as_one_error_and_cancels_the_closure(
        cx: &mut TestAppContext,
    ) {
        let fake = Fake::new();
        fake.main_thread().install();
        let (main_thread, mut recorder) = MainThread::recording();
        let (services, _events) = services(
            &fake,
            main_thread.with_timeout(std::time::Duration::from_millis(20)),
        );
        let presses = Arc::new(AtomicUsize::new(0));
        let registrations = vec![registration("globalShortcut", "Alt+Space", &presses)];

        let error = std::thread::spawn(move || services.register_shortcuts(registrations))
            .join()
            .expect("the caller did not panic")
            .expect_err("nobody drains the queue");

        assert_eq!(bridge_failure(&error), BridgeError::Timeout);
        // The foreground reaches the closure only after the timeout and
        // skips it.
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
        assert!(fake.state().hotkeys.is_empty());
    }

    #[gpui::test]
    fn show_settings_opens_the_settings_window_on_the_main_thread(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;

        use crate::shell::spec::{OpenRequest, WindowId};

        let opened: Rc<RefCell<Vec<OpenRequest>>> = Rc::default();
        let record = opened.clone();
        cx.update(|cx| {
            registry::register_opener(
                WindowId::Settings,
                move |request, _| {
                    record.borrow_mut().push(request);
                    Ok(())
                },
                cx,
            );
        });
        let fake = Fake::new();
        let (main_thread, mut recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);

        services.show_settings(None);
        services.show_settings(Some("calculator"));
        assert!(opened.borrow().is_empty(), "the call only posts");
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 2);

        assert_eq!(
            *opened.borrow(),
            [
                OpenRequest::Settings { section: None },
                OpenRequest::Settings {
                    section: Some("calculator".into())
                },
            ]
        );
    }

    #[gpui::test]
    fn a_shortcuts_view_is_shown_from_the_main_thread(cx: &mut TestAppContext) {
        let fake = Fake::new();
        let (main_thread, mut recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);

        services.show_launcher_with_gadget_view(
            "calculator",
            torchsnap_core::commands::types::ViewRequest::named("calc").query("2"),
        );

        // No launcher window exists here, so the view finds none to show
        // in and says so in the log; the post is what the test pins.
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
    }

    #[gpui::test]
    fn show_devtools_asks_the_main_thread_to_open_the_console(cx: &mut TestAppContext) {
        let fake = Fake::new();
        let (main_thread, mut recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);

        services.show_devtools();

        // No console window is registered here, so the open is refused
        // and logged; the request itself is what the test pins.
        assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
    }

    #[gpui::test]
    fn the_launcher_shortcut_toggles_the_launcher_on_the_main_thread(cx: &mut TestAppContext) {
        use std::cell::Cell;

        thread_local! {
            static TOGGLES: Cell<usize> = const { Cell::new(0) };
        }
        fn nothing(_: &mut gpui::App) {}
        TOGGLES.set(0);
        cx.update(|cx| {
            registry::register_launcher_control(
                registry::LauncherControl {
                    show: nothing,
                    hide: nothing,
                    toggle: |_| TOGGLES.set(TOGGLES.get() + 1),
                    dismiss: nothing,
                    set_query: |_, _| {},
                    status: |_| unreachable!("a shortcut never asks for the status"),
                    snapshot: |_| unreachable!("a shortcut never asks for a snapshot"),
                },
                cx,
            );
        });
        let fake = Fake::new();
        let (main_thread, mut recorder) = MainThread::recording();
        let (services, _events) = services(&fake, main_thread);

        services.on_launcher_shortcut();
        assert_eq!(TOGGLES.get(), 0, "the call only posts");
        cx.update(|cx| recorder.run_pending(cx));
        assert_eq!(TOGGLES.get(), 1);
    }

    #[test]
    fn emit_reaches_the_models_broadcast() {
        let fake = Fake::new();
        let (main_thread, _recorder) = MainThread::recording();
        let (services, mut events) = services(&fake, main_thread);
        services.emit(HostEvent::GadgetStatusChanged);
        assert_eq!(events.try_recv(), Ok(HostEvent::GadgetStatusChanged));
    }
}
