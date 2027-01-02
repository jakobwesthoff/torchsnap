// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update window's tests: every button
//! over the fake update port, the keys, the notes, the link and download
//! calls, release after close, tab order and the fixed size.

use std::sync::Arc;

use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use torchsnap_base::error::SharedError;
use torchsnap_platform::Opener;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::theme::Metrics;
use torchsnap_updates::backend::InstallError;
use torchsnap_updates::download::DownloadError;
use torchsnap_updates::location::LocationProblem;
use torchsnap_updates::release_notes::ReleaseNotes;
use torchsnap_updates::state::{Available, FailedStep, InstallOutcome, Phase};

use super::*;
use crate::app::app_state::AppState;
use crate::shell::spec::{OpenRequest, WindowSpec};
use crate::shell::testing;
use crate::test_support::update::{FakeUpdate, install_model};
use crate::windows::update::{MINIMUM_SIZE, WINDOW_SIZE, init_with, keys};

const DOWNLOAD_URL: &str = "https://example.invalid/Torchsnap.dmg";

fn release(version: &str, date: Option<&str>, notes: &str) -> ReleaseNotes {
    ReleaseNotes {
        version: version.into(),
        date: date.map(Into::into),
        notes: notes.into(),
    }
}

fn failed(step: FailedStep, message: &str) -> Phase {
    Phase::Failed {
        step,
        error: SharedError::from(anyhow::anyhow!("{message}")),
        download_url: step.retries_install().then(|| DOWNLOAD_URL.into()),
    }
}

fn offer(problem: Option<LocationProblem>, gadgets: usize) -> Phase {
    Phase::Available(Available {
        installed: "0.16.0".into(),
        version: "0.18.0".into(),
        releases: vec![
            release("0.18.0", Some("2026-12-01"), "### Added\n\n- A new gadget."),
            release("0.17.0", None, "### Fixed\n\n- A crash."),
        ],
        pending_gadget_changes: gadgets,
        location_problem: problem,
        download_url: DOWNLOAD_URL.into(),
    })
}

struct Rig {
    fake: Arc<FakeUpdate>,
    platform: Fake,
}

/// The app over a fake update port and the platform fakes, with the
/// window registered but not open.
fn app(phase: Phase, cx: &mut TestAppContext) -> Rig {
    let platform = Fake::new();
    let opener = platform.platform().opener;
    app_on(
        phase,
        platform,
        opener,
        crate::services::app_pool::AppPool::test_executor(),
        cx,
    )
}

/// `app` with `opener` in place of the platform fake's, calls on core's
/// pool so that they leave the test thread.
fn app_with_opener(
    phase: Phase,
    platform: Fake,
    opener: Arc<dyn Opener>,
    cx: &mut TestAppContext,
) -> Rig {
    app_on(
        phase,
        platform,
        opener,
        crate::services::app_pool::AppPool::core(),
        cx,
    )
}

fn app_on(
    phase: Phase,
    platform: Fake,
    opener: Arc<dyn Opener>,
    pool: crate::services::app_pool::AppPool,
    cx: &mut TestAppContext,
) -> Rig {
    let fake = FakeUpdate::new(phase);
    let state_platform = platform.platform();
    cx.update(|cx| {
        cx.set_global(pool);
        cx.set_global(crate::shell::surface::Surface::gpui());
        cx.set_global(AppState::new(state_platform));
        install_model(&fake, cx);
        init_with(opener, cx);
        cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
    });
    Rig { fake, platform }
}

/// A test app that lays text out with the window's fonts and the system's
/// shaping, for a test of what fits where. The text system of the other
/// tests makes its glyph widths up.
fn with_real_glyphs() -> TestAppContext {
    let cx = TestAppContext::build_with_text_system(
        gpui::TestDispatcher::new(0),
        None,
        torchsnap_ui::test_support::screenshot::text_system(),
    );
    cx.update(|cx| torchsnap_ui::assets::load_fonts(cx).expect("the crate ships its fonts"));
    cx
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<UpdateWindow>, VisualTestContext) {
    testing::open(OpenRequest::Update, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<UpdateWindow>(cx))
        .expect("the window is open");
    let visual = VisualTestContext::from_window(handle.into(), cx);
    visual.run_until_parked();
    (handle, visual)
}

fn is_open(cx: &mut TestAppContext) -> bool {
    cx.update(|cx| registry::is_open(WindowId::Update, cx))
}

