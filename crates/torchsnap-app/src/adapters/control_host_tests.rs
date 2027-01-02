// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Context, IntoElement, Render, TestAppContext, Window, WindowOptions, div};
use serde_json::json;
use torchsnap_gadget_manifest::EntryRef;
use torchsnap_platform::fake::Fake;

use super::*;
use crate::app::tray::tray_id;
use crate::bridge::main_thread::Recorder;
use crate::shell::spec::{Presentation, WindowSpec};
use crate::test_support::ids::gid;
use crate::test_support::launcher::idle_control;

/// A settings window stand-in that reports the section it was given.
struct Win {
    section: Option<String>,
}

impl Render for Win {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl WindowSpec for Win {
    const ID: WindowId = WindowId::Settings;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = Option<String>;

    fn params(request: OpenRequest) -> Option<Self::Params> {
        match request {
            OpenRequest::Settings { section } => Some(section),
            _ => None,
        }
    }
    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }
    fn build(section: Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { section }
    }
    fn reopen(&mut self, section: Self::Params, _: &mut Window, _: &mut Context<Self>) {
        self.section = section;
    }
    fn snapshot(&self, _: &App) -> Value {
        json!({ "section": self.section })
    }
}

/// A stand-in for a window without parameters: it registers under `$id`
/// and opens for the requests matching `$request`.
macro_rules! plain_window {
    ($name:ident, $id:expr, $request:pat) => {
        struct $name;

        impl Render for $name {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
            }
        }

        impl WindowSpec for $name {
            const ID: WindowId = $id;
            const PRESENTATION: Presentation = Presentation::Activate;
            type Params = ();

            fn params(request: OpenRequest) -> Option<()> {
                matches!(request, $request).then_some(())
            }
            fn options(_: &(), _: &App) -> WindowOptions {
                WindowOptions::default()
            }
            fn build(_: (), _: &mut Window, _: &mut Context<Self>) -> Self {
                Self
            }
            fn reopen(&mut self, _: (), _: &mut Window, _: &mut Context<Self>) {}
            fn snapshot(&self, _: &App) -> Value {
                Value::Null
            }
        }
    };
}

plain_window!(Shown, WindowId::Launcher, OpenRequest::Launcher);
plain_window!(Dev, WindowId::Console, OpenRequest::Console);

#[derive(Default)]
struct ShowCount(usize);

impl Global for ShowCount {}

fn counting_launcher() -> LauncherControl {
    LauncherControl {
        show: |cx| cx.default_global::<ShowCount>().0 += 1,
        ..idle_control()
    }
}

struct Rig {
    control: Arc<GpuiControl>,
    recorder: Recorder,
    tray_id: TrayId,
    _fake: Fake,
}

fn rig(cx: &mut TestAppContext) -> Rig {
    rig_with_timeout(cx, crate::bridge::main_thread::ASK_TIMEOUT)
}

/// A rig whose asks give up after `timeout`.
fn rig_with_timeout(cx: &mut TestAppContext, timeout: std::time::Duration) -> Rig {
    let fake = Fake::new();
    fake.main_thread().install();
    let (main_thread, recorder) = MainThread::recording();
    let main_thread = main_thread.with_timeout(timeout);
    let (control, tray_id) = cx.update(|cx| {
        cx.set_global(crate::shell::surface::Surface::gpui());
        let tray_id = tray_id(cx);
        let control = GpuiControl::new(
            main_thread,
            PathBuf::from("/tmp/control.sock"),
            PathBuf::from("/data"),
            tray_id.clone(),
            commands(cx),
        );
        (control, tray_id)
    });
    Rig {
        control: Arc::new(control),
        recorder,
        tray_id,
        _fake: fake,
    }
}

/// Calls `call` on another thread, as the control server does, and
/// answers its asks on this one until it returns.
fn serve<T: Send + 'static>(
    rig: &mut Rig,
    cx: &mut TestAppContext,
    call: impl FnOnce(&GpuiControl) -> T + Send + 'static,
) -> T {
    let control = rig.control.clone();
    let caller = std::thread::spawn(move || call(&control));
    serve_until_done(rig, cx, caller)
}

