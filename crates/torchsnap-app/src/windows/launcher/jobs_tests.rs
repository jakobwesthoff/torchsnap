// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the launcher's action and icon jobs run, and what happens to a
//! result that arrives after the launcher is gone.
//!
//! Two kinds of test. Those that prove a job left GPUI's executor use the
//! default pool, core's blocking pool: the test platform runs GPUI
//! background tasks on the test thread, so a thread id other than the
//! test's, or a panic that ends in the footer instead of the test, can
//! only come from a pool thread. The rest run the jobs on GPUI's test
//! executor, where the order of events is the test's.

use crate::ports::launcher::ResultSource;
use crate::test_support::hits;
use crate::test_support::ids::gid;
use crate::test_support::launcher::FakeLauncher;
use std::thread::ThreadId;
use torchsnap_ui_kit::Slot;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{TestAppContext, WindowHandle};
use torchsnap_base::error::SharedError;
use torchsnap_ui::theme::Theme;

use super::*;
use crate::ports::launcher::{Action, ActionAnswer, NothingRan, ViewRequest};
use crate::services::app_pool::AppPool;
use crate::services::launcher_jobs::LauncherJobs;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::test_support::gate::FullImagePool;
use crate::test_support::pools::run_deferred_jobs;
use crate::windows::launcher::bindings;
use crate::windows::launcher::icon_cache::IconState;
use crate::windows::launcher::lifecycle::LauncherServices;
use crate::windows::launcher::run_action::RunOutcome;

/// What a probe's `execute` does.
#[derive(Clone)]
enum Outcome {
    Return(ActionAnswer),
    Fail,
    Panic,
}

/// Where a call ran.
struct Seen {
    thread: ThreadId,
    has_runtime: bool,
}

/// A port that reports where its actions and icon reads run and answers an
/// action as told.
fn probe(outcome: Outcome) -> (Arc<FakeLauncher>, mpsc::UnboundedReceiver<Seen>) {
    let (seen, receiver) = mpsc::unbounded();
    (Arc::new(probe_to(outcome, seen)), receiver)
}

fn probe_to(outcome: Outcome, seen: mpsc::UnboundedSender<Seen>) -> FakeLauncher {
    let icons_seen = seen.clone();
    FakeLauncher::default()
        .executing(move |_| {
            report(&seen);
            match &outcome {
                Outcome::Return(answer) => Ok(answer.clone()),
                Outcome::Fail => Err(SharedError::msg("boom")),
                Outcome::Panic => panic!("the action exploded"),
            }
        })
        .reading_icons(move |_| {
            report(&icons_seen);
            None
        })
}

fn report(seen: &mpsc::UnboundedSender<Seen>) {
    let here = Seen {
        thread: std::thread::current().id(),
        has_runtime: tokio::runtime::Handle::try_current().is_ok(),
    };
    torchsnap_base::best_effort::discard(seen.unbounded_send(here), "the test may be done");
}

fn action_entry() -> SourcedEntry {
    SourcedEntry {
        source: gid("test"),
        id: "action".into(),
        title: "Action".into(),
        subtitle: None,
        icon: None,
        score: 1000,
        title_positions: Vec::new(),
        subtitle_positions: Vec::new(),
        actions: vec![Action::unlabeled(Slot::Primary)],
    }
}

/// The registry over `port`, with Reduce motion on so that dismissing
/// closes the window at once and a test can show another one.
/// `on_test_executor` picks GPUI's test executor for the jobs.
fn setup(port: Arc<FakeLauncher>, on_test_executor: bool, cx: &mut TestAppContext) {
    setup_with(
        port,
        |window| {
            if on_test_executor {
                window.on_test_executor()
            } else {
                window
            }
        },
        cx,
    );
}