fn snapshot(handle: WindowHandle<UpdateWindow>, cx: &mut VisualTestContext) -> serde_json::Value {
    handle
        .read_with(cx, |window, cx| window.snapshot(cx))
        .expect("the window is open")
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

// =========================================================
// What each phase shows
// =========================================================

#[gpui::test]
fn each_phase_shows_its_title_and_buttons(cx: &mut TestAppContext) {
    let rig = app(Phase::Idle, cx);
    let (handle, mut cx) = open(cx);
    let cases = [
        (Phase::Idle, "Check for Updates", vec!["Close", "Check Now"]),
        (Phase::Checking, "Checking for updates...", vec!["Close"]),
        (
            Phase::UpToDate {
                installed: "0.16.0".into(),
            },
            "You're up to date",
            vec!["OK"],
        ),
        (
            offer(None, 0),
            "Torchsnap 0.18.0 is available",
            vec![
                "Skip This Version",
                "Later",
                "Download in Browser",
                "Install and Restart",
            ],
        ),
        (
            offer(Some(LocationProblem::NoInstaller), 0),
            "Torchsnap 0.18.0 is available",
            vec!["Skip This Version", "Later", "Download in Browser"],
        ),
        (
            Phase::Unsupported {
                version: "0.18.0".into(),
                needs_macos: "14.0".into(),
            },
            "Torchsnap 0.18.0 needs macOS 14.0",
            vec!["OK"],
        ),
        (
            Phase::Downloading {
                version: "0.18.0".into(),
                downloaded: 10,
                total: Some(100),
            },
            "Downloading Torchsnap 0.18.0",
            vec![],
        ),
        (
            Phase::Installing {
                version: "0.18.0".into(),
            },
            "Installing Torchsnap 0.18.0",
            vec![],
        ),
        (
            failed(FailedStep::Check, "no network"),
            "The update check did not work",
            vec!["Close", "Try Again"],
        ),
        (
            failed(FailedStep::Download, "connection reset"),
            "The download did not work",
            vec!["Close", "Download in Browser", "Try Again"],
        ),
        (
            failed(FailedStep::Relaunch, "did not restart"),
            "The update is installed, but Torchsnap did not restart",
            vec!["Close", "Try Again"],
        ),
    ];
    for (phase, title, buttons) in cases {
        rig.fake.announce_phase(phase);
        cx.run_until_parked();
        let snapshot = snapshot(handle, &mut cx);
        assert_eq!(snapshot["title"], title);
        assert_eq!(snapshot["choices"], serde_json::json!(buttons));
        assert!(cx.debug_bounds("update-title").is_some(), "{title}");
    }
}

#[gpui::test]
fn an_offer_lists_every_release_with_its_date_and_the_gadget_hint(cx: &mut TestAppContext) {
    app(offer(None, 2), cx);
    let (handle, mut cx) = open(cx);
    assert_eq!(snapshot(handle, &mut cx)["releases"], 2);
    assert!(cx.debug_bounds("update-release-0").is_some());
    assert!(cx.debug_bounds("update-release-1").is_some());
    assert!(cx.debug_bounds("update-hint").is_some(), "2 gadget changes");
    let heading = handle
        .read_with(&cx, |window, cx| {
            window.model.read(cx).notes()[0].heading.clone()
        })
        .expect("open");
    assert_eq!(heading, "0.18.0 (2026-12-01)");
}

#[gpui::test]
fn an_offer_without_pending_changes_shows_no_hint(cx: &mut TestAppContext) {
    app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    assert!(cx.debug_bounds("update-hint").is_none());
}

#[gpui::test]
fn a_download_shows_a_percent_and_without_a_length_the_megabytes(cx: &mut TestAppContext) {
    let rig = app(
        Phase::Downloading {
            version: "0.18.0".into(),
            downloaded: 420,
            total: Some(1000),
        },
        cx,
    );
    let (handle, mut cx) = open(cx);
    assert!(cx.debug_bounds("update-progress").is_some());
    assert_eq!(snapshot(handle, &mut cx)["progress"], "42%");
    rig.fake.announce_phase(Phase::Downloading {
        version: "0.18.0".into(),
        downloaded: 5_000_000,
        total: None,
    });
    cx.run_until_parked();
    assert_eq!(snapshot(handle, &mut cx)["progress"], "5.0 MB");
}

#[gpui::test]
fn a_new_offer_replaces_the_notes_and_leaving_the_offer_drops_them(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    let (handle, mut cx) = open(cx);
    rig.fake.announce_phase(Phase::Available(Available {
        installed: "0.16.0".into(),
        version: "0.19.0".into(),
        releases: vec![release("0.19.0", None, "- One.")],
        pending_gadget_changes: 0,
        location_problem: None,
        download_url: DOWNLOAD_URL.into(),
    }));
    cx.run_until_parked();
    assert_eq!(snapshot(handle, &mut cx)["releases"], 1);
    rig.fake.announce_phase(Phase::Checking);
    cx.run_until_parked();
    assert_eq!(snapshot(handle, &mut cx)["releases"], 0);
}

// =========================================================
// The notes outlive the offer
// =========================================================

const NOTES_SELECTORS: [&str; 2] = ["update-notes", "update-release-0"];

/// The window on an offer, then on `phase`, the way an install moves it.
fn after_an_offer(
    phase: Phase,
    cx: &mut TestAppContext,
) -> (WindowHandle<UpdateWindow>, VisualTestContext) {
    let rig = app(offer(None, 0), cx);
    let (handle, cx) = open(cx);
    rig.fake.announce_phase(phase);
    cx.run_until_parked();
    (handle, cx)
}

fn assert_notes_below(cx: &mut VisualTestContext, above: &'static str) {
    for selector in NOTES_SELECTORS {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    let above = cx.debug_bounds(above).expect(above);
    let notes = cx.debug_bounds("update-notes").expect("the notes area");
    assert!(notes.top() >= above.bottom(), "{notes:?} below {above:?}");
    assert!(f32::from(notes.size.height) > 100.0, "{notes:?}");
}

#[gpui::test]
fn a_download_shows_the_notes_below_its_progress(cx: &mut TestAppContext) {
    let (_, mut cx) = after_an_offer(
        Phase::Downloading {
            version: "0.18.0".into(),
            downloaded: 10,
            total: Some(100),
        },
        cx,
    );
    assert_notes_below(&mut cx, "update-progress");
    assert!(cx.debug_bounds("copy-idle").is_some(), "Copy release notes");
}

#[gpui::test]
fn an_install_shows_the_notes_below_its_bar(cx: &mut TestAppContext) {
    let (handle, mut cx) = after_an_offer(
        Phase::Installing {
            version: "0.18.0".into(),
        },
        cx,
    );
    assert_eq!(snapshot(handle, &mut cx)["state"], "installing");
    for selector in NOTES_SELECTORS {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    assert!(cx.debug_bounds("copy-idle").is_some(), "Copy release notes");
}

#[gpui::test]
fn a_failed_download_shows_the_notes_below_the_failure(cx: &mut TestAppContext) {
    let (_, mut cx) = after_an_offer(failed(FailedStep::Download, "connection reset"), cx);
    assert_notes_below(&mut cx, "update-failure");
}

#[gpui::test]
fn phases_without_an_offer_show_no_notes(cx: &mut TestAppContext) {
    let rig = app(
        Phase::Downloading {
            version: "0.18.0".into(),
            downloaded: 10,
            total: Some(100),
        },
        cx,
    );
    let (_, mut cx) = open(cx);
    let cases = [
        Phase::Downloading {
            version: "0.18.0".into(),
            downloaded: 10,
            total: Some(100),
        },
        Phase::Installing {
            version: "0.18.0".into(),
        },
        failed(FailedStep::Download, "connection reset"),
        failed(FailedStep::Check, "no network"),
    ];
    for phase in cases {
        rig.fake.announce_phase(phase.clone());
        cx.run_until_parked();
        for selector in NOTES_SELECTORS {
            assert!(
                cx.debug_bounds(selector).is_none(),
                "{selector} in {phase:?}"
            );
        }
    }
}

#[gpui::test]
fn a_failed_check_after_an_offer_shows_no_notes(cx: &mut TestAppContext) {
    let (_, mut cx) = after_an_offer(failed(FailedStep::Check, "no network"), cx);
    for selector in NOTES_SELECTORS {
        assert!(cx.debug_bounds(selector).is_none(), "{selector}");
    }
    assert!(cx.debug_bounds("update-failure").is_some());
}

// =========================================================
// Buttons
// =========================================================

#[gpui::test]
fn check_now_and_try_again_start_a_manual_check(cx: &mut TestAppContext) {
    let rig = app(Phase::Idle, cx);
    let (_, mut cx) = open(cx);
    click(&mut cx, "update-choice-check-now");
    rig.fake
        .announce_phase(failed(FailedStep::Check, "no network"));
    cx.run_until_parked();
    click(&mut cx, "update-choice-retry");
    assert_eq!(rig.fake.calls(), ["check Manual", "check Manual"]);
    assert!(is_open(&mut cx), "a check keeps the window");
}

#[gpui::test]
fn try_again_after_a_failed_download_installs_again_instead_of_checking(cx: &mut TestAppContext) {
    let rig = app(
        failed(FailedStep::Download, "Could not reach github.com."),
        cx,
    );
    let (_, mut cx) = open(cx);
    click(&mut cx, "update-choice-retry");
    assert_eq!(rig.fake.calls(), ["install"]);
    assert!(is_open(&mut cx), "the install keeps the window");
}

#[gpui::test]
fn try_again_after_a_failed_relaunch_checks_again(cx: &mut TestAppContext) {
    let rig = app(failed(FailedStep::Relaunch, "did not restart"), cx);
    let (_, mut cx) = open(cx);
    click(&mut cx, "update-choice-retry");
    assert_eq!(rig.fake.calls(), ["check Manual"]);
}

#[gpui::test]
fn install_asks_the_model_to_install_and_keeps_the_window(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    rig.fake.set_install_outcome(InstallOutcome::Failed);
    let (_, mut cx) = open(cx);
    click(&mut cx, "update-choice-install");
    assert_eq!(rig.fake.calls(), ["install"]);
    assert!(is_open(&mut cx));
}

#[gpui::test]
fn a_failed_install_stays_on_the_failure_with_a_retry(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    let (handle, mut cx) = open(cx);
    click(&mut cx, "update-choice-install");
    rig.fake
        .announce_phase(failed(FailedStep::Download, "Could not reach github.com."));
    cx.run_until_parked();
    let snapshot = snapshot(handle, &mut cx);
    assert_eq!(snapshot["state"], "failed");
    assert_eq!(snapshot["step"], "download");
    assert_eq!(snapshot["primary"], "Try Again");
    assert!(cx.debug_bounds("update-failure").is_some());
}

#[gpui::test]
fn skip_this_version_skips_and_closes(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    click(&mut cx, "update-choice-skip");
    let mut calls = rig.fake.calls();
    calls.sort();
    assert_eq!(
        calls,
        ["skip", "window_closed"],
        "the order of the two is free"
    );
    assert!(!is_open(&mut cx));
}

#[gpui::test]
fn later_closes_and_tells_the_model_so_the_offer_stays(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    let model = cx.update(|_, cx| crate::app::update::model(cx));
    click(&mut cx, "update-choice-later");
    assert!(!is_open(&mut cx));
    assert_eq!(rig.fake.calls(), ["window_closed"]);
    assert_eq!(
        model.read_with(&cx, |model, _| model.phase().clone()),
        offer(None, 0),
        "the offer stays"
    );
}

#[gpui::test]
fn ok_closes_the_window(cx: &mut TestAppContext) {
    let rig = app(
        Phase::UpToDate {
            installed: "0.16.0".into(),
        },
        cx,
    );
    let (_, mut cx) = open(cx);
    click(&mut cx, "update-choice-ok");
    assert!(!is_open(&mut cx));
    assert_eq!(rig.fake.calls(), ["window_closed"]);
}

#[gpui::test]
fn closing_during_a_download_keeps_the_phase_and_the_work(cx: &mut TestAppContext) {
    let downloading = Phase::Downloading {
        version: "0.18.0".into(),
        downloaded: 10,
        total: Some(100),
    };
    let rig = app(downloading.clone(), cx);
    let (_, mut cx) = open(cx);
    let model = cx.update(|_, cx| crate::app::update::model(cx));
    cx.update(|_, cx| cx.defer(|cx| _ = registry::close(WindowId::Update, cx)));
    cx.run_until_parked();
    assert!(!is_open(&mut cx));
    assert_eq!(rig.fake.calls(), ["window_closed"], "no cancel, no check");
    assert_eq!(
        model.read_with(&cx, |model, _| model.phase().clone()),
        downloading
    );
}

// =========================================================
// Downloading by hand and links
// =========================================================

#[gpui::test]
fn a_copy_that_cannot_update_offers_the_download_and_the_reason(cx: &mut TestAppContext) {
    let rig = app(offer(Some(LocationProblem::Translocated), 3), cx);
    let (handle, mut cx) = open(cx);
    assert_eq!(snapshot(handle, &mut cx)["primary"], "Download in Browser");
    assert!(cx.debug_bounds("update-choice-install").is_none());
    assert!(
        cx.debug_bounds("update-hint").is_some(),
        "the location reason"
    );
    click(&mut cx, "update-choice-download");
    assert!(
        rig.platform
            .calls()
            .contains(&format!("Opener::open_url {DOWNLOAD_URL}"))
    );
    assert!(is_open(&mut cx), "the download leaves the window");
}

#[gpui::test]
fn an_offer_that_can_install_also_downloads_in_the_browser(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    let (handle, mut cx) = open(cx);
    assert_eq!(snapshot(handle, &mut cx)["primary"], "Install and Restart");
    click(&mut cx, "update-choice-download");
    assert_eq!(
        rig.platform.calls(),
        [format!("Opener::open_url {DOWNLOAD_URL}")]
    );
    assert!(rig.fake.calls().is_empty(), "nothing installs or closes");
    assert!(is_open(&mut cx), "the download leaves the window");
}

#[gpui::test]
fn a_failed_install_downloads_in_the_browser(cx: &mut TestAppContext) {
    let rig = app(failed(FailedStep::Verify, "bad signature"), cx);
    let (_, mut cx) = open(cx);
    click(&mut cx, "update-choice-download");
    assert_eq!(
        rig.platform.calls(),
        [format!("Opener::open_url {DOWNLOAD_URL}")]
    );
    assert!(rig.fake.calls().is_empty(), "nothing installs or closes");
    assert!(is_open(&mut cx), "the download leaves the window");
}

#[test]
fn skip_and_later_stand_at_the_left_and_the_downloads_at_the_right() {
    let cx = &mut with_real_glyphs();
    let rig = app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    for phase in [offer(None, 0), offer(Some(LocationProblem::NoInstaller), 0)] {
        rig.fake.announce_phase(phase);
        cx.run_until_parked();
        let mut bounds = |selector: &'static str| cx.debug_bounds(selector).expect(selector);
        let skip = bounds("update-choice-skip");
        let later = bounds("update-choice-later");
        let download = bounds("update-choice-download");
        assert_eq!(f32::from(skip.left()), 24.0, "the window's padding");
        assert_eq!(f32::from(later.left() - skip.right()), 8.0);
        assert!(
            f32::from(download.left() - later.right()) > 8.0,
            "{download:?} stands apart from {later:?}"
        );
    }
}

#[gpui::test]
fn a_failing_opener_is_survived(cx: &mut TestAppContext) {
    let rig = app(offer(Some(LocationProblem::DiskImage), 0), cx);
    rig.platform.fail("Opener::open_url");
    let (_, mut cx) = open(cx);
    click(&mut cx, "update-choice-download");
    assert!(is_open(&mut cx));
}

#[gpui::test]
async fn the_download_reaches_the_opener_off_the_test_thread(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let (probe, mut seen) = ProbeOpener::new(false);
    app_with_opener(
        offer(Some(LocationProblem::DiskImage), 0),
        Fake::new(),
        probe,
        cx,
    );
    let (_, mut cx) = open(cx);

    click(&mut cx, "update-choice-download");
    let thread = seen.next().await.expect("the opener ran");
    cx.run_until_parked();

    assert_ne!(thread, std::thread::current().id());
}

#[gpui::test]
async fn a_panicking_opener_leaves_the_update_window_usable(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let (probe, mut seen) = ProbeOpener::new(true);
    app_with_opener(
        offer(Some(LocationProblem::DiskImage), 0),
        Fake::new(),
        probe,
        cx,
    );
    let (_, mut cx) = open(cx);

    click(&mut cx, "update-choice-download");
    seen.next().await.expect("the opener ran");
    cx.run_until_parked();

    assert!(is_open(&mut cx));
}

#[gpui::test]
fn a_link_of_the_notes_opens_through_the_opener(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    cx.update(|_, cx| {
        let opener = cx.global::<Services>().opener.clone();
        open_url(&opener, "https://torchsnap.app/docs", cx);
    });
    cx.run_until_parked();
    assert!(
        rig.platform
            .calls()
            .contains(&"Opener::open_url https://torchsnap.app/docs".to_owned())
    );
}

// =========================================================
// Copying
// =========================================================

#[gpui::test]
fn the_notes_copy_button_copies_every_release(cx: &mut TestAppContext) {
    app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    click(&mut cx, "copy-idle");
    let text = clipboard(&mut cx).expect("the notes were copied");
    assert!(text.contains("## 0.18.0\n\n### Added"));
    assert!(text.contains("## 0.17.0\n\n### Fixed"));
}

#[gpui::test]
fn the_failure_can_be_copied(cx: &mut TestAppContext) {
    app(
        Phase::Failed {
            step: FailedStep::Download,
            error: SharedError::new(InstallError::Download {
                host: Some("github.com".into()),
                source: DownloadError::Transport("connection reset".into()),
            }),
            download_url: Some(DOWNLOAD_URL.into()),
        },
        cx,
    );
    let (_, mut cx) = open(cx);
    click(&mut cx, "copy-idle");
    assert_eq!(
        clipboard(&mut cx).as_deref(),
        Some(
            "Torchsnap could not download the update from github.com. \
             Check the internet connection and try again later.\n\
             the transfer failed: connection reset"
        ),
        "the copy holds the full detail, not only the sentence"
    );
}

// =========================================================
// Keys
// =========================================================

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

/// A key down and its release: a focused button runs its handler on the
/// release, which `simulate_keystrokes` does not send.
fn press_and_release(cx: &mut VisualTestContext, key: &str) {
    let keystroke = torchsnap_ui::keys::parse_keystroke(key).expect("a valid key");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

#[gpui::test]
fn escape_closes_in_every_phase_even_while_work_runs(cx: &mut TestAppContext) {
    let rig = app(
        Phase::Installing {
            version: "0.18.0".into(),
        },
        cx,
    );
    let (_, mut cx) = open(cx);
    press(&mut cx, "escape");
    assert!(!is_open(&mut cx));
    assert_eq!(rig.fake.calls(), ["window_closed"]);
}

/// Whether the window root, not a button in it, holds keyboard focus.
fn root_has_focus(handle: WindowHandle<UpdateWindow>, cx: &mut VisualTestContext) -> bool {
    let root = handle
        .read_with(cx, |window, cx| window.focus_handle(cx))
        .expect("the window is open");
    cx.update(|window, _| root.is_focused(window))
}

#[gpui::test]
fn escape_closes_after_the_focused_check_button_leaves_with_the_phase(cx: &mut TestAppContext) {
    let rig = app(Phase::Idle, cx);
    let (handle, mut cx) = open(cx);
    // The tab stops in Idle are Close and Check Now.
    press(&mut cx, "tab");
    press(&mut cx, "tab");
    assert!(!root_has_focus(handle, &mut cx), "Check Now has focus");

    rig.fake.announce_phase(Phase::Checking);
    cx.run_until_parked();
    assert!(
        root_has_focus(handle, &mut cx),
        "the window takes focus back when the button is gone"
    );
    press(&mut cx, "escape");
    assert!(!is_open(&mut cx), "Escape closes while the check runs");
}

#[gpui::test]
fn escape_closes_after_the_focused_install_button_leaves_with_the_phase(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    let (handle, mut cx) = open(cx);
    // The tab stops are the notes copy button, Skip, Later, Download and
    // Install.
    for _ in 0..5 {
        press(&mut cx, "tab");
    }
    assert!(!root_has_focus(handle, &mut cx), "Install has focus");

    rig.fake.announce_phase(Phase::Downloading {
        version: "0.18.0".into(),
        downloaded: 0,
        total: None,
    });
    cx.run_until_parked();
    press(&mut cx, "escape");
    assert!(!is_open(&mut cx), "Escape closes while the download runs");
}

#[gpui::test]
fn return_presses_the_primary_of_the_next_phase_after_a_button_left(cx: &mut TestAppContext) {
    let rig = app(Phase::Idle, cx);
    let (_, mut cx) = open(cx);
    press(&mut cx, "tab");
    press(&mut cx, "tab");

    rig.fake
        .announce_phase(failed(FailedStep::Check, "no network"));
    cx.run_until_parked();
    press(&mut cx, "enter");
    assert_eq!(
        rig.fake.calls(),
        ["check Manual"],
        "Return ran Retry of the failure view"
    );
}

#[gpui::test]
fn return_presses_the_primary_button_while_the_window_has_focus(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    press(&mut cx, "enter");
    assert_eq!(rig.fake.calls(), ["install"]);
}

#[gpui::test]
fn return_on_a_focused_button_presses_that_button_and_not_the_primary(cx: &mut TestAppContext) {
    let rig = app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    // The tab stops are the notes copy button, Skip, Later, Download and
    // Install; the second one after the root is Skip This Version.
    press(&mut cx, "tab");
    press(&mut cx, "tab");
    press_and_release(&mut cx, "enter");
    let mut calls = rig.fake.calls();
    calls.sort();
    assert_eq!(
        calls,
        ["skip", "window_closed"],
        "Return ran the focused Skip, not Install"
    );
}

#[gpui::test]
fn return_does_nothing_while_a_check_runs(cx: &mut TestAppContext) {
    let rig = app(Phase::Checking, cx);
    let (_, mut cx) = open(cx);
    press(&mut cx, "enter");
    assert!(rig.fake.calls().is_empty());
    assert!(is_open(&mut cx));
}

#[gpui::test]
fn return_on_the_failure_tries_again(cx: &mut TestAppContext) {
    let rig = app(failed(FailedStep::Check, "no network"), cx);
    let (_, mut cx) = open(cx);
    press(&mut cx, "enter");
    assert_eq!(rig.fake.calls(), ["check Manual"]);
}

// =========================================================
// Opening and the model's requests
// =========================================================

#[gpui::test]
fn the_models_window_request_opens_the_window_once(cx: &mut TestAppContext) {
    let rig = app(Phase::Idle, cx);
    assert!(!is_open(cx));
    rig.fake.announce_show_window();
    cx.run_until_parked();
    assert!(is_open(cx));
    rig.fake.announce_show_window();
    cx.run_until_parked();
    let created = cx.update(|cx| registry::created_count(WindowId::Update, cx));
    assert_eq!(created, 1, "the second request only shows the window");
}

#[gpui::test]
fn opening_again_keeps_one_window_in_the_phase_it_shows(cx: &mut TestAppContext) {
    app(offer(None, 0), cx);
    let (handle, mut cx) = open(cx);
    let app: &mut TestAppContext = &mut cx;
    app.update(|cx| registry::open(OpenRequest::Update, cx))
        .expect("reopens");
    cx.run_until_parked();
    assert_eq!(snapshot(handle, &mut cx)["state"], "available");
    let created = cx.update(|_, cx| registry::created_count(WindowId::Update, cx));
    assert_eq!(created, 1);
}

// =========================================================
// Window contract
// =========================================================

#[test]
fn the_bindings_parse() {
    // `KeyBinding::new` panics on a keystroke it cannot parse.
    assert_eq!(keys().bindings(gpui::OperatingSystem::Mac).len(), 4);
}

#[gpui::test]
fn every_binding_has_a_handler(cx: &mut TestAppContext) {
    app(offer(None, 0), cx);
    let (handle, mut cx) = open(cx);
    let focus = handle
        .read_with(&cx, |window, cx| window.focus_handle(cx))
        .expect("the window is open");
    cx.update(|window, cx| {
        testing::assert_bindings_have_handlers(
            window,
            &focus,
            &keys().bindings(gpui::OperatingSystem::Mac),
            cx,
        )
    });
}

#[gpui::test]
fn a_closed_window_releases_its_root(cx: &mut TestAppContext) {
    app(offer(None, 0), cx);
    testing::assert_released_after_close::<UpdateWindow>(OpenRequest::Update, cx, || {});
}

#[gpui::test]
fn tab_walks_the_notes_copy_and_the_buttons_in_order_and_back(cx: &mut TestAppContext) {
    app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    let forward = testing::tab_order(&mut cx, true);
    // Copy release notes, Skip This Version, Later, Download in Browser,
    // Install and Restart.
    assert_eq!(forward.len(), 5);
    let mut backward = testing::tab_order(&mut cx, false);
    backward.reverse();
    assert_eq!(forward, backward);
}

#[gpui::test]
fn a_link_in_the_notes_is_the_first_tab_stop_and_enter_opens_it(cx: &mut TestAppContext) {
    let phase = Phase::Available(Available {
        installed: "0.16.0".into(),
        version: "0.18.0".into(),
        releases: vec![release(
            "0.18.0",
            None,
            "See the [docs](https://torchsnap.app/docs).",
        )],
        pending_gadget_changes: 0,
        location_problem: None,
        download_url: DOWNLOAD_URL.into(),
    });
    let rig = app(phase, cx);
    let (_, mut cx) = open(cx);
    // The link, Copy release notes, Skip This Version, Later, Download and
    // Install.
    assert_eq!(testing::tab_order(&mut cx, true).len(), 6);
    // The walk ended where it began, on the link.
    press_and_release(&mut cx, "enter");
    cx.run_until_parked();
    assert!(
        rig.platform
            .calls()
            .contains(&"Opener::open_url https://torchsnap.app/docs".to_owned())
    );
}

#[test]
fn the_header_is_a_status_that_says_the_phase_and_its_explanation() {
    assert_eq!(
        body::header_accessible(&Phase::Checking),
        Accessible::labelled(Role::Status, "Checking for updates...")
    );
    assert_eq!(
        body::header_accessible(&Phase::UpToDate {
            installed: "0.16.0".into()
        }),
        Accessible::labelled(
            Role::Status,
            "You're up to date. Torchsnap 0.16.0 is the newest version."
        )
    );
}

#[test]
fn the_download_figure_is_a_label_that_says_what_it_counts() {
    assert_eq!(
        body::progress_accessible(420, Some(1000)),
        Accessible::labelled(Role::Label, "Downloaded 42%")
    );
    assert_eq!(
        body::progress_accessible(12_300_000, None),
        Accessible::labelled(Role::Label, "Downloaded 12.3 MB")
    );
}

#[gpui::test]
fn the_failure_view_tabs_through_its_copy_button_and_both_buttons(cx: &mut TestAppContext) {
    app(failed(FailedStep::Check, "no network"), cx);
    let (_, mut cx) = open(cx);
    assert_eq!(testing::tab_order(&mut cx, true).len(), 3);
}

#[gpui::test]
fn the_failed_install_tabs_through_its_copy_button_and_three_buttons(cx: &mut TestAppContext) {
    app(failed(FailedStep::Download, "connection reset"), cx);
    let (_, mut cx) = open(cx);
    assert_eq!(testing::tab_order(&mut cx, true).len(), 4);
}

#[gpui::test]
fn the_window_has_its_size_and_the_notes_take_what_the_chrome_leaves(cx: &mut TestAppContext) {
    app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    let size = cx.update(|window, _| window.bounds().size);
    assert_eq!(f32::from(size.width), WINDOW_SIZE.0);
    assert_eq!(f32::from(size.height), WINDOW_SIZE.1);
    let notes = cx.debug_bounds("update-notes").expect("the notes area");
    assert!(f32::from(notes.size.height) > 150.0, "{notes:?}");

    cx.simulate_resize(gpui::size(
        gpui::px(MINIMUM_SIZE.0),
        gpui::px(MINIMUM_SIZE.1),
    ));
    cx.run_until_parked();
    let notes = cx.debug_bounds("update-notes").expect("the notes area");
    assert!(f32::from(notes.size.height) > 60.0, "{notes:?}");
}

/// The widest row of buttons is that of an offer that can install.
#[test]
fn the_widest_row_of_buttons_fits_the_minimum_width() {
    let cx = &mut with_real_glyphs();
    app(offer(None, 0), cx);
    let (_, mut cx) = open(cx);
    cx.simulate_resize(gpui::size(
        gpui::px(MINIMUM_SIZE.0),
        gpui::px(MINIMUM_SIZE.1),
    ));
    cx.run_until_parked();

    let [skip, later, download, install] = [
        "update-choice-skip",
        "update-choice-later",
        "update-choice-download",
        "update-choice-install",
    ]
    .map(|selector| cx.debug_bounds(selector).expect(selector));
    // The window's padding at both sides, and the space between two buttons
    // three times.
    let row = skip.size.width
        + later.size.width
        + download.size.width
        + install.size.width
        + gpui::px(2.0 * 24.0 + 3.0 * 8.0);
    assert!(f32::from(row) <= MINIMUM_SIZE.0, "{row:?}");
    assert!(f32::from(install.right()) <= MINIMUM_SIZE.0 - 24.0);
    assert!(download.left() >= later.right() + gpui::px(8.0));
}

#[test]
fn a_release_heading_is_a_level_two_heading_per_release() {
    use gpui::{Element, accesskit::Node};

    let first = body::release_heading(0, "0.16.0", &Metrics::standard());
    let second = body::release_heading(1, "0.15.0", &Metrics::standard());
    assert_eq!(first.a11y_role(), Some(Role::Heading));
    let mut node = Node::new(Role::Heading);
    second.write_a11y_info(&mut node);
    assert_eq!(node.label(), Some("0.15.0"));
    assert_eq!(node.level(), Some(2));
    assert_ne!(Element::id(&first), Element::id(&second));
}

#[gpui::test]
fn the_window_carries_the_title_the_registry_lists(cx: &mut TestAppContext) {
    let options = cx.update(|cx| UpdateWindow::options(&(), cx));

    let titlebar = options.titlebar.expect("a title bar");
    assert_eq!(
        titlebar.title.as_deref(),
        Some(crate::shell::spec::WindowId::Update.title())
    );
}

// =========================================================
// The theme
// =========================================================

#[gpui::test]
fn the_window_draws_in_the_theme_of_its_own_appearance(cx: &mut TestAppContext) {
    use torchsnap_ui::theme::{Appearance, Theme};

    let _rig = app(Phase::Idle, cx);
    // The test window reports Light; the theme was left Dark by an earlier
    // appearance, as when no other window followed the system since.
    cx.update(|cx| Theme::sync(gpui::WindowAppearance::Dark, cx));
    let (_, mut visual) = open(cx);
    assert_eq!(
        visual.update(|_, cx| Theme::of(cx).appearance),
        Appearance::Light
    );
}