/// Answers the asks of `caller` on this thread until it returns.
fn serve_until_done<T>(
    rig: &mut Rig,
    cx: &mut TestAppContext,
    caller: std::thread::JoinHandle<T>,
) -> T {
    while !caller.is_finished() {
        cx.update(|cx| rig.recorder.run_pending(cx));
        cx.run_until_parked();
        std::thread::yield_now();
    }
    caller.join().expect("the caller did not panic")
}

#[gpui::test]
fn info_has_no_tray_id_before_the_tray_is_shown(cx: &mut TestAppContext) {
    let rig = rig(cx);
    assert_eq!(rig.control.info().expect("info answers").tray_id, None);
}

#[gpui::test]
fn info_reports_the_id_of_the_shown_tray(cx: &mut TestAppContext) {
    let rig = rig(cx);
    rig.tray_id.set(Some("tray-7".into()));
    assert_eq!(
        rig.control.info().expect("info answers").tray_id.as_deref(),
        Some("tray-7")
    );
}

#[gpui::test]
fn info_carries_the_git_hash_of_the_build(cx: &mut TestAppContext) {
    let info = rig(cx).control.info().expect("info answers");
    assert!(!info.build.git_hash.is_empty());
    assert_ne!(info.build.git_hash, "gpui", "the placeholder is gone");
    assert_eq!(info.build.version, env!("CARGO_PKG_VERSION"));
}

// ---- readiness ----

#[gpui::test]
fn status_before_the_launcher_is_registered_says_not_ready(cx: &mut TestAppContext) {
    let mut rig = rig(cx);

    let status = serve(&mut rig, cx, |control| control.status().expect("answers"));

    assert!(!status.ready);
    assert!(!status.visible);
}

#[gpui::test]
fn the_launcher_methods_before_registration_fail_with_a_state_error(cx: &mut TestAppContext) {
    let mut rig = rig(cx);

    let errors = serve(&mut rig, cx, |control| {
        [
            control.hide().expect_err("not ready"),
            control.toggle().expect_err("not ready"),
            control.dismiss().expect_err("not ready"),
            control.set_query("x").expect_err("not ready"),
            control.snapshot().expect_err("not ready"),
        ]
    });

    for error in errors {
        assert_eq!(error.code(), -1);
        assert!(error.message().contains("not ready"), "{}", error.message());
    }
}

#[gpui::test]
fn a_show_before_registration_is_answered_and_runs_once_the_launcher_registers(
    cx: &mut TestAppContext,
) {
    let mut rig = rig(cx);

    serve(&mut rig, cx, |control| {
        control.show().expect("a show queues instead of failing");
    });
    cx.update(|cx| {
        assert_eq!(cx.default_global::<ShowCount>().0, 0, "nothing to show yet");
        registry::register_launcher_control(counting_launcher(), cx);
        assert_eq!(cx.default_global::<ShowCount>().0, 1, "the queued show ran");
    });
}

#[gpui::test]
fn several_shows_before_registration_run_one_show(cx: &mut TestAppContext) {
    let mut rig = rig(cx);

    serve(&mut rig, cx, |control| {
        control.show().expect("queues");
        control.show().expect("queues");
    });
    cx.update(|cx| {
        registry::register_launcher_control(counting_launcher(), cx);
        assert_eq!(cx.default_global::<ShowCount>().0, 1);
    });
}

#[gpui::test]
fn a_show_after_registration_shows_at_once_and_queues_nothing(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(|cx| registry::register_launcher_control(counting_launcher(), cx));

    serve(&mut rig, cx, |control| control.show().expect("shows"));
    assert_eq!(cx.update(|cx| cx.default_global::<ShowCount>().0), 1);

    cx.update(|cx| registry::register_launcher_control(counting_launcher(), cx));
    assert_eq!(
        cx.update(|cx| cx.default_global::<ShowCount>().0),
        1,
        "registering again does not replay the show"
    );
}

#[gpui::test]
fn status_after_registration_is_the_launchers(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(|cx| {
        registry::register_launcher_control(
            LauncherControl {
                status: |_| StatusReport {
                    visible: true,
                    focused: false,
                    ready: true,
                },
                ..idle_control()
            },
            cx,
        );
    });

    let status = serve(&mut rig, cx, |control| control.status().expect("answers"));

    assert!(status.ready && status.visible);
}