/// `setup` with `tweak` applied to the launcher's globals before they
/// are installed.
fn setup_with(
    port: Arc<FakeLauncher>,
    tweak: impl FnOnce(LauncherServices) -> LauncherServices,
    cx: &mut TestAppContext,
) {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    cx.update(|cx| {
        cx.bind_keys(bindings(gpui::OperatingSystem::Mac, cx));
        Theme::set_reduce_motion(true, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = super::tests::test_settings(cx);
        let window = LauncherServices::without_gadgets(port, launcher_session, settings, cx);
        cx.set_global(tweak(window));
        registry::register::<Launcher>(cx);
    });
}

fn open(cx: &mut TestAppContext) -> WindowHandle<Launcher> {
    crate::shell::testing::open(OpenRequest::Launcher, cx).expect("the launcher opens");
    cx.update(|cx| lifecycle::launcher_window(cx).expect("the window is open"))
}

/// Starts the probe's action from the launcher in `handle`, without
/// letting the executor run anything. The action starts as a confirmed
/// or checked one does: the probe's row is in no result list.
fn start_action(handle: WindowHandle<Launcher>, cx: &mut TestAppContext) {
    run_action(handle, cx).detach();
}

/// [`start_action`], with what becomes of the action.
fn run_action(handle: WindowHandle<Launcher>, cx: &mut TestAppContext) -> Task<RunOutcome> {
    cx.update(|cx| {
        handle
            .update(cx, |launcher, window, cx| {
                launcher.execute(Runnable::row(&action_entry()), Slot::Primary, window, cx)
            })
            .expect("the window exists")
    })
}

/// Resolves when `ready` holds for the launcher after a notification.
fn when_launcher(
    handle: WindowHandle<Launcher>,
    ready: impl Fn(&Launcher) -> bool + 'static,
    cx: &mut TestAppContext,
) -> oneshot::Receiver<()> {
    let (sender, receiver) = oneshot::channel();
    let mut sender = Some(sender);
    let entity = cx.update(|cx| handle.root(cx).expect("the root view"));
    let subscription = cx.update(|cx| {
        cx.observe(&entity, move |launcher, cx| {
            if ready(launcher.read(cx))
                && let Some(sender) = sender.take()
            {
                torchsnap_base::best_effort::discard(sender.send(()), "the test may be done");
            }
        })
    });
    // The test ends with the window; the observation goes with it.
    std::mem::forget(subscription);
    receiver
}

/// `receiver`'s answer, or a panic after ten seconds of the test clock.
async fn within_ten_seconds<T>(
    receiver: oneshot::Receiver<T>,
    cx: &TestAppContext,
) -> Result<T, oneshot::Canceled> {
    let timer = cx.executor().timer(std::time::Duration::from_secs(10));
    match futures::future::select(receiver, timer).await {
        futures::future::Either::Left((answer, _)) => answer,
        futures::future::Either::Right(((), _)) => {
            panic!("no answer within ten seconds of the test clock")
        }
    }
}

// =========================================================
// Off GPUI's threads
// =========================================================

#[gpui::test]
async fn an_action_runs_on_a_pool_thread_with_a_runtime(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (port, mut seen) = probe(Outcome::Return(ActionAnswer::KeepOpen));
    setup(port, false, cx);
    let handle = open(cx);

    start_action(handle, cx);
    cx.run_until_parked();

    let seen = seen.next().await.expect("the port ran the action");
    assert_ne!(seen.thread, std::thread::current().id());
    assert!(seen.has_runtime, "core's `GadgetHost::execute` needs one");
}

#[gpui::test]
async fn a_panicking_action_shows_in_the_footer_instead_of_aborting(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (port, _seen) = probe(Outcome::Panic);
    setup(port, false, cx);
    let handle = open(cx);
    let failed = when_launcher(handle, |launcher| launcher.footer_line.is_some(), cx);

    start_action(handle, cx);
    cx.run_until_parked();
    failed.await.expect("the footer shows a failure");

    let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
    assert_eq!(
        footer.as_deref(),
        Some("Action: Could not run the action: a background task failed")
    );
}

#[gpui::test]
async fn a_panicking_icon_read_leaves_the_fallback_icon(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let port = FakeLauncher::default().reading_icons(|_| panic!("the icon read exploded"));
    setup(Arc::new(port), false, cx);
    let handle = open(cx);
    let icon = crate::test_support::icons::app_icon(std::path::Path::new("app.png"));
    let key = cx.update(|cx| {
        handle
            .update(cx, |_, window, _| {
                IconKey::new(icon.clone(), icon_pixel_size(window))
            })
            .expect("the window exists")
    });
    let failed = when_launcher(
        handle,
        {
            let key = key.clone();
            move |launcher| matches!(launcher.icons.peek(&key), Some(IconState::Failed))
        },
        cx,
    );

    let mut with_icon = action_entry();
    with_icon.icon = Some(icon);
    cx.update(|cx| {
        handle
            .update(cx, |launcher, _, cx| {
                launcher.results.apply_batch(
                    ResultSource::Gadget { id: gid("test") },
                    hits::answered(vec![with_icon]),
                    |_, _| true,
                );
                cx.notify();
            })
            .expect("the window exists");
    });
    cx.run_until_parked();
    failed.await.expect("the row falls back");
}

// =========================================================
// An image pool without room
// =========================================================

#[gpui::test]
async fn an_icon_the_pool_refused_is_requested_again_once_it_has_room(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::KeepOpen));
    let full = FullImagePool::new();
    let jobs = full.jobs(port.clone());
    setup_with(
        port.clone(),
        move |mut window| {
            window.jobs = jobs;
            window
        },
        cx,
    );
    let handle = open(cx);
    let icon = crate::test_support::icons::app_icon(std::path::Path::new("app.png"));
    let key = cx.update(|cx| {
        handle
            .update(cx, |_, window, _| {
                IconKey::new(icon.clone(), icon_pixel_size(window))
            })
            .expect("the window exists")
    });
    let mut with_icon = action_entry();
    with_icon.icon = Some(icon);

    cx.update(|cx| {
        handle
            .update(cx, |launcher, _, cx| {
                launcher.results.apply_batch(
                    ResultSource::Gadget { id: gid("test") },
                    hits::answered(vec![with_icon]),
                    |_, _| true,
                );
                cx.notify();
            })
            .expect("the window exists");
    });
    cx.run_until_parked();
    let state_after_refusal = cx.update(|cx| {
        let launcher = handle.read(cx).expect("open");
        matches!(launcher.icons.peek(&key), Some(IconState::Loading))
    });
    full.release().await;
    assert!(
        state_after_refusal,
        "a refusal was kept as a failed icon, which is never requested again"
    );
    let decoded = when_launcher(
        handle,
        {
            let key = key.clone();
            move |launcher| matches!(launcher.icons.peek(&key), Some(IconState::Failed))
        },
        cx,
    );
    cx.update(|cx| {
        handle
            .update(cx, |launcher, window, cx| {
                launcher.request_visible_icons(window, cx)
            })
            .expect("the window exists");
    });
    cx.run_until_parked();
    within_ten_seconds(decoded, cx)
        .await
        .expect("the icon is decoded now");

    assert_eq!(port.icon_reads(), 1);
}

