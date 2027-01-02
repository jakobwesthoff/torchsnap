// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The install review, the drop zone and the restart bar in the open
//! settings window, over a fake install port.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AppContext as _, ExternalPaths, FileDropEvent, Modifiers, Pixels, Point, TestAppContext,
    VisualTestContext,
};
use torchsnap_gadget_manifest::Manifest;
use torchsnap_install::InstallRequestView;
use torchsnap_install::decision::InstallDecision;
use torchsnap_install::queue::RequestStateView;
use torchsnap_install::review::build_review;
use torchsnap_platform::Platform;

use crate::app::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
use crate::test_support::install::{FakeInstall, install_model, pending_gadget, request};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::windows::settings::Settings;
use torchsnap_install::pending::PendingKind;

fn ready_request(id: &str) -> InstallRequestView {
    let manifest = Manifest::parse(
        r#"
        [gadget]
        id = "weather"
        name = "Weather"
        description = "Forecasts"
        version = "1.0.0"
        wasm = "gadget.wasm"
        icon = "heroicons:beaker"
        api = "0.19"
        "#,
    )
    .expect("the test manifest parses");
    let mut view = request(id);
    view.state = RequestStateView::Ready {
        review: Box::new(build_review(
            &manifest,
            Path::new("/d/weather.torchsnap"),
            None,
            &InstallDecision::Fresh,
        )),
    };
    view
}

fn open_with(
    cx: &mut TestAppContext,
    queue: Vec<InstallRequestView>,
    pending: Vec<(&'static str, torchsnap_install::PendingGadget)>,
) -> (Arc<FakeInstall>, VisualTestContext) {
    let (install_fake, _, visual) = open_over(cx, Vec::new(), queue, pending);
    (install_fake, visual)
}

/// [`open_with`] over the loaded `gadgets`, whose fake the test gets too.
fn open_over(
    cx: &mut TestAppContext,
    gadgets: Vec<crate::ports::gadgets::GadgetDescription>,
    queue: Vec<InstallRequestView>,
    pending: Vec<(&'static str, torchsnap_install::PendingGadget)>,
) -> (Arc<FakeInstall>, Arc<FakeGadgets>, VisualTestContext) {
    let gadget_fake = FakeGadgets::new(gadgets);
    let install_fake = FakeInstall::new(queue, pending);
    let (gadget_port, install_port) = (gadget_fake.clone(), install_fake.clone());
    cx.update(|cx| {
        let settings = settings_model(FakeSettings::new([]), cx);
        let gadgets = gadgets_model(gadget_port, settings.clone(), cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let mut state = AppState::new(Platform::unsupported());
        state.models = Some(Models {
            settings,
            gadgets,
            launcher_session,
        });
        cx.set_global(state);
        let installs = install_model(install_port, cx);
        crate::models::install::provide(installs, cx);
        crate::windows::settings::init(cx);
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
    });
    let request = OpenRequest::Settings {
        section: Some("gadgets".to_owned()),
    };
    crate::shell::testing::open(request, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<Settings>(cx))
        .expect("the window is open");
    let visual = VisualTestContext::from_window(handle.into(), cx);
    visual.run_until_parked();
    (install_fake, gadget_fake, visual)
}

fn error_message(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        crate::models::install::model(cx)
            .read(cx)
            .error()
            .map(|error| error.message.clone())
    })
}

fn calls(fake: &FakeInstall, prefix: &str) -> Vec<String> {
    fake.calls()
        .into_iter()
        .filter(|call| call.starts_with(prefix))
        .collect()
}

fn drop_files(cx: &mut VisualTestContext, files: &[&str]) {
    let zone = cx
        .debug_bounds("install-drop-zone")
        .expect("the drop zone is on the page");
    let position: Point<Pixels> = zone.center();
    let paths = ExternalPaths(files.iter().map(PathBuf::from).collect());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    cx.simulate_event(FileDropEvent::Submit { position });
    cx.run_until_parked();
}

#[gpui::test]
fn no_request_means_no_review(cx: &mut TestAppContext) {
    let (_, mut cx) = open_with(cx, Vec::new(), Vec::new());
    assert!(cx.debug_bounds("modal-card").is_none());
}

#[gpui::test]
fn the_first_request_of_the_queue_is_reviewed(cx: &mut TestAppContext) {
    let (_, mut cx) = open_with(cx, vec![ready_request("r1"), request("r2")], Vec::new());
    assert!(cx.debug_bounds("modal-card").is_some());
}

/// A click on the primary button, which sits at the card's bottom right.
/// The modal's buttons have no selector of their own.
fn click_primary(cx: &mut VisualTestContext) {
    let card = cx.debug_bounds("modal-card").expect("the card is drawn");
    cx.simulate_click(
        gpui::point(card.right() - gpui::px(50.), card.bottom() - gpui::px(32.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
}

#[gpui::test]
fn the_primary_button_installs_the_reviewed_request(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, vec![ready_request("r1"), request("r2")], Vec::new());
    click_primary(&mut cx);
    assert_eq!(calls(&fake, "confirm"), ["confirm r1"]);
}

#[gpui::test]
fn escape_dismisses_the_reviewed_request_without_installing(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, vec![ready_request("r1"), request("r2")], Vec::new());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(fake.calls(), ["dismiss r1"]);
}

#[gpui::test]
fn a_request_still_staging_offers_no_install(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, vec![request("r1")], Vec::new());
    click_primary(&mut cx);
    assert!(calls(&fake, "confirm").is_empty());
}

/// The handle with keyboard focus, which the review must hand back.
fn focused(cx: &mut VisualTestContext) -> Option<gpui::FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

#[gpui::test]
fn closing_the_review_returns_focus_to_the_control_that_had_it(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    let opener = focused(&mut cx).expect("Tab focused a control of the page");

    // A request is staged first and becomes ready later: the review is
    // one dialog under two ids on its way.
    fake.set_queue(vec![request("r1")]);
    cx.run_until_parked();
    assert_ne!(
        focused(&mut cx),
        Some(opener.clone()),
        "the dialog took focus"
    );
    fake.set_queue(vec![ready_request("r1")]);
    cx.run_until_parked();
    fake.set_queue(Vec::new());
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("modal-card").is_none(),
        "the dialog is gone"
    );
    assert_eq!(focused(&mut cx), Some(opener), "focus came back");
}