// ---- acting in the launcher ----

#[gpui::test]
fn a_refused_key_says_what_did_not_work_and_why(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    let unready = serve(&mut rig, cx, |control| control.press_key("enter"));
    cx.update(|cx| {
        let launcher = LauncherControl {
            press_key: |_, _| {
                Err(ControlError::InvalidState {
                    message: "no key has this name".into(),
                })
            },
            ..idle_control()
        };
        registry::register_launcher_control(launcher, cx);
    });
    let unknown = serve(&mut rig, cx, |control| control.press_key("entr"));

    for (answer, message) in [
        (
            unready,
            "Could not press 'enter': the launcher is not ready yet",
        ),
        (unknown, "Could not press 'entr': no key has this name"),
    ] {
        let error = answer.expect_err("it is refused");
        assert_eq!(error.code(), -1);
        assert_eq!(error.message(), message);
    }
}

#[gpui::test]
fn a_key_reaches_the_launcher(cx: &mut TestAppContext) {
    #[derive(Default)]
    struct Pressed(Vec<String>);
    impl Global for Pressed {}
    let mut rig = rig(cx);
    cx.update(|cx| {
        let launcher = LauncherControl {
            press_key: |chord, cx| {
                cx.default_global::<Pressed>().0.push(chord.to_owned());
                Ok(())
            },
            ..idle_control()
        };
        registry::register_launcher_control(launcher, cx);
    });

    serve(&mut rig, cx, |control| control.press_key("cmd-enter")).expect("presses");

    assert_eq!(
        cx.update(|cx| cx.default_global::<Pressed>().0.clone()),
        ["cmd-enter"]
    );
}

fn a_row() -> EntryTarget {
    EntryTarget::Row(EntryRef::new(gid("notes"), "groceries".into()))
}

#[gpui::test]
fn a_refused_selection_says_what_did_not_work_and_why(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(|cx| {
        let launcher = LauncherControl {
            select: |target, _| {
                assert_eq!(*target, a_row());
                Err(ControlError::InvalidState {
                    message: "it is not in the launcher".into(),
                })
            },
            ..idle_control()
        };
        registry::register_launcher_control(launcher, cx);
    });

    let error = serve(&mut rig, cx, |control| control.select(&a_row())).expect_err("is refused");

    assert_eq!(error.code(), -1);
    assert_eq!(
        error.message(),
        "Could not select the entry: it is not in the launcher"
    );
}

/// A launcher whose actions end when the test drops or sends the answer.
#[derive(Default)]
struct RunningAction(Option<futures::channel::oneshot::Sender<RunReport>>);

impl Global for RunningAction {}

fn register_running_launcher(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let launcher = LauncherControl {
            run: |target, slot, cx| {
                assert_eq!((target, slot), (&a_row(), "primary"));
                let (sender, answer) = futures::channel::oneshot::channel();
                cx.set_global(RunningAction(Some(sender)));
                cx.spawn(async move |_| Ok(answer.await.expect("the action ends")))
            },
            ..idle_control()
        };
        registry::register_launcher_control(launcher, cx);
    });
}

fn end_action(cx: &mut TestAppContext) -> futures::channel::oneshot::Sender<RunReport> {
    cx.update(|cx| cx.global_mut::<RunningAction>().0.take())
        .expect("an action runs")
}

#[gpui::test]
fn run_answers_once_the_action_has_ended_past_the_timeout_of_an_ask(cx: &mut TestAppContext) {
    // No other ask succeeds with this timeout.
    let mut rig = rig_with_timeout(cx, std::time::Duration::ZERO);
    register_running_launcher(cx);
    let control = rig.control.clone();
    let caller = std::thread::spawn(move || control.run(&a_row(), "primary"));
    assert!(cx.update(|cx| rig.recorder.run_next(cx)));
    cx.run_until_parked();
    assert!(!caller.is_finished(), "the action still runs");

    end_action(cx)
        .send(RunReport::Dismissed)
        .expect("somebody waits");

    let report = serve_until_done(&mut rig, cx, caller).expect("the action ended");
    assert_eq!(report, RunReport::Dismissed);
}