#[gpui::test]
async fn a_row_that_leaves_the_view_drops_its_icon_task_and_loads_again_when_it_returns(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::KeepOpen));
    // Both threads are busy, so the icon job waits in the queue.
    let busy = FullImagePool::holding(2);
    let jobs = busy.jobs(port.clone());
    setup_with(
        port.clone(),
        move |mut window| {
            window.jobs = jobs;
            window
        },
        cx,
    );
    let handle = open(cx);
    let icon = crate::test_support::icons::app_icon(std::path::Path::new("app.png"));
    let key = cx.update(|cx| {
        handle
            .update(cx, |_, window, _| {
                IconKey::new(icon.clone(), icon_pixel_size(window))
            })
            .expect("the window exists")
    });
    let mut with_icon = action_entry();
    with_icon.icon = Some(icon);
    let show = |cx: &mut TestAppContext, entries: Vec<SourcedEntry>| {
        cx.update(|cx| {
            handle
                .update(cx, |launcher, _, cx| {
                    launcher.results.clear();
                    launcher.results.apply_batch(
                        ResultSource::Gadget { id: gid("test") },
                        hits::answered(entries),
                        |_, _| true,
                    );
                    cx.notify();
                })
                .expect("the window exists");
        });
        cx.run_until_parked();
    };
    let tasks = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let launcher = handle.read(cx).expect("open");
            (
                launcher.icon_tasks.len(),
                launcher.icons_to_ask_again.contains(&key),
            )
        })
    };

    show(cx, vec![with_icon.clone()]);
    assert_eq!(tasks(cx), (1, false), "the row in view loads its icon");

    show(cx, vec![action_entry()]);
    assert_eq!(
        tasks(cx),
        (0, true),
        "a row that left the view keeps no task and is asked for again"
    );

    show(cx, vec![with_icon]);
    assert_eq!(tasks(cx), (1, true), "the row that returned loads again");
    busy.release().await;
}