#[gpui::test]
fn the_next_queued_request_keeps_the_control_the_first_review_came_from(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    let opener = focused(&mut cx).expect("Tab focused a control of the page");

    fake.set_queue(vec![ready_request("r1")]);
    cx.run_until_parked();
    fake.set_queue(vec![ready_request("r2")]);
    cx.run_until_parked();
    fake.set_queue(Vec::new());
    cx.run_until_parked();

    assert_eq!(focused(&mut cx), Some(opener));
}

#[gpui::test]
fn tab_moves_on_from_the_control_the_review_gave_focus_back_to(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    let opener = focused(&mut cx).expect("Tab focused a control of the page");
    fake.set_queue(vec![ready_request("r1")]);
    cx.run_until_parked();
    fake.set_queue(Vec::new());
    cx.run_until_parked();

    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    let after = focused(&mut cx).expect("Tab found the next control");
    assert_ne!(after, opener);
}

#[gpui::test]
fn the_restart_bar_counts_the_pending_changes_and_restarts(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(
        cx,
        Vec::new(),
        vec![
            ("weather", pending_gadget(PendingKind::Installed)),
            ("forecast", pending_gadget(PendingKind::Uninstalled)),
        ],
    );
    assert!(cx.debug_bounds("restart-bar").is_some());
    let action = cx.debug_bounds("banner-action").expect("Restart now");
    cx.simulate_click(action.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(fake.calls(), ["restart "]);
}

#[gpui::test]
fn without_pending_changes_there_is_no_restart_bar(cx: &mut TestAppContext) {
    let (_, mut cx) = open_with(cx, Vec::new(), Vec::new());
    assert!(cx.debug_bounds("restart-bar").is_none());
}

#[gpui::test]
fn dropped_archives_go_to_the_queue_as_a_drop(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    drop_files(&mut cx, &["/d/a.torchsnap", "/d/b.torchsnap"]);
    assert_eq!(
        calls(&fake, "submit"),
        ["submit SettingsDrop /d/a.torchsnap /d/b.torchsnap"]
    );
    assert_eq!(error_message(&mut cx), None);
}

#[gpui::test]
fn a_mixed_drop_is_rejected_with_a_banner_and_queues_nothing(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    drop_files(&mut cx, &["/d/a.torchsnap", "/d/readme.txt"]);
    assert!(calls(&fake, "submit").is_empty());
    assert_eq!(
        error_message(&mut cx).as_deref(),
        Some("Only .torchsnap files can be installed as gadgets.")
    );
    assert!(
        cx.debug_bounds("banner-dismiss").is_some(),
        "the banner shows"
    );
}

#[gpui::test]
fn the_file_picker_queues_the_chosen_archives_as_a_pick(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    let button = cx.debug_bounds("install-pick").expect("the picker button");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && options.multiple);
        Some(vec![PathBuf::from("/d/a.torchsnap")])
    });
    cx.run_until_parked();
    assert_eq!(
        calls(&fake, "submit"),
        ["submit SettingsPicker /d/a.torchsnap"]
    );
}