#[gpui::test]
fn run_gives_up_an_action_that_does_not_end_and_leaves_nothing_behind(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    Arc::get_mut(&mut rig.control)
        .expect("nobody else holds the host yet")
        .run_timeout = std::time::Duration::from_millis(50);
    register_running_launcher(cx);

    let error = serve(&mut rig, cx, |control| control.run(&a_row(), "primary"))
        .expect_err("the action does not end");

    assert_eq!(error.code(), -4);
    assert_eq!(
        error.message(),
        "Could not learn what became of the action: it did not end in time"
    );
    // The late answer goes nowhere, and the task that waited for it ends.
    let action = end_action(cx);
    action.send(RunReport::KeptOpen).expect("the task waits");
    cx.run_until_parked();
}

#[gpui::test]
fn a_run_that_was_refused_says_what_did_not_work_and_why(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    let unready = serve(&mut rig, cx, |control| control.run(&a_row(), "primary"));
    cx.update(|cx| {
        let launcher = LauncherControl {
            run: |_, _, _| {
                gpui::Task::ready(Err(ControlError::InvalidState {
                    message: "it is not in the launcher".into(),
                }))
            },
            ..idle_control()
        };
        registry::register_launcher_control(launcher, cx);
    });
    let gone = serve(&mut rig, cx, |control| control.run(&a_row(), "primary"));

    for (answer, message) in [
        (
            unready,
            "Could not run the entry: the launcher is not ready yet",
        ),
        (gone, "Could not run the entry: it is not in the launcher"),
    ] {
        let error = answer.expect_err("it is refused");
        assert_eq!(error.code(), -1);
        assert_eq!(error.message(), message);
    }
}

// ---- shown count ----

#[gpui::test]
fn the_shown_count_follows_the_launcher_window_being_shown(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    assert_eq!(
        serve(&mut rig, cx, |control| control.shown_count()),
        Some(0)
    );
    // The launcher's own window type is not under test; any window
    // registered under its id is counted the same way.
    cx.update(registry::register::<Shown>);
    crate::shell::testing::open(OpenRequest::Launcher, cx).expect("opens");
    cx.update(|cx| registry::close(WindowId::Launcher, cx));
    cx.run_until_parked();
    crate::shell::testing::open(OpenRequest::Launcher, cx).expect("opens again");

    assert_eq!(
        serve(&mut rig, cx, |control| control.shown_count()),
        Some(2)
    );
}

// ---- window commands ----

#[gpui::test]
fn window_open_with_a_section_reaches_the_window_and_its_snapshot(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(registry::register::<Win>);

    let snapshot = serve(&mut rig, cx, |control| {
        control
            .window_open("settings", Some(&json!({"section": "gadgets"})))
            .expect("opens");
        control.window_snapshot("settings").expect("snapshot")
    });

    assert_eq!(snapshot, json!({"section": "gadgets"}));
}

#[gpui::test]
fn window_open_does_not_answer_before_the_window_exists(cx: &mut TestAppContext) {
    let mut rig = rig_with_timeout(cx, std::time::Duration::from_millis(50));
    cx.update(registry::register::<Win>);
    let control = rig.control.clone();
    let caller = std::thread::spawn(move || control.window_open("settings", None));

    // The ask starts the open; nothing lets the window be created.
    assert!(cx.update(|cx| rig.recorder.run_next(cx)));

    let error = caller
        .join()
        .expect("the caller did not panic")
        .expect_err("answered before the window existed");
    assert_eq!(error.code(), -4);
    cx.run_until_parked();
}

#[gpui::test]
fn window_open_of_a_window_closed_while_it_opens_is_a_state_error(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(registry::register::<Win>);
    let control = rig.control.clone();
    let caller = std::thread::spawn(move || control.window_open("settings", None));
    assert!(cx.update(|cx| rig.recorder.run_next(cx)));

    cx.update(|cx| registry::force_close(WindowId::Settings, cx));

    let error = serve_until_done(&mut rig, cx, caller).expect_err("the window never existed");
    assert_eq!(error.code(), -1);
    assert!(cx.windows().is_empty());
}