#[gpui::test]
async fn a_key_the_cache_evicted_leaves_the_ask_again_set_and_a_loading_one_stays(
    cx: &mut TestAppContext,
) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::KeepOpen));
    setup(port, true, cx);
    let handle = open(cx);

    let (evicted, loading) = cx.update(|cx| {
        handle
            .update(cx, |launcher, window, cx| {
                let size = icon_pixel_size(window);
                let evicted = IconKey::new(
                    crate::test_support::icons::app_icon(std::path::Path::new("gone.png")),
                    size,
                );
                let loading = IconKey::new(
                    crate::test_support::icons::app_icon(std::path::Path::new("left.png")),
                    size,
                );
                // `loading` is in the cache as loading with no task, as a
                // row that left the view is; `evicted` is not in the cache.
                launcher.icons.mark_loading(loading.clone());
                launcher.icons_to_ask_again.insert(evicted.clone());
                launcher.icons_to_ask_again.insert(loading.clone());
                launcher.request_visible_icons(window, cx);
                (evicted, loading)
            })
            .expect("the window exists")
    });

    cx.update(|cx| {
        let launcher = handle.read(cx).expect("open");
        assert!(
            !launcher.icons_to_ask_again.contains(&evicted),
            "a key the cache no longer holds stays in the set"
        );
        assert!(
            launcher.icons_to_ask_again.contains(&loading),
            "a loading key whose row left the view lost its entry"
        );
    });
}

// =========================================================
// A result after the launcher is gone
// =========================================================

fn is_visible(cx: &mut TestAppContext) -> bool {
    cx.update(|cx| lifecycle::is_visible(cx))
}

fn kept_query(cx: &mut TestAppContext) -> Option<String> {
    cx.update(|cx| {
        lifecycle::services(cx)
            .session
            .read(cx)
            .kept_query()
            .map(str::to_owned)
    })
}

fn type_into(handle: WindowHandle<Launcher>, text: &str, cx: &mut TestAppContext) {
    cx.update(|cx| {
        handle
            .update(cx, |launcher, window, cx| {
                launcher.set_query(text, window, cx)
            })
            .expect("the window exists");
    });
}

#[gpui::test]
fn a_dismiss_applies_while_its_launcher_is_live(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::Dismiss));
    setup(port, true, cx);
    let handle = open(cx);
    cx.update(|cx| {
        let kept = lifecycle::services(cx).session.clone();
        kept.update(cx, |session, cx| session.keep_query("kept".into(), cx));
    });

    start_action(handle, cx);
    cx.run_until_parked();

    assert!(!is_visible(cx));
    assert_eq!(kept_query(cx), None);
    assert_eq!(launcher_windows(cx), 0, "without a fade it goes at once");
}

/// The row can go between the key press and the job, as a new search drops
/// it in the host.
#[gpui::test]
fn an_action_that_ran_nothing_leaves_the_launcher_as_it_is(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::NothingRan(NothingRan::Gone)));
    setup(port, true, cx);
    let handle = open(cx);

    start_action(handle, cx);
    cx.run_until_parked();

    assert!(is_visible(cx));
    let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
    assert_eq!(footer, None);
}

fn launcher_windows(cx: &TestAppContext) -> usize {
    cx.windows()
        .iter()
        .filter(|window| window.downcast::<Launcher>().is_some())
        .count()
}

#[gpui::test]
fn an_action_that_dismisses_fades_the_launcher_out(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::Dismiss));
    setup(port, true, cx);
    with_the_fade_on(cx);
    let handle = open(cx);

    start_action(handle, cx);
    cx.run_until_parked();

    let fades = handle.update(cx, |_, window, cx| {
        torchsnap_ui::motion::fading_out(window, cx)
    });
    assert!(fades.expect("the window stays for its fade"));
}

#[gpui::test]
fn full_snow_slides_off_after_an_action_too(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::Dismiss));
    setup(port, true, cx);
    with_the_fade_on(cx);
    cx.update(|cx| {
        let settings = lifecycle::services(cx).settings.clone();
        let january = || {
            "2027-01-10T20:00:00+01:00[+01:00]"
                .parse()
                .expect("a valid time")
        };
        settings.update(cx, |settings, cx| {
            settings.set_raw("launcher_snow_slides", serde_json::json!(true), cx);
        });
        crate::windows::launcher::snow::init(settings, Arc::default(), january, cx);
    });
    let after_the_fade = |cx: &mut TestAppContext| {
        cx.executor()
            .advance_clock(crate::windows::launcher::window::FADE_OUT_DURATION * 2);
        cx.run_until_parked();
        launcher_windows(cx)
    };
    // The twelfth opening fills the card.
    for opening in 1..=12 {
        let handle = open(cx);
        start_action(handle, cx);
        cx.run_until_parked();
        let left = usize::from(opening == 12);
        assert_eq!(after_the_fade(cx), left, "opening {opening}");
    }
}