#[gpui::test]
fn the_file_picker_is_reachable_and_runs_from_the_keyboard(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    // The page follows the sidebar in the tab order, so one Shift+Tab
    // from a fresh window lands on the page's last control, which on an
    // empty Gadgets page is the picker button.
    cx.run_until_parked();
    cx.update(|window, cx| window.focus_prev(cx));
    cx.run_until_parked();
    press_and_release(&mut cx, "enter");
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && options.multiple);
        Some(vec![PathBuf::from("/d/a.torchsnap")])
    });
    cx.run_until_parked();
    assert_eq!(
        calls(&fake, "submit"),
        ["submit SettingsPicker /d/a.torchsnap"]
    );
}

#[gpui::test]
fn a_picked_file_that_is_no_archive_is_rejected_with_the_banner(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    let button = cx.debug_bounds("install-pick").expect("the picker button");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.simulate_path_prompt_response(|_| Some(vec![PathBuf::from("/d/readme.txt")]));
    cx.run_until_parked();
    assert!(calls(&fake, "submit").is_empty());
    assert!(error_message(&mut cx).is_some());
}

#[gpui::test]
fn a_cancelled_picker_does_nothing(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    let button = cx.debug_bounds("install-pick").expect("the picker button");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert!(fake.calls().is_empty());
    assert_eq!(error_message(&mut cx), None);
}

#[gpui::test]
fn enter_on_a_fresh_review_installs_the_request(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, vec![ready_request("r1"), request("r2")], Vec::new());
    press_and_release(&mut cx, "enter");
    cx.run_until_parked();
    assert_eq!(calls(&fake, "confirm"), ["confirm r1"]);
}

#[gpui::test]
fn tab_stays_inside_the_review(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, vec![ready_request("r1"), request("r2")], Vec::new());
    // Focus starts on the primary button, the last control of the card:
    // two Tabs go once around the card and land on the primary again.
    cx.simulate_keystrokes("tab tab");
    press_and_release(&mut cx, "enter");
    cx.run_until_parked();
    assert_eq!(calls(&fake, "confirm"), ["confirm r1"]);
    assert!(calls(&fake, "dismiss").is_empty());
}

/// Presses and releases a key. A focused button clicks on the release,
/// and `simulate_keystrokes("enter")` sends the key down only.
fn press_and_release(cx: &mut VisualTestContext, key: &str) {
    let keystroke = torchsnap_ui::keys::parse_keystroke(key).expect("the test names a valid key");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
}

#[gpui::test]
fn enter_installs_a_request_that_arrives_while_the_window_is_open(cx: &mut TestAppContext) {
    let (fake, mut cx) = open_with(cx, Vec::new(), Vec::new());
    cx.simulate_keystrokes("tab");
    fake.set_queue(vec![request("r1")]);
    cx.run_until_parked();
    fake.set_queue(vec![ready_request("r1")]);
    cx.run_until_parked();
    press_and_release(&mut cx, "enter");
    cx.run_until_parked();
    assert_eq!(calls(&fake, "confirm"), ["confirm r1"]);
}

#[gpui::test]
fn the_ring_of_the_copy_button_in_the_review_body_is_not_cut_off(cx: &mut TestAppContext) {
    use torchsnap_ui::test_support::ring::{ring_is_clipped, ring_quad};

    let mut failed = request("req-1");
    failed.state = RequestStateView::Failed {
        message: "The archive is damaged.".to_owned(),
    };
    let (_, mut cx) = open_with(cx, vec![failed], Vec::new());
    // The modal focuses its footer button. Tab reaches the copy button, a
    // small button in the body.
    let small = f32::from(torchsnap_ui::theme::Metrics::standard().control_sm)
        + 2. * torchsnap_ui::focus_ring::REACH;
    let mut ring = None;
    for _ in 0..4 {
        ring = ring_quad(&mut cx).map(|(ring, _)| ring);
        if ring.is_some_and(|ring| f32::from(ring.size.height) == small) {
            break;
        }
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
    }
    let ring = ring.expect("a ring round the focused button");
    assert_eq!(
        f32::from(ring.size.height),
        small,
        "tab did not reach the copy button: {ring:?}"
    );
    assert_eq!(
        ring_is_clipped(&mut cx),
        Some(false),
        "the review body cuts the ring of the copy button off"
    );
}