#[gpui::test]
fn a_window_list_the_main_thread_does_not_answer_is_an_unanswered_error(cx: &mut TestAppContext) {
    let rig = rig_with_timeout(cx, std::time::Duration::from_millis(50));
    let control = rig.control.clone();

    // Nothing serves the queue, so the ask runs out of time.
    let error = std::thread::spawn(move || control.windows())
        .join()
        .expect("the caller did not panic")
        .expect_err("nothing answered");

    assert_eq!(error.code(), -4);
}

#[gpui::test]
fn a_window_list_asked_of_a_closing_app_is_an_error(cx: &mut TestAppContext) {
    let rig = rig(cx);
    rig.control.main_thread.begin_closing();

    // The test's own thread is the queue's foreground, which refuses to
    // ask itself; the control server asks from another thread.
    let error = std::thread::scope(|scope| {
        scope
            .spawn(|| rig.control.windows())
            .join()
            .expect("the caller did not panic")
    })
    .expect_err("the app is shutting down");

    assert!(
        matches!(error, ControlError::Internal { ref message } if message.ends_with("the app is shutting down")),
        "{error:?}"
    );
}

/// The entry of `label` in a `windows` answer.
fn entry<'a>(windows: &'a [WindowInfo], label: &str) -> &'a WindowInfo {
    windows
        .iter()
        .find(|window| window.label == label)
        .unwrap_or_else(|| panic!("no entry for '{label}' in {windows:?}"))
}

#[gpui::test]
fn windows_lists_every_kind_and_marks_the_open_one(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(registry::register::<Win>);

    let mut windows = serve(&mut rig, cx, |control| {
        control.window_open("settings", None).expect("opens");
        control.windows().expect("answers")
    });

    // The order is the `windows` handler's business; the host lists
    // each kind once, under the label the API documents.
    windows.sort_by(|a, b| a.label.cmp(&b.label));
    assert_eq!(
        windows.iter().map(|w| w.label.as_str()).collect::<Vec<_>>(),
        ["devtools", "main", "settings", "update", "welcome"]
    );
    assert_eq!(
        windows
            .iter()
            .filter(|w| w.open)
            .map(|w| w.label.as_str())
            .collect::<Vec<_>>(),
        ["settings"]
    );
}

#[gpui::test]
fn every_open_window_is_marked_open(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(|cx| {
        registry::register::<Win>(cx);
        registry::register::<Shown>(cx);
        registry::register::<Dev>(cx);
    });

    let windows = serve(&mut rig, cx, |control| {
        control.window_open("settings", None).expect("opens");
        control.window_open("main", None).expect("opens");
        control.window_open("devtools", None).expect("opens");
        control.windows().expect("answers")
    });

    for label in ["settings", "main", "devtools"] {
        assert!(entry(&windows, label).open, "{label}");
    }
    for label in ["update", "welcome"] {
        assert!(!entry(&windows, label).open, "{label}");
    }
}

#[gpui::test]
fn a_closed_window_keeps_its_title_and_is_not_focused(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(registry::register::<Win>);

    let windows = serve(&mut rig, cx, |control| {
        control.window_open("settings", None).expect("opens");
        control.window_close("settings").expect("answers");
        control.windows().expect("answers")
    });

    let settings = entry(&windows, "settings");
    assert!(!settings.open);
    assert!(!settings.focused);
    assert_eq!(settings.title, "Torchsnap Settings");
    assert_eq!(entry(&windows, "update").title, "Software Update");
    assert_eq!(entry(&windows, "welcome").title, "Welcome to Torchsnap");
}

#[gpui::test]
fn window_close_reports_and_removes_the_window(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(registry::register::<Win>);

    let (closed, error) = serve(&mut rig, cx, |control| {
        control.window_open("settings", None).expect("opens");
        let closed = control.window_close("settings").expect("answers");
        (
            closed,
            control.window_snapshot("settings").expect_err("gone"),
        )
    });

    assert!(closed);
    assert!(error.message().contains("not open"), "{}", error.message());
}