#[gpui::test]
fn a_late_dismiss_leaves_a_newer_launcher_alone(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::Dismiss));
    setup(port, true, cx);
    let first = open(cx);
    start_action(first, cx);
    // Nothing has run yet: the launcher goes away before its result.
    cx.update(lifecycle::dismiss);
    let second = open(cx);
    type_into(second, "typed", cx);

    cx.run_until_parked();

    assert!(is_visible(cx), "the newer launcher is still open");
    let query = cx.update(|cx| second.read(cx).expect("open").query.clone());
    assert_eq!(query, "typed");
}

#[gpui::test]
fn a_late_dismiss_does_not_wipe_the_query_a_hide_kept(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::Dismiss));
    setup(port, true, cx);
    let handle = open(cx);
    type_into(handle, "typed", cx);
    start_action(handle, cx);
    cx.update(lifecycle::hide);
    assert_eq!(kept_query(cx).as_deref(), Some("typed"));

    cx.run_until_parked();

    assert_eq!(kept_query(cx).as_deref(), Some("typed"));
}

/// With the fade on, a window that is shown again before its fade ends is
/// replaced by a new window.
fn with_the_fade_on(cx: &mut TestAppContext) {
    cx.update(|cx| Theme::set_reduce_motion(false, cx));
}

#[gpui::test]
fn a_late_dismiss_leaves_a_launcher_alone_that_replaced_its_fading_window(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::Dismiss));
    setup(port, true, cx);
    with_the_fade_on(cx);
    let handle = open(cx);
    type_into(handle, "typed", cx);
    start_action(handle, cx);
    // Nothing has run yet: the launcher hides and is shown again before
    // its result.
    cx.update(lifecycle::hide);
    cx.update(lifecycle::show);

    cx.run_until_parked();

    assert!(is_visible(cx), "the new launcher was dismissed");
    let replacement = open(cx);
    assert_ne!(replacement, handle, "the fading window came back");
    let query = cx.update(|cx| replacement.read(cx).expect("the new window").query.clone());
    assert_eq!(query, "typed");
}

#[gpui::test]
fn a_late_dismiss_leaves_the_query_typed_after_a_dismissed_launcher_was_replaced(
    cx: &mut TestAppContext,
) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::Dismiss));
    setup(port, true, cx);
    with_the_fade_on(cx);
    let handle = open(cx);
    start_action(handle, cx);
    cx.update(lifecycle::dismiss);
    cx.update(lifecycle::show);
    let replacement = open(cx);
    type_into(replacement, "new", cx);

    cx.run_until_parked();

    assert!(is_visible(cx), "the new launcher was dismissed");
    let query = cx.update(|cx| replacement.read(cx).expect("the new window").query.clone());
    assert_eq!(query, "new");
}

#[gpui::test]
fn a_late_dismiss_does_nothing_to_a_launcher_that_is_only_fading(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::Dismiss));
    setup(port, true, cx);
    with_the_fade_on(cx);
    let handle = open(cx);
    type_into(handle, "typed", cx);
    start_action(handle, cx);
    cx.update(lifecycle::hide);

    cx.run_until_parked();

    assert_eq!(kept_query(cx).as_deref(), Some("typed"));
}

fn opens_a_view() -> Outcome {
    Outcome::Return(ActionAnswer::OpenView(ViewRequest::named("history")))
}

#[gpui::test]
fn a_late_open_view_leaves_a_launcher_alone_that_was_dismissed_and_replaced(
    cx: &mut TestAppContext,
) {
    let (port, _seen) = probe(opens_a_view());
    setup(port.clone(), true, cx);
    with_the_fade_on(cx);
    let handle = open(cx);
    type_into(handle, "typed", cx);
    start_action(handle, cx);
    cx.update(lifecycle::dismiss);
    cx.update(lifecycle::show);

    cx.run_until_parked();

    assert_eq!(port.views_asked(), 0);
    let replacement = open(cx);
    let query = cx.update(|cx| replacement.read(cx).expect("the new window").query.clone());
    assert_eq!(query, "");
}

