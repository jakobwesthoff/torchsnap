// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures::executor::block_on;
use gpui::TestAppContext;
use torchsnap_platform::HotKey;
use torchsnap_platform::fake::Fake;

use super::*;
use crate::adapters::clipboard::PlatformClipboard;
use crate::bridge::main_thread::{BridgeError, Recorder};
use torchsnap_builtin_gadgets::ports::clipboard::SystemClipboard as _;
use torchsnap_gadget_services::clipboard_watch::ClipboardWatchService;

/// The adapter over a fake platform and a recording `MainThread`.
fn services(fake: &Fake, main_thread: MainThread) -> Arc<GpuiHostServices> {
    Arc::new(GpuiHostServices::new(
        main_thread,
        fake.platform(),
        Arc::new(HotkeyHandlers::default()),
        InteractionCounter::default(),
        crate::adapters::launchables::unused(&fake.platform()),
    ))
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
    fn reveal_path(&self, _: &Path, limit: &OpenLimit) -> torchsnap_platform::PlatformResult<()> {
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
    let launchables = crate::adapters::launchables::unused(&platform);
    let services = GpuiHostServices::new(
        main_thread,
        platform,
        Arc::new(HotkeyHandlers::default()),
        InteractionCounter::default(),
        launchables,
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
    let services = services(&Fake::new(), main_thread);

    let first = services.interaction_stamp().expect("the app keeps a count");
    let second = services.interaction_stamp().expect("the app keeps a count");

    assert_eq!((first.value, second.value), (1, 2));
    assert_eq!(services.interactions.current(), 2);
}

#[gpui::test]
fn the_effects_of_a_background_call_go_to_the_main_thread(cx: &mut TestAppContext) {
    let (main_thread, mut recorder) = MainThread::recording();
    let services = services(&Fake::new(), main_thread);

    services.apply_gadget_effects(
        &gid("calc"),
        None,
        vec![torchsnap_gadget_services::host_api::commands::types::Effect::Dismiss],
    );

    assert_eq!(recorder.received(), 0, "nothing runs on the calling thread");
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
}

fn registration(key: &str, accelerator: &str, presses: &Arc<AtomicUsize>) -> ShortcutRegistration {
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
    assert_eq!(fake.state().live_hotkeys().len(), 2);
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
                *record.lock().expect("no panics while held") = Some(std::thread::current().id());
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
        vec![registration("global_shortcut", "Alt+Space", &presses)],
    );
    assert_eq!(refused.keys().collect::<Vec<_>>(), ["global_shortcut"]);
}

thread_local! {
    static TOGGLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// An app whose launcher counts toggles and whose welcome is on its
/// last page when `ready`.
fn app_with_welcome(ready: bool, cx: &mut TestAppContext) {
    TOGGLES.set(0);
    let state = std::sync::Arc::<torchsnap_updates::welcome::WelcomeState>::default();
    if ready {
        state.ready_to_finish(true);
    }
    cx.update(|cx| {
        crate::welcome::init(state, cx);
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
fn check_for_updates_asks_the_main_thread_to_start_the_check(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let (main_thread, mut recorder) = MainThread::recording();
    let services = services(&fake, main_thread);

    services.check_for_updates();

    // The app has no update model here; the post is what the test pins.
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
}

#[gpui::test]
fn the_launcher_shortcut_toggles_the_launcher_before_the_last_welcome_page(
    cx: &mut TestAppContext,
) {
    app_with_welcome(false, cx);
    let fake = Fake::new();
    let (main_thread, mut recorder): (MainThread, Recorder) = MainThread::recording();
    let services = services(&fake, main_thread);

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
    let services = services(&fake, main_thread);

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
    let services = services(&fake, main_thread);
    let host: Arc<dyn HostServices> = services.clone();
    let registration = ShortcutRegistration {
        settings_key: "gadgets.app-torchsnap-clipboard-manager.shortcut.open-clipboard".into(),
        shortcut: "Alt+KeyV".parse::<HotKey>().expect("parses"),
        on_press: Arc::new(move || {
            torchsnap_base::best_effort::discard(
                host.write_clipboard(
                    vec![ClipContent::Text("copied by a gadget".to_owned())],
                    &WriteMarks::default(),
                ),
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
    assert_eq!(fake.clipboard_text().as_deref(), Some("copied by a gadget"));
}

#[test]
fn a_clipboard_watch_reports_each_copy_until_its_handle_is_dropped() {
    let fake = Fake::new();
    let (main_thread, _recorder) = MainThread::recording();
    let services = services(&fake, main_thread);
    let heard: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
    let into = Arc::clone(&heard);

    let watch = services
        .watch_clipboard(Box::new(move |change| {
            into.lock()
                .expect("not poisoned")
                .push(change.origin.source_app);
        }))
        .expect("the fake watches");
    fake.copy(torchsnap_platform::ClipboardChange {
        contents: Vec::new(),
        origin: torchsnap_platform::ContentOrigin {
            source_app: Some("com.example".to_owned()),
            ..Default::default()
        },
    });
    drop(watch);

    assert_eq!(
        *heard.lock().expect("not poisoned"),
        [Some("com.example".to_owned())]
    );
    assert!(fake.state().clipboard_watchers.is_empty());
}

#[test]
fn the_history_and_a_gadget_both_hear_of_a_copy() {
    let fake = Fake::new();
    let (main_thread, _recorder) = MainThread::recording();
    // The native history watches through its own port.
    let history = PlatformClipboard(fake.platform().clipboard);
    let (recorded, to_history) = std::sync::mpsc::channel();
    let _history_watch = history
        .watch(Box::new(move |change| {
            recorded.send(change).expect("the test listens");
        }))
        .expect("the fake watches");
    // A gadget subscribes to the service, which watches through the host.
    let service = ClipboardWatchService::new(services(&fake, main_thread));
    let (told, to_gadget) = std::sync::mpsc::channel();
    let subscription = service.subscribe(
        gid("listener"),
        None,
        Arc::new(move |number| {
            told.send(number).expect("the test listens");
        }),
    );
    // The service opens its watch on a thread of its own.
    let opened = std::time::Instant::now();
    while fake.state().clipboard_watchers.len() < 2 {
        assert!(opened.elapsed() < HANGING, "the watch opens");
        std::thread::yield_now();
    }

    fake.copy(torchsnap_platform::ClipboardChange {
        contents: vec![torchsnap_platform::ClipContent::Text("x".to_owned())],
        origin: torchsnap_platform::ContentOrigin::default(),
    });

    // The fake calls its watches before `copy` returns.
    assert!(to_history.try_recv().is_ok());
    assert!(to_gadget.try_recv().is_ok());
    drop(subscription);
}

/// Ends a test that hangs; never reached otherwise.
const HANGING: std::time::Duration = std::time::Duration::from_secs(10);

#[test]
fn a_clipboard_that_cannot_be_watched_keeps_the_platforms_error() {
    let fake = Fake::new();
    let (main_thread, _recorder) = MainThread::recording();
    let services = services(&fake, main_thread);
    fake.fail("Clipboard::watch");

    let error = services
        .watch_clipboard(Box::new(|_| {}))
        .map(drop)
        .expect_err("the watch fails");

    assert!(matches!(error, HostError::ClipboardWatch(_)));
    assert!(
        error.reported().contains("Clipboard::watch"),
        "{}",
        error.reported()
    );
}

/// The text a gadget and a log line carry is the platform's, as it was
/// before the host services returned `HostError`.
#[test]
fn a_failing_platform_service_keeps_its_cause_and_its_text() {
    let fake = Fake::new();
    let (main_thread, _recorder) = MainThread::recording();
    let services = services(&fake, main_thread);
    for operation in [
        "Opener::open_url",
        "Opener::open_path",
        "Opener::reveal_path",
        "Clipboard::write",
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
        services
            .write_clipboard(
                vec![ClipContent::Text("text".to_owned())],
                &WriteMarks::default(),
            )
            .expect_err("fails"),
    ];

    assert!(matches!(errors[0], HostError::OpenUrl(_)));
    assert!(matches!(errors[1], HostError::OpenPath(_)));
    assert!(matches!(errors[2], HostError::RevealPath(_)));
    assert!(matches!(errors[3], HostError::Clipboard(_)));
    for (error, operation) in errors.iter().zip([
        "Opener::open_url",
        "Opener::open_path",
        "Opener::reveal_path",
        "Clipboard::write",
    ]) {
        assert_eq!(
            error.reported(),
            format!("{operation} failed: set to fail by the test")
        );
        assert!(
            torchsnap_base::error::find_source::<PlatformError>(error).is_some(),
            "{}",
            torchsnap_base::error::Chain(error)
        );
    }
}

#[gpui::test]
fn register_shortcuts_on_the_main_thread_registers_directly(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.main_thread().install();
    let (main_thread, mut recorder) = MainThread::recording();
    let services = services(&fake, main_thread);
    let presses = Arc::new(AtomicUsize::new(0));

    let refused = services
        .register_shortcuts(vec![registration("global_shortcut", "Alt+Space", &presses)])
        .expect("the main thread answers itself");

    assert!(refused.is_empty());
    assert_eq!(fake.state().live_hotkeys().len(), 1);
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 0);
}

/// Without a refusal no shortcut shows a problem, and nothing logs a
/// registration that cannot work on such a platform.
#[gpui::test]
fn register_shortcuts_registers_nothing_where_the_app_has_no_global_shortcut(
    _cx: &mut TestAppContext,
) {
    let fake = Fake::new();
    fake.state().features.global_shortcut = false;
    fake.main_thread().install();
    let (main_thread, _recorder) = MainThread::recording();
    let services = services(&fake, main_thread);
    let presses = Arc::new(AtomicUsize::new(0));

    let refused = services
        .register_shortcuts(vec![registration("global_shortcut", "Alt+Space", &presses)])
        .expect("the host answers");

    assert!(refused.is_empty());
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
}

/// Settings shows the OS's reason, not the platform call's name.
#[gpui::test]
fn a_refused_shortcut_reports_the_reason_of_the_os(_cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.state()
        .refused_hotkeys
        .insert("global_shortcut".into(), "HotKey already registered".into());
    fake.main_thread().install();
    let (main_thread, _recorder) = MainThread::recording();
    let services = services(&fake, main_thread);
    let presses = Arc::new(AtomicUsize::new(0));

    let refused = services
        .register_shortcuts(vec![registration("global_shortcut", "Alt+Space", &presses)])
        .expect("the main thread answers itself");

    assert_eq!(
        refused.get("global_shortcut").map(ToString::to_string),
        Some("HotKey already registered".to_owned())
    );
}

/// A round that lands while a recording holds the shortcuts paused
/// reports the refusal of a shortcut that did not change, so Settings
/// keeps showing it until the resume judges it.
#[gpui::test]
fn a_round_during_a_recording_keeps_the_refusal_of_an_unchanged_shortcut(_cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.state()
        .refused_hotkeys
        .insert("global_shortcut".into(), "HotKey already registered".into());
    fake.main_thread().install();
    let (main_thread, _recorder) = MainThread::recording();
    let services = services(&fake, main_thread);
    let presses = Arc::new(AtomicUsize::new(0));
    let round = || {
        services
            .register_shortcuts(vec![registration("global_shortcut", "Alt+Space", &presses)])
            .expect("the main thread answers itself")
    };
    assert_eq!(round().len(), 1);
    fake.main_thread().hotkeys.pause().expect("fake pauses");

    let during_the_recording = round();

    assert_eq!(
        during_the_recording
            .get("global_shortcut")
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
    let services = services(&fake, main_thread);
    let presses = Arc::new(AtomicUsize::new(0));
    let registrations = vec![registration("global_shortcut", "Alt+Space", &presses)];

    let caller = std::thread::spawn(move || services.register_shortcuts(registrations));
    assert!(cx.update(|cx| recorder.run_next(cx)));

    let refused = caller
        .join()
        .expect("the caller did not panic")
        .expect("the main thread answered");
    assert!(refused.is_empty());
    assert_eq!(fake.state().live_hotkeys().len(), 1);
}

/// The bridge failure behind the `Err` of `register_shortcuts`.
fn bridge_failure(error: &HostError) -> BridgeError {
    *torchsnap_base::error::find_source::<BridgeError>(error)
        .expect("the host error carries the bridge failure")
}

#[gpui::test]
fn register_shortcuts_reports_a_closing_main_thread_as_one_error(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let (main_thread, mut recorder) = MainThread::recording();
    main_thread.begin_closing();
    let services = services(&fake, main_thread);
    let presses = Arc::new(AtomicUsize::new(0));
    let registrations = vec![
        registration("global_shortcut", "Alt+Space", &presses),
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
    let services = services(
        &fake,
        main_thread.with_timeout(std::time::Duration::from_millis(20)),
    );
    let presses = Arc::new(AtomicUsize::new(0));
    let registrations = vec![registration("global_shortcut", "Alt+Space", &presses)];

    let error = std::thread::spawn(move || services.register_shortcuts(registrations))
        .join()
        .expect("the caller did not panic")
        .expect_err("nobody drains the queue");

    assert_eq!(bridge_failure(&error), BridgeError::TimedOut);
    // The foreground reaches the closure only after the timeout and
    // skips it.
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
    assert!(fake.state().live_hotkeys().is_empty());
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
    let services = services(&fake, main_thread);

    services.show_settings(None);
    services.show_settings(Some(&gid("app-torchsnap-calculator")));
    assert!(opened.borrow().is_empty(), "the call only posts");
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 2);

    assert_eq!(
        *opened.borrow(),
        [
            OpenRequest::Settings { section: None },
            OpenRequest::Settings {
                section: Some("app-torchsnap-calculator".into())
            },
        ]
    );
}

#[gpui::test]
fn a_shortcuts_view_is_shown_from_the_main_thread(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let (main_thread, mut recorder) = MainThread::recording();
    let services = services(&fake, main_thread);

    services.show_launcher_with_gadget_view(
        &gid("app-torchsnap-calculator"),
        torchsnap_gadget_services::host_api::commands::types::ViewRequest::named("calc").query("2"),
    );

    // No launcher window exists here, so the view finds none to show
    // in and says so in the log; the post is what the test pins.
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
}

#[gpui::test]
fn show_devtools_asks_the_main_thread_to_open_the_console(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let (main_thread, mut recorder) = MainThread::recording();
    let services = services(&fake, main_thread);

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
    let services = services(&fake, main_thread);

    services.on_launcher_shortcut();
    assert_eq!(TOGGLES.get(), 0, "the call only posts");
    cx.update(|cx| recorder.run_pending(cx));
    assert_eq!(TOGGLES.get(), 1);
}

// =========================================================
// The file panel
// =========================================================

/// Asks for a file and lets the foreground show the panel, which the test
/// platform queues for the test to answer.
fn ask_for_a_file(
    cx: &mut TestAppContext,
) -> tokio::sync::oneshot::Receiver<torchsnap_gadget_services::host_api::host::PickedPath> {
    let (main_thread, mut recorder) = MainThread::recording();
    let services = services(&Fake::new(), main_thread);
    let panel = services.pick_file("Choose");
    assert_eq!(recorder.received(), 0, "nothing runs on the calling thread");
    assert_eq!(cx.update(|cx| recorder.run_pending(cx)), 1);
    panel
}

#[gpui::test]
fn the_file_panel_asks_for_one_file_and_no_folder(cx: &mut TestAppContext) {
    let _panel = ask_for_a_file(cx);

    assert!(cx.did_prompt_for_paths());
    let mut asked = None;
    cx.simulate_path_prompt_response(|options| {
        asked = Some((options.files, options.directories, options.multiple));
        None
    });
    assert_eq!(asked, Some((true, false, false)));
}

#[gpui::test]
fn the_path_the_user_chose_reaches_the_caller(cx: &mut TestAppContext) {
    let mut panel = ask_for_a_file(cx);

    cx.simulate_path_prompt_response(|_| Some(vec!["/home/jane/de-en.txt".into()]));
    cx.run_until_parked();

    let answer = panel.try_recv().expect("the answer arrived");
    assert_eq!(
        answer.expect("no error"),
        Some(std::path::PathBuf::from("/home/jane/de-en.txt"))
    );
}

#[gpui::test]
fn a_cancelled_panel_reaches_the_caller_as_no_path(cx: &mut TestAppContext) {
    let mut panel = ask_for_a_file(cx);

    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();

    let answer = panel.try_recv().expect("the answer arrived");
    assert_eq!(answer.expect("a cancel is no error"), None);
}

#[gpui::test]
fn a_caller_that_stopped_waiting_leaves_the_answer_to_nobody(cx: &mut TestAppContext) {
    let panel = ask_for_a_file(cx);
    drop(panel);

    cx.simulate_path_prompt_response(|_| Some(vec!["/home/jane/late.txt".into()]));
    cx.run_until_parked();
}

#[test]
fn launchables_are_listed_and_opened_by_the_id_of_the_list() {
    let fake = Fake::new();
    fake.state().settings_panes = vec![torchsnap_platform::SettingsPane {
        id: "network".to_owned(),
        name: "Network".to_owned(),
        keywords: Vec::new(),
        icon_source: "/panes/network".into(),
    }];
    let dir = tempfile::tempdir().expect("a temp dir");
    let platform = fake.platform();
    let launchables = Arc::new(PlatformLaunchables::new(
        &platform,
        Arc::new(torchsnap_gadget_services::images::icons::IconCache::new(
            dir.path().to_path_buf(),
        )),
    ));
    let (main_thread, _main) = MainThread::recording();
    let services = GpuiHostServices::new(
        main_thread,
        platform,
        Arc::new(HotkeyHandlers::default()),
        InteractionCounter::default(),
        launchables,
    );

    let receiver = services.start_list_launchables(LaunchableKind::SettingsPane, Box::new(|| {}));
    #[expect(
        clippy::disallowed_methods,
        reason = "a test thread may block until the list's thread answers"
    )]
    let listed = torchsnap_base::runtime::block_on(receiver)
        .expect("an answer")
        .expect("the platform lists");
    let [network] = listed.as_slice() else {
        panic!("one pane: {listed:?}");
    };

    assert!(services.launchable_icon(&network.icon).is_some());
    services
        .open_launchable(
            LaunchableKind::SettingsPane,
            &network.id,
            &HostOpenLimit::none(),
        )
        .expect("the pane opens");
    assert!(
        fake.calls()
            .contains(&"SystemSettings::open network".to_owned()),
        "{:?}",
        fake.calls()
    );
}