#[gpui::test]
fn an_unknown_window_name_is_a_state_error(cx: &mut TestAppContext) {
    let mut rig = rig(cx);

    let errors = serve(&mut rig, cx, |control| {
        [
            control.window_open("nope", None).expect_err("unknown"),
            control.window_close("nope").expect_err("unknown"),
            control.window_snapshot("nope").expect_err("unknown"),
            control
                .window_screenshot("nope", Path::new("/tmp/x.png"))
                .expect_err("unknown"),
        ]
    });

    for error in errors {
        assert_eq!(error.code(), -1);
        assert!(error.message().contains("'nope'"), "{}", error.message());
    }
}

#[gpui::test]
fn opening_an_unregistered_window_is_a_state_error(cx: &mut TestAppContext) {
    let mut rig = rig(cx);

    let error = serve(&mut rig, cx, |control| {
        control
            .window_open("console", None)
            .expect_err("not registered")
    });

    assert_eq!(error.code(), -1);
}

#[cfg(not(feature = "window-screenshot"))]
#[gpui::test]
fn a_screenshot_without_the_renderer_names_the_feature(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(registry::register::<Win>);

    let error = serve(&mut rig, cx, |control| {
        control.window_open("settings", None).expect("opens");
        control
            .window_screenshot("settings", Path::new("/tmp/x.png"))
            .expect_err("no renderer")
    });

    assert!(
        error.message().contains("window-screenshot"),
        "{}",
        error.message()
    );
}

// ---- open requests ----

#[test]
fn only_settings_takes_a_section() {
    assert_eq!(
        open_request(WindowId::Settings, Some(&json!({"section": "gadgets"}))).expect("ok"),
        OpenRequest::Settings {
            section: Some("gadgets".into())
        }
    );
    for params in [None, Some(&json!({})), Some(&json!({"section": null}))] {
        assert_eq!(
            open_request(WindowId::Settings, params).expect("ok"),
            OpenRequest::Settings { section: None }
        );
    }
    assert_eq!(
        open_request(WindowId::Launcher, Some(&json!({"section": "x"}))).expect("ok"),
        OpenRequest::Launcher
    );
}

#[test]
fn a_section_that_is_not_a_string_is_refused() {
    let error = open_request(WindowId::Settings, Some(&json!({"section": 4})))
        .expect_err("a number names no section");

    assert!(error.message().contains("'section'"), "{}", error.message());
}

#[test]
fn every_window_has_an_open_request() {
    for (id, request) in [
        (WindowId::Launcher, OpenRequest::Launcher),
        (WindowId::Console, OpenRequest::Console),
        (WindowId::Update, OpenRequest::Update),
        (WindowId::Welcome, OpenRequest::Welcome),
    ] {
        assert_eq!(open_request(id, None).expect("ok"), request);
    }
}

// ---- commands added by models ----

#[gpui::test]
fn a_registered_command_runs_on_the_main_thread_with_its_params(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(|cx| {
        register_command(
            "update.status",
            |params, _cx| Ok(json!({"echo": params})),
            cx,
        );
    });

    let answer = serve(&mut rig, cx, |control| {
        control.command("update.status", &json!({"a": 1}))
    });

    assert_eq!(
        answer.expect("known").expect("ok"),
        json!({"echo": {"a": 1}})
    );
}

#[gpui::test]
fn a_failing_command_reaches_the_client_as_its_error(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(|cx| {
        register_command(
            "update.check",
            |_, _| {
                Err(ControlError::InvalidState {
                    message: "no feed".into(),
                })
            },
            cx,
        );
    });

    let answer = serve(&mut rig, cx, |control| {
        control.command("update.check", &Value::Null)
    });

    assert_eq!(
        answer.expect("known").expect_err("fails").message(),
        "no feed"
    );
}

#[gpui::test]
fn an_unregistered_command_is_unknown(cx: &mut TestAppContext) {
    let rig = rig(cx);

    assert!(
        rig.control
            .command("update.nothing", &Value::Null)
            .is_none()
    );
}

// =========================================================
// The view trace follows its two switches
// =========================================================