#[gpui::test]
fn the_ring_of_a_control_in_a_dimmed_gadget_row_is_not_faded(cx: &mut TestAppContext) {
    use torchsnap_ui::test_support::ring::{keyboard_input, ring_alpha, ring_quad};

    // A reinstall waits for the restart: the row is dimmed, but its switch
    // and the Retry button of its failed start stay live.
    let (_, gadgets, mut cx) = open_over(
        cx,
        vec![crate::test_support::gadgets::bundled("weather", "Weather")],
        Vec::new(),
        vec![("weather", pending_gadget(PendingKind::Reinstalled))],
    );
    gadgets.set_failures([("weather", "no memory")]);
    cx.run_until_parked();
    assert!(cx.debug_bounds("banner-action").is_some(), "Retry is shown");
    keyboard_input(&mut cx);
    let retry = cx.debug_bounds("banner-action").expect("Retry");
    for _ in 0..6 {
        let on_retry = ring_quad(&mut cx).is_some_and(|(ring, _)| ring.contains(&retry.center()));
        if on_retry {
            break;
        }
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
    }
    assert!(
        ring_quad(&mut cx).is_some(),
        "the focus did not reach Retry"
    );
    let alpha = ring_alpha(&mut cx).expect("a ring");
    assert!(
        (alpha - 1.0).abs() < 0.001,
        "the ring of Retry is faded to {alpha}"
    );
}

/// The review of ZeroTier, whose permission list is the longest of the
/// repository's gadgets.
fn zerotier_request() -> InstallRequestView {
    let mut view = request("zerotier");
    view.state = RequestStateView::Ready {
        review: Box::new(build_review(
            &crate::test_support::repository_gadgets::manifest_of("app-torchsnap-zerotier"),
            Path::new("/d/zerotier.torchsnap"),
            None,
            &InstallDecision::Fresh,
        )),
    };
    view
}

/// The height of the window the review's pictures on the docs site use.
const DOCS_PICTURE_HEIGHT: f32 = 700.0;

/// The room a modal leaves around its card: the scrim's padding on each side.
const SCRIM_PADDING: f32 = 24.0;

fn resize(cx: &mut VisualTestContext, width: f32, height: f32) {
    cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
    cx.run_until_parked();
}

#[gpui::test]
fn a_long_review_in_a_tall_window_shows_every_permission_without_scrolling(
    cx: &mut TestAppContext,
) {
    let (_, mut cx) = open_with(cx, vec![zerotier_request()], Vec::new());
    resize(&mut cx, 720.0, DOCS_PICTURE_HEIGHT);
    let card = cx.debug_bounds("modal-card").expect("the card is drawn");
    let body = cx.debug_bounds("install-review-body").expect("laid out");
    // A body that scrolls fills the room the window leaves. One that fits
    // leaves some of it over, and its box is its content's height.
    assert!(
        f32::from(card.size.height) < DOCS_PICTURE_HEIGHT - 2. * SCRIM_PADDING,
        "the card fills the window, so the body scrolls: {card:?}"
    );
    assert!(
        f32::from(body.size.height) > 320.0 + 2. * torchsnap_ui::focus_ring::REACH,
        "the body stopped at the old fixed limit: {body:?}"
    );
}

#[gpui::test]
fn at_the_minimum_window_size_the_body_scrolls_and_the_buttons_stay_in_view(
    cx: &mut TestAppContext,
) {
    let (fake, mut cx) = open_with(cx, vec![zerotier_request()], Vec::new());
    let (width, height) = crate::windows::settings::MINIMUM_SIZE;
    resize(&mut cx, width, height);
    let card = cx.debug_bounds("modal-card").expect("the card is drawn");
    assert_eq!(
        f32::from(card.size.height),
        height - 2. * SCRIM_PADDING,
        "the card takes the room the window leaves"
    );
    assert!(f32::from(card.bottom()) <= height - SCRIM_PADDING);
    // The review is longer than that room, so a click on the primary
    // button, which sits at the card's bottom edge, proves it is in view.
    click_primary(&mut cx);
    assert_eq!(calls(&fake, "confirm"), ["confirm zerotier"]);
}

#[gpui::test]
fn a_long_failure_in_a_short_window_keeps_the_card_inside_the_window(cx: &mut TestAppContext) {
    let mut failed = request("req-1");
    failed.state = RequestStateView::Failed {
        message: "The archive is damaged. ".repeat(400),
    };
    let (_, mut cx) = open_with(cx, vec![failed], Vec::new());
    let card = cx.debug_bounds("modal-card").expect("the card is drawn");
    let body = cx.debug_bounds("install-review-body").expect("laid out");
    assert_eq!(
        f32::from(card.size.height),
        crate::windows::settings::WINDOW_SIZE.1 - 2. * SCRIM_PADDING
    );
    assert!(
        body.bottom() <= card.bottom(),
        "the body overflows the card"
    );
}