#[gpui::test]
fn a_late_open_view_leaves_what_was_typed_after_the_action(cx: &mut TestAppContext) {
    let (port, _seen) = probe(opens_a_view());
    setup(port.clone(), true, cx);
    let handle = open(cx);
    start_action(handle, cx);
    type_into(handle, "typed", cx);

    cx.run_until_parked();

    assert_eq!(port.views_asked(), 0);
    let query = cx.update(|cx| handle.read(cx).expect("open").query.clone());
    assert_eq!(query, "typed");
}

#[gpui::test]
fn an_open_view_of_the_latest_action_opens_the_view(cx: &mut TestAppContext) {
    let (port, _seen) = probe(opens_a_view());
    setup(port.clone(), true, cx);
    let handle = open(cx);
    start_action(handle, cx);

    cx.run_until_parked();

    assert_eq!(port.views_asked(), 1);
}

#[gpui::test]
fn a_footer_result_after_dismissal_is_dropped_without_panic(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Fail);
    setup(port, true, cx);
    let first = open(cx);
    start_action(first, cx);
    cx.update(lifecycle::dismiss);
    let second = open(cx);

    cx.run_until_parked();

    let footer = cx.update(|cx| second.read(cx).expect("open").footer_text());
    assert_eq!(footer, None);
}

// =========================================================
// What the caller of an action learns
// =========================================================

#[gpui::test]
async fn the_hosts_answer_reaches_the_caller(cx: &mut TestAppContext) {
    for answer in [
        ActionAnswer::KeepOpen,
        ActionAnswer::Dismiss,
        ActionAnswer::OpenView(ViewRequest::named("history")),
        ActionAnswer::NothingRan(NothingRan::Gone),
    ] {
        let (port, _seen) = probe(Outcome::Return(answer.clone()));
        setup(port, true, cx);
        let handle = open(cx);

        let outcome = run_action(handle, cx).await;

        assert_eq!(outcome, RunOutcome::Answered(answer));
    }
}

#[gpui::test]
async fn a_failure_reaches_the_caller_and_the_footer(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Fail);
    setup(port, true, cx);
    let handle = open(cx);

    let outcome = run_action(handle, cx).await;

    assert_eq!(outcome, RunOutcome::Failed("boom".to_owned()));
    let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
    assert_eq!(footer.as_deref(), Some("Action: boom"));
}

#[gpui::test]
async fn a_failure_reaches_the_caller_when_the_window_is_gone(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Fail);
    setup(port, true, cx);
    let handle = open(cx);

    let run = run_action(handle, cx);
    cx.update(lifecycle::dismiss);
    cx.run_until_parked();
    assert_eq!(launcher_windows(cx), 0);

    assert_eq!(run.await, RunOutcome::Failed("boom".to_owned()));
}

/// The window may close right after the key press. An action that waited
/// for the next turn of the executor would be lost with it.
#[gpui::test]
fn the_pool_has_the_job_before_the_run_returns(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::KeepOpen));
    let jobs = LauncherJobs::with_pools(
        port.clone(),
        AppPool::deferred().0,
        AppPool::test_executor().0,
    );
    setup_with(
        port.clone(),
        move |mut window| {
            window.jobs = jobs;
            window
        },
        cx,
    );
    let handle = open(cx);

    let _run = run_action(handle, cx);
    run_deferred_jobs();

    assert_eq!(port.executed().len(), 1);
}

#[gpui::test]
fn a_closed_launcher_starts_no_pending_icon_load(cx: &mut TestAppContext) {
    let (port, _seen) = probe(Outcome::Return(ActionAnswer::KeepOpen));
    setup(port.clone(), true, cx);
    let handle = open(cx);
    let mut with_icon = action_entry();
    with_icon.icon = Some(crate::test_support::icons::app_icon(std::path::Path::new(
        "app.png",
    )));
    cx.update(|cx| {
        handle
            .update(cx, |launcher, _, cx| {
                launcher.results.apply_batch(
                    ResultSource::Gadget { id: gid("test") },
                    hits::answered(vec![with_icon]),
                    |_, _| true,
                );
                cx.notify();
            })
            .expect("the window exists");
    });
    // The request is queued and not polled yet: the window goes first.
    cx.update(lifecycle::dismiss);

    cx.run_until_parked();

    assert_eq!(port.icon_reads(), 0);
}