const CHANNEL_SETTING: &str = ControlChannelEnabled::KEY;
const TRACE_SETTING: &str = ControlChannelViewTrace::KEY;

/// Follows the switches from `initial` and hands back the notifier and the
/// recording states the follower applies, in order.
fn follower(initial: Switches) -> (SettingsNotifier, tokio::sync::mpsc::UnboundedReceiver<bool>) {
    let notifier = SettingsNotifier::new();
    let (told, values) = tokio::sync::mpsc::unbounded_channel();
    follow_settings(&notifier, initial, move |recording| {
        told.send(recording).expect("the test listens");
    });
    (notifier, values)
}

async fn next(values: &mut tokio::sync::mpsc::UnboundedReceiver<bool>) -> bool {
    tokio::time::timeout(std::time::Duration::from_secs(10), values.recv())
        .await
        .expect("the follower answers")
        .expect("the channel is open")
}

#[tokio::test]
async fn a_start_with_both_switches_on_records_from_the_start() {
    let (_notifier, mut values) = follower(Switches {
        channel: true,
        trace: true,
    });

    assert!(next(&mut values).await);
}

#[tokio::test]
async fn the_view_trace_records_only_while_both_switches_are_on() {
    let (notifier, mut values) = follower(Switches {
        channel: true,
        trace: false,
    });
    assert!(
        !next(&mut values).await,
        "the channel alone does not record"
    );

    for (key, on, recording) in [
        (TRACE_SETTING, true, true),
        (CHANNEL_SETTING, false, false),
        (TRACE_SETTING, false, false),
        (TRACE_SETTING, true, false),
        (CHANNEL_SETTING, true, true),
        (TRACE_SETTING, false, false),
    ] {
        notifier.notify(key, json!(on));
        assert_eq!(next(&mut values).await, recording, "{key} = {on}");
    }
}

// =========================================================
// view.trace
// =========================================================

#[gpui::test]
fn view_trace_answers_a_state_error_naming_its_switch_while_it_is_off(cx: &mut TestAppContext) {
    let rig = rig(cx);
    crate::logging::view_trace::set_enabled(false);

    let error = rig.control.view_trace(None).expect_err("the trace is off");

    assert_eq!(error.code(), -1);
    assert_eq!(
        error.message(),
        "the view trace is off; turn on View trace under Settings > Developer"
    );
}

#[gpui::test]
fn view_trace_answers_the_recorded_steps_while_it_is_on(cx: &mut TestAppContext) {
    let rig = rig(cx);
    crate::logging::view_trace::set_enabled(true);
    crate::logging::view_trace::record(
        crate::logging::view_trace::Step::TextChanged,
        crate::logging::view_trace::Detail::default,
    );

    let answer = rig.control.view_trace(None);
    crate::logging::view_trace::set_enabled(false);

    assert_eq!(answer.expect("the trace is on").events.len(), 1);
}

// =========================================================
// A window that is off
// =========================================================

/// A console that its setting keeps from opening.
struct SwitchedOff;

impl Render for SwitchedOff {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl WindowSpec for SwitchedOff {
    const ID: WindowId = WindowId::Console;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<()> {
        matches!(request, OpenRequest::Console).then_some(())
    }
    fn unavailable(_: &App) -> Option<String> {
        Some("the developer console is off".to_owned())
    }
    fn options(_: &(), _: &App) -> WindowOptions {
        WindowOptions::default()
    }
    fn build(_: (), _: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }
    fn reopen(&mut self, _: (), _: &mut Window, _: &mut Context<Self>) {}
    fn snapshot(&self, _: &App) -> Value {
        Value::Null
    }
}

/// A setting that is off answers `-1` on every method, as `view.trace`
/// does while its switch is off.
#[gpui::test]
fn opening_a_window_whose_setting_is_off_is_a_state_error(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    cx.update(registry::register::<SwitchedOff>);

    let error = serve(&mut rig, cx, |control| {
        control.window_open("console", None).expect_err("off")
    });

    assert_eq!(error.code(), -1);
    assert!(
        error.message().ends_with("the developer console is off"),
        "{}",
        error.message()
    );
    assert!(cx.windows().is_empty());
}
