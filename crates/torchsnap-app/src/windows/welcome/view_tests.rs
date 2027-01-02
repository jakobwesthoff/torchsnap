// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The welcome window's tests, over fake ports and the fake platform.

use std::cell::Cell;
use std::sync::Arc;

use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use serde_json::{Value, json};
use torchsnap_base::settings::keys::WelcomeSeenRevision;
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;
use torchsnap_platform::Features;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::theme::{Metrics, Theme};
use torchsnap_updates::welcome::{WELCOME_REVISION, WelcomeState};

use super::*;
use crate::app::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::shell::registry::LauncherControl;
use crate::shell::spec::{OpenRequest, WindowId, WindowSpec};
use crate::shell::{registry, testing};
use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::shortcuts::FakeShortcuts;
use crate::windows::welcome::{MINIMUM_SIZE, init, keys};

thread_local! {
    static LAUNCHER_SHOWN: Cell<usize> = const { Cell::new(0) };
}

struct Rig {
    settings: Arc<FakeSettings>,
    state: Arc<WelcomeState>,
    platform: Fake,
    shortcuts: Arc<FakeShortcuts>,
}

/// The app over fakes: models, the shortcuts model, the fake platform
/// (with its login item and close button) and a launcher that counts its
/// shows.
fn app(
    stored: &[(&'static str, Value)],
    problems: &[(&'static str, ShortcutProblem)],
    cx: &mut TestAppContext,
) -> Rig {
    app_on(Fake::new(), stored, problems, cx)
}

/// [`app`] over `platform`, whose features a test may have changed.
fn app_on(
    platform: Fake,
    stored: &[(&'static str, Value)],
    problems: &[(&'static str, ShortcutProblem)],
    cx: &mut TestAppContext,
) -> Rig {
    LAUNCHER_SHOWN.set(0);
    platform.main_thread().install();
    let settings = FakeSettings::new(stored.iter().cloned());
    let state = Arc::<WelcomeState>::default();
    let shared_settings = settings.clone();
    let shared_state = state.clone();
    let shortcuts = FakeShortcuts::new(problems.iter().cloned());
    let shortcuts_port = shortcuts.clone();
    let fake = platform.clone();
    cx.update(move |cx| {
        crate::test_support::app::on_test_executor(cx);
        let settings = settings_model(shared_settings, cx);
        let gadgets = gadgets_model(FakeGadgets::new(Vec::new()), settings.clone(), cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let mut state = AppState::new(fake.platform());
        state.models = Some(Models {
            settings,
            gadgets,
            launcher_session,
        });
        cx.set_global(state);
        crate::models::shortcuts::init(shortcuts_port, cx);
        lifecycle::init(shared_state, cx);
        init(cx);
        cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
        registry::register_launcher_control(
            LauncherControl {
                show: |_| LAUNCHER_SHOWN.set(LAUNCHER_SHOWN.get() + 1),
                hide: |_| {},
                toggle: |_| {},
                dismiss: |_| {},
                set_query: |_, _| {},
                status: |_| unreachable!("the welcome reads no status"),
                snapshot: |_| unreachable!("the welcome takes no snapshot"),
            },
            cx,
        );
    });
    Rig {
        settings,
        state,
        platform,
        shortcuts,
    }
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<Welcome>, VisualTestContext) {
    testing::open(OpenRequest::Welcome, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<Welcome>(cx))
        .expect("the window is open");
    let visual = VisualTestContext::from_window(handle.into(), cx);
    visual.run_until_parked();
    (handle, visual)
}

fn snapshot(handle: WindowHandle<Welcome>, cx: &mut VisualTestContext) -> Value {
    handle
        .read_with(cx, |welcome, cx| welcome.snapshot(cx))
        .expect("the window is open")
}

fn page(handle: WindowHandle<Welcome>, cx: &mut VisualTestContext) -> u64 {
    snapshot(handle, cx)["page"]
        .as_u64()
        .expect("a page number")
}

fn exists(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn go_to(page_number: u64, handle: WindowHandle<Welcome>, cx: &mut VisualTestContext) {
    while page(handle, cx) < page_number {
        click(cx, "welcome-forward");
    }
}

/// The update answer the last page handed over, `None` while no last
/// page shows. Asking finishes the welcome, so a test asks once, last.
fn answer_handed_over(state: &WelcomeState) -> Option<bool> {
    state.finish().map(|finish| finish.automatic_checks)
}

fn is_open(cx: &mut TestAppContext) -> bool {
    cx.update(|cx| registry::is_open(WindowId::Welcome, cx))
}

// =========================================================
// Keyboard
// =========================================================

/// Presses and releases `key`. A focused button clicks on the release.
fn press(cx: &mut VisualTestContext, key: &str) {
    let keystroke = torchsnap_ui::keys::parse_keystroke(key).expect("the test names a valid key");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

#[gpui::test]
fn return_walks_forward_through_the_pages(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    // Each page change leaves focus on the forward button, so Return
    // always means "next" without a Tab in between.
    for expected in [2, 3, 4] {
        press(&mut cx, "enter");
        assert_eq!(page(handle, &mut cx), expected);
    }
    press(&mut cx, "enter");
    assert_eq!(page(handle, &mut cx), 4, "the last page has no forward");
}

#[gpui::test]
fn escape_closes_nothing_because_the_welcome_cannot_be_closed_before_it_finished(
    cx: &mut TestAppContext,
) {
    app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(4, handle, &mut cx);
    press(&mut cx, "escape");
    assert!(cx.update(|_, cx| registry::is_open(WindowId::Welcome, cx)));
    assert_eq!(page(handle, &mut cx), 4);
}

// =========================================================
// Pages
// =========================================================

#[gpui::test]
fn it_opens_on_the_welcome_with_the_launcher_preview_and_no_way_back(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut cx) = open(cx);

    let state = snapshot(handle, &mut cx);
    assert_eq!(state["page"], 1);
    assert_eq!(state["pages"], 4);
    assert_eq!(state["heading"], "Welcome to Torchsnap");
    assert_eq!(state["can_go_back"], false);
    assert!(exists(&mut cx, "welcome-preview"));
    assert!(!exists(&mut cx, "welcome-back"));
    assert!(exists(&mut cx, "welcome-dots"));
}

#[gpui::test]
fn the_forward_button_names_the_next_page(cx: &mut TestAppContext) {
    app(&[(STORED.0, STORED.1())], &[], cx);
    let (handle, mut cx) = open(cx);

    let mut seen = Vec::new();
    for _ in 0..3 {
        let state = snapshot(handle, &mut cx);
        seen.push((
            state["forward_label"].as_str().map(str::to_owned),
            state["heading"].as_str().map(str::to_owned),
        ));
        click(&mut cx, "welcome-forward");
    }
    let last = snapshot(handle, &mut cx);
    assert_eq!(
        seen,
        [
            (
                Some("Choose your shortcut".to_owned()),
                Some("Welcome to Torchsnap".to_owned())
            ),
            (
                Some("Next: Startup and updates".to_owned()),
                Some("Your shortcut".to_owned())
            ),
            (
                Some("Next: Try it".to_owned()),
                Some("Startup and updates".to_owned())
            ),
        ]
    );
    assert_eq!(last["heading"], "You're set");
    assert_eq!(last["page"], 4);
}

#[gpui::test]
fn the_back_arrow_goes_back_one_page_from_the_second_page_on(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);

    assert!(exists(&mut cx, "welcome-back"));
    click(&mut cx, "welcome-back");
    assert_eq!(snapshot(handle, &mut cx)["heading"], "Your shortcut");
    click(&mut cx, "welcome-back");
    assert_eq!(snapshot(handle, &mut cx)["heading"], "Welcome to Torchsnap");
    assert!(!exists(&mut cx, "welcome-back"));
}

#[gpui::test]
fn the_last_page_has_no_forward_button_and_shows_the_shortcut(cx: &mut TestAppContext) {
    app(&[("global_shortcut", json!("Super+Shift+Space"))], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(4, handle, &mut cx);

    assert!(!exists(&mut cx, "welcome-forward"));
    assert!(exists(&mut cx, "welcome-keys"));
    assert!(exists(&mut cx, "welcome-open-launcher"));
    let (caps, shortcut) = handle
        .read_with(&cx, |welcome, cx| {
            (welcome.shortcut_caps(cx), welcome.shortcut(cx))
        })
        .expect("the window is open");
    assert_eq!(caps.len(), 3, "{caps:?}");
    // The row of caps is said in the words of the same labels.
    assert_eq!(
        torchsnap_ui::keys::spoken_of_accelerator(&shortcut),
        "Shift Command Space"
    );
}

// =========================================================
// The last page and a shortcut that does not work
// =========================================================

const STORED: (&str, fn() -> Value) = ("global_shortcut", || json!("Super+Shift+Space"));

/// The last page of a window whose launcher shortcut is stored and has
/// `problem`.
fn done_with_problem(
    problem: ShortcutProblem,
    cx: &mut TestAppContext,
) -> (Rig, WindowHandle<Welcome>, VisualTestContext) {
    let rig = app(
        &[(STORED.0, STORED.1())],
        &[("global_shortcut", problem)],
        cx,
    );
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    (rig, handle, visual)
}

fn assert_problem_instead_of_instruction(visual: &mut VisualTestContext) {
    assert!(
        exists(visual, "welcome-done-problem"),
        "the problem is named on the last page"
    );
    assert!(
        !exists(visual, "welcome-keys"),
        "no instruction to press a shortcut that does not work"
    );
    assert!(exists(visual, "welcome-go-back-to-shortcut"));
    assert!(exists(visual, "welcome-open-launcher"), "the way out stays");
}

#[gpui::test]
fn a_rejected_launcher_shortcut_is_named_on_the_last_page_instead_of_the_instruction(
    cx: &mut TestAppContext,
) {
    let (_rig, _handle, mut visual) = done_with_problem(
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg("taken"),
        },
        cx,
    );
    assert_problem_instead_of_instruction(&mut visual);
}

#[gpui::test]
fn the_last_page_is_headed_almost_set_while_the_shortcut_does_not_work(cx: &mut TestAppContext) {
    let (rig, handle, mut visual) = done_with_problem(
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg("taken"),
        },
        cx,
    );
    assert_eq!(snapshot(handle, &mut visual)["heading"], "Almost set");

    rig.shortcuts.replace([]);
    visual.run_until_parked();
    assert_eq!(snapshot(handle, &mut visual)["heading"], "You're set");
}

#[gpui::test]
fn without_a_launcher_shortcut_the_last_page_is_headed_almost_set(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    assert_eq!(snapshot(handle, &mut visual)["heading"], "Almost set");
}

#[gpui::test]
fn a_launcher_shortcut_taken_by_a_gadget_is_named_on_the_last_page(cx: &mut TestAppContext) {
    let (_rig, _handle, mut visual) = done_with_problem(
        ShortcutProblem::TakenBy {
            label: "Clipboard".to_owned(),
        },
        cx,
    );
    assert_problem_instead_of_instruction(&mut visual);
}

#[gpui::test]
fn an_invalid_launcher_shortcut_is_named_on_the_last_page(cx: &mut TestAppContext) {
    let (_rig, _handle, mut visual) = done_with_problem(
        ShortcutProblem::Invalid {
            combo: "Super+".to_owned(),
        },
        cx,
    );
    assert_problem_instead_of_instruction(&mut visual);
}

#[gpui::test]
fn without_a_launcher_shortcut_the_last_page_asks_for_none_and_says_so(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    assert_problem_instead_of_instruction(&mut visual);
}

#[gpui::test]
fn a_working_launcher_shortcut_keeps_the_instruction(cx: &mut TestAppContext) {
    app(&[(STORED.0, STORED.1())], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    assert!(exists(&mut visual, "welcome-keys"));
    assert!(!exists(&mut visual, "welcome-done-problem"));
    assert!(!exists(&mut visual, "welcome-go-back-to-shortcut"));
}

#[gpui::test]
fn a_problem_that_arrives_on_the_last_page_replaces_the_instruction(cx: &mut TestAppContext) {
    let rig = app(&[(STORED.0, STORED.1())], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    assert!(exists(&mut visual, "welcome-keys"));

    rig.shortcuts.replace([(
        "global_shortcut",
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg("taken"),
        },
    )]);
    visual.run_until_parked();

    assert_problem_instead_of_instruction(&mut visual);
}

#[gpui::test]
fn a_problem_that_goes_brings_the_instruction_back(cx: &mut TestAppContext) {
    let (rig, _handle, mut visual) = done_with_problem(
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg("taken"),
        },
        cx,
    );
    assert!(exists(&mut visual, "welcome-done-problem"));

    rig.shortcuts.replace([]);
    visual.run_until_parked();

    assert!(exists(&mut visual, "welcome-keys"));
    assert!(!exists(&mut visual, "welcome-done-problem"));
}

#[gpui::test]
fn the_way_back_leads_to_the_shortcut_page_and_withdraws_the_answer(cx: &mut TestAppContext) {
    let (rig, handle, mut visual) = done_with_problem(
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg("taken"),
        },
        cx,
    );

    click(&mut visual, "welcome-go-back-to-shortcut");

    assert_eq!(page(handle, &mut visual), 2);
    assert_eq!(answer_handed_over(&rig.state), None);
}

#[gpui::test]
fn the_way_back_puts_focus_on_the_change_button_of_the_recorder(cx: &mut TestAppContext) {
    let (_rig, handle, mut visual) = done_with_problem(
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg("taken"),
        },
        cx,
    );

    click(&mut visual, "welcome-go-back-to-shortcut");

    // A key press reaches the Change button, which starts a recording.
    press(&mut visual, "enter");
    assert!(
        recording(handle, &mut visual),
        "the Change button of the recorder has focus"
    );
}

fn recorder(welcome: &Welcome) -> &Entity<ShortcutSection> {
    welcome
        .shortcut
        .as_ref()
        .expect("the fake platform registers global shortcuts")
}

fn recording(handle: WindowHandle<Welcome>, cx: &mut VisualTestContext) -> bool {
    handle
        .read_with(cx, |welcome, cx| {
            recorder(welcome).read(cx).is_recording(cx)
        })
        .expect("the window is open")
}

#[gpui::test]
fn the_way_back_leaves_focus_on_the_forward_button_when_the_recorder_is_disabled(
    cx: &mut TestAppContext,
) {
    let (_rig, handle, mut visual) = done_with_problem(
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg("taken"),
        },
        cx,
    );
    handle
        .update(&mut visual, |welcome, _, cx| {
            recorder(welcome).update(cx, |section, cx| section.set_disabled(true, cx));
        })
        .expect("the window is open");

    click(&mut visual, "welcome-go-back-to-shortcut");

    let forward = handle
        .read_with(&visual, |welcome, _| welcome.forward_focus.clone())
        .expect("the window is open");
    assert_eq!(page(handle, &mut visual), 2);
    assert!(
        visual.update(|window, _| forward.is_focused(window)),
        "focus falls back to where a page starts"
    );
}

#[gpui::test]
fn any_other_way_to_the_shortcut_page_keeps_focus_on_the_forward_button(cx: &mut TestAppContext) {
    app(&[(STORED.0, STORED.1())], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(2, handle, &mut visual);
    let forward = handle
        .read_with(&visual, |welcome, _| welcome.forward_focus.clone())
        .expect("the window is open");
    assert!(visual.update(|window, _| forward.is_focused(window)));
    assert!(!recording(handle, &mut visual));

    go_to(3, handle, &mut visual);
    click(&mut visual, "welcome-back");

    assert_eq!(page(handle, &mut visual), 2);
    assert!(visual.update(|window, _| forward.is_focused(window)));
}

#[gpui::test]
fn the_shortcut_page_shows_the_recorder_and_a_problem_of_the_shortcut(cx: &mut TestAppContext) {
    app(
        &[("global_shortcut", json!("Super+Shift+Space"))],
        &[(
            "global_shortcut",
            ShortcutProblem::TakenBy {
                label: "Clipboard".to_owned(),
            },
        )],
        cx,
    );
    let (handle, mut cx) = open(cx);
    go_to(2, handle, &mut cx);

    assert!(exists(&mut cx, "welcome-shortcut-section"));
    assert!(exists(&mut cx, "welcome-shortcut-problem-slot"));
}

#[gpui::test]
fn the_shortcut_page_has_no_problem_note_when_the_shortcut_works(cx: &mut TestAppContext) {
    app(&[("global_shortcut", json!("Super+Shift+Space"))], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(2, handle, &mut cx);
    assert!(exists(&mut cx, "welcome-shortcut-section"));
    assert!(!exists(&mut cx, "welcome-shortcut-problem-slot"));
}

#[gpui::test]
fn there_is_no_how_it_works_page(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(4, handle, &mut cx);
    for _ in 0..3 {
        click(&mut cx, "welcome-back");
    }
    assert_eq!(page(handle, &mut cx), 1);
    assert_eq!(snapshot(handle, &mut cx)["pages"], 4);
}

// =========================================================
// A platform without a global shortcut or a login item
// =========================================================

/// A fake platform with `features`.
fn fake_with(features: Features) -> Fake {
    let fake = Fake::new();
    fake.state().features = features;
    fake
}

#[gpui::test]
fn without_a_global_shortcut_the_shortcut_page_explains_the_desktop_shortcut(
    cx: &mut TestAppContext,
) {
    let features = Features {
        global_shortcut: false,
        ..Features::ALL
    };
    app_on(fake_with(features), &[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(2, handle, &mut cx);

    assert!(exists(&mut cx, "welcome-desktop-shortcut"));
    assert!(!exists(&mut cx, "welcome-shortcut-section"));
}

/// No shortcut is stored, which on a platform with global shortcuts
/// heads the last page "Almost set".
#[gpui::test]
fn without_a_global_shortcut_the_last_page_asks_for_the_desktop_shortcut(cx: &mut TestAppContext) {
    let features = Features {
        global_shortcut: false,
        ..Features::ALL
    };
    app_on(
        fake_with(features),
        &[],
        &[(GlobalShortcut::KEY, ShortcutProblem::Missing)],
        cx,
    );
    let (handle, mut cx) = open(cx);
    go_to(4, handle, &mut cx);

    assert_eq!(snapshot(handle, &mut cx)["heading"], "You're set");
    assert!(exists(&mut cx, "welcome-desktop-instruction"));
    assert!(!exists(&mut cx, "welcome-keys"));
    assert!(!exists(&mut cx, "welcome-done-problem"));
    assert!(!exists(&mut cx, "welcome-go-back-to-shortcut"));
}

#[gpui::test]
fn without_a_login_item_the_third_page_holds_only_updates(cx: &mut TestAppContext) {
    let features = Features {
        login_item: false,
        ..Features::ALL
    };
    let rig = app_on(fake_with(features), &[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(2, handle, &mut cx);
    assert_eq!(snapshot(handle, &mut cx)["forward_label"], "Next: Updates");

    go_to(3, handle, &mut cx);
    assert_eq!(snapshot(handle, &mut cx)["heading"], "Updates");
    assert!(!exists(&mut cx, "welcome-login-switch"));
    assert!(exists(&mut cx, "welcome-checks-switch"));
    assert!(
        !rig.platform
            .calls()
            .iter()
            .any(|call| call.starts_with("LoginItem::")),
        "{:?}",
        rig.platform.calls()
    );
}

// =========================================================
// The page of startup and updates
// =========================================================

#[gpui::test]
fn launch_at_login_shows_the_login_item_and_changes_it(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);
    assert_eq!(snapshot(handle, &mut cx)["launch_at_login"], false);

    click(&mut cx, "welcome-login-switch");
    assert_eq!(snapshot(handle, &mut cx)["launch_at_login"], true);
    assert!(rig.platform.state().login_enabled);

    click(&mut cx, "welcome-login-switch");
    assert_eq!(snapshot(handle, &mut cx)["launch_at_login"], false);
    assert!(!rig.platform.state().login_enabled);
}

/// The refusal the welcome shows for launch at login, if any.
fn login_error(handle: WindowHandle<Welcome>, cx: &mut VisualTestContext) -> Option<String> {
    handle
        .read_with(cx, |welcome, cx| welcome.model.read(cx).login_error(cx))
        .expect("the window is open")
}

#[gpui::test]
fn a_refused_login_change_shows_the_reason_on_the_choices_page(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    rig.platform.fail("LoginItem::set_enabled");
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);
    assert!(!exists(&mut cx, "welcome-login-error"));

    click(&mut cx, "welcome-login-switch");

    assert!(
        exists(&mut cx, "welcome-login-error"),
        "the refusal has a line below the switch"
    );
    let sentence = login_error(handle, &mut cx).expect("the refusal is worded");
    assert!(
        sentence.starts_with("Launch at login could not be changed: "),
        "{sentence}"
    );
    assert_eq!(snapshot(handle, &mut cx)["launch_at_login"], false);
}

#[gpui::test]
fn the_reason_goes_with_the_next_change(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    rig.platform.fail("LoginItem::set_enabled");
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);
    click(&mut cx, "welcome-login-switch");
    assert!(exists(&mut cx, "welcome-login-error"));

    rig.platform
        .state()
        .failing
        .remove("LoginItem::set_enabled");
    click(&mut cx, "welcome-login-switch");

    assert!(!exists(&mut cx, "welcome-login-error"));
    assert_eq!(snapshot(handle, &mut cx)["launch_at_login"], true);
}

#[gpui::test]
fn no_reason_shows_while_nothing_failed(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);
    click(&mut cx, "welcome-login-switch");
    assert!(!exists(&mut cx, "welcome-login-error"));
    assert_eq!(login_error(handle, &mut cx), None);
}

#[test]
fn the_login_error_line_is_an_alert_named_by_its_text() {
    use gpui::{Element as _, Role, accesskit::Node};
    let line = login_error_alert("Launch at login could not be changed: no".to_owned());
    assert_eq!(line.a11y_role(), Some(Role::Alert));
    let mut node = Node::new(Role::Alert);
    line.write_a11y_info(&mut node);
    assert_eq!(
        node.label(),
        Some("Launch at login could not be changed: no")
    );
}

#[gpui::test]
fn a_long_system_error_stays_inside_the_smallest_window(cx: &mut TestAppContext) {
    let long = "The system did not accept this shortcut, so it does not work. ".repeat(6);
    let (_rig, handle, mut visual) = done_with_problem(
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg(long),
        },
        cx,
    );
    let (width, height) = MINIMUM_SIZE;
    visual.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
    visual.run_until_parked();

    let window = f32::from(visual.update(|window, _| window.bounds().size.height));
    assert_eq!(window, height, "the window is at its smallest size");
    for selector in [
        "welcome-done-problem",
        "welcome-go-back-to-shortcut",
        "welcome-open-launcher",
    ] {
        let bounds = visual.debug_bounds(selector).expect(selector);
        assert!(
            f32::from(bounds.bottom()) <= window,
            "{selector} ends at {} of a window {window} high",
            f32::from(bounds.bottom())
        );
    }
    assert_eq!(page(handle, &mut visual), 4);
}

#[gpui::test]
fn both_switches_stay_inside_the_page(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);
    let page = cx.debug_bounds("welcome-page").expect("the page");
    for selector in ["welcome-login-switch", "welcome-checks-switch"] {
        let switch = cx.debug_bounds(selector).expect(selector);
        assert!(
            switch.right() <= page.right() && switch.left() >= page.left(),
            "{selector} at {switch:?} lies outside the page {page:?}"
        );
    }
}

#[gpui::test]
fn launch_at_login_starts_on_when_the_login_item_is_on(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    rig.platform.state().login_enabled = true;
    let (handle, mut cx) = open(cx);
    assert_eq!(snapshot(handle, &mut cx)["launch_at_login"], true);
}

#[gpui::test]
fn automatic_checks_are_on_for_someone_never_asked(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    assert_eq!(snapshot(handle, &mut cx)["automatic_checks"], true);
}

#[gpui::test]
fn a_stored_answer_prefills_automatic_checks(cx: &mut TestAppContext) {
    app(&[(UpdatesAutomaticChecks::KEY, json!(false))], &[], cx);
    let (handle, mut cx) = open(cx);
    assert_eq!(snapshot(handle, &mut cx)["automatic_checks"], false);
}

#[gpui::test]
fn the_checks_switch_changes_the_answer_without_storing_it(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);

    click(&mut cx, "welcome-checks-switch");
    assert_eq!(snapshot(handle, &mut cx)["automatic_checks"], false);
    cx.run_until_parked();
    assert!(rig.settings.writes().is_empty());
}

#[gpui::test]
fn no_answer_is_handed_over_before_the_last_page(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);
    assert_eq!(answer_handed_over(&rig.state), None);
}

// =========================================================
// Focus on the last page
// =========================================================

fn heading_focus(handle: WindowHandle<Welcome>, cx: &mut VisualTestContext) -> gpui::FocusHandle {
    handle
        .read_with(cx, |welcome, _| welcome.heading_focus.clone())
        .expect("the window is open")
}

#[gpui::test]
fn the_last_page_puts_focus_on_its_heading(cx: &mut TestAppContext) {
    app(&[(STORED.0, STORED.1())], &[], cx);
    let (handle, mut visual) = open(cx);
    for _ in 0..3 {
        press(&mut visual, "enter");
    }
    assert_eq!(page(handle, &mut visual), 4);
    let heading = heading_focus(handle, &mut visual);
    assert!(
        visual.update(|window, _| heading.is_focused(window)),
        "the heading of the last page holds focus"
    );
}

#[gpui::test]
fn return_on_the_last_page_does_not_finish_the_welcome(cx: &mut TestAppContext) {
    app(&[(STORED.0, STORED.1())], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);

    press(&mut visual, "enter");

    assert_eq!(page(handle, &mut visual), 4);
    drop(visual);
    assert!(is_open(cx));
}

#[gpui::test]
fn the_heading_is_no_tab_stop(cx: &mut TestAppContext) {
    app(&[(STORED.0, STORED.1())], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    let heading = heading_focus(handle, &mut visual);
    assert!(
        !testing::tab_order(&mut visual, true).contains(&heading),
        "Tab skips the heading"
    );
}

#[gpui::test]
fn tab_from_the_heading_reaches_open_the_launcher(cx: &mut TestAppContext) {
    app(&[(STORED.0, STORED.1())], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);

    press(&mut visual, "tab");
    press(&mut visual, "enter");
    drop(visual);
    cx.run_until_parked();

    assert!(
        !is_open(cx),
        "Tab reached the button that opens the launcher"
    );
}

#[gpui::test]
fn tab_from_the_heading_reaches_the_way_back_when_the_shortcut_does_not_work(
    cx: &mut TestAppContext,
) {
    let (_rig, handle, mut visual) = done_with_problem(
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg("taken"),
        },
        cx,
    );
    press(&mut visual, "tab");
    press(&mut visual, "enter");

    assert_eq!(page(handle, &mut visual), 2);
}

#[gpui::test]
fn going_back_from_the_last_page_by_the_arrow_returns_focus_to_the_forward_button(
    cx: &mut TestAppContext,
) {
    app(&[(STORED.0, STORED.1())], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    click(&mut visual, "welcome-back");
    let forward = handle
        .read_with(&visual, |welcome, _| welcome.forward_focus.clone())
        .expect("the window is open");
    assert_eq!(page(handle, &mut visual), 3);
    assert!(visual.update(|window, _| forward.is_focused(window)));
}

// =========================================================
// Keys survive a focused element that goes away
// =========================================================

#[gpui::test]
fn a_go_back_button_that_goes_away_while_focused_leaves_the_windows_keys_working(
    cx: &mut TestAppContext,
) {
    let (rig, handle, mut visual) = done_with_problem(
        ShortcutProblem::Rejected {
            error: torchsnap_base::error::SharedError::msg("taken"),
        },
        cx,
    );
    let root = handle
        .read_with(&visual, |welcome, cx| welcome.focus_handle(cx))
        .expect("the window is open");
    press(&mut visual, "tab");
    assert!(exists(&mut visual, "welcome-go-back-to-shortcut"));
    assert!(!visual.update(|window, _| root.is_focused(window)));

    // The shortcut starts to work, so the button that has focus is gone.
    rig.shortcuts.replace([]);
    visual.run_until_parked();
    assert!(!exists(&mut visual, "welcome-go-back-to-shortcut"));

    let column = handle
        .read_with(&visual, |welcome, _| welcome.done_focus.clone())
        .expect("the window is open");
    assert!(
        visual.update(|window, _| column.is_focused(window)),
        "focus landed on the page, which is drawn, and not on the window"
    );
    press(&mut visual, "tab");
    assert!(
        !visual.update(|window, _| column.is_focused(window) || root.is_focused(window)),
        "Tab, bound under the window's key context, moves focus on"
    );
}

// =========================================================
// The last page and finishing
// =========================================================

#[gpui::test]
fn reaching_the_last_page_hands_over_the_answer(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);
    click(&mut cx, "welcome-checks-switch");
    click(&mut cx, "welcome-forward");
    assert_eq!(answer_handed_over(&rig.state), Some(false));
}

#[gpui::test]
fn going_back_from_the_last_page_withdraws_the_answer(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, mut cx) = open(cx);
    go_to(3, handle, &mut cx);
    click(&mut cx, "welcome-checks-switch");
    click(&mut cx, "welcome-forward");
    click(&mut cx, "welcome-back");
    assert_eq!(answer_handed_over(&rig.state), None);
}

#[gpui::test]
fn the_open_launcher_link_finishes_the_welcome(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);

    click(&mut visual, "welcome-open-launcher");
    drop(visual);
    cx.run_until_parked();

    assert!(!is_open(cx));
    assert_eq!(LAUNCHER_SHOWN.get(), 1);
    assert_eq!(
        rig.settings.stored(UpdatesAutomaticChecks::KEY),
        Some(json!(true))
    );
    assert_eq!(
        rig.settings.stored(WelcomeSeenRevision::KEY),
        Some(json!(WELCOME_REVISION))
    );
}

#[gpui::test]
fn the_launcher_shortcut_finishes_the_welcome_from_the_last_page(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    drop(visual);

    assert!(cx.update(lifecycle::launcher_shortcut_pressed));
    cx.run_until_parked();

    assert!(!is_open(cx));
    assert_eq!(
        rig.settings.stored(WelcomeSeenRevision::KEY),
        Some(json!(WELCOME_REVISION))
    );
}

#[gpui::test]
fn the_launcher_shortcut_does_not_finish_the_welcome_before_the_last_page(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(3, handle, &mut visual);
    drop(visual);

    assert!(!cx.update(lifecycle::launcher_shortcut_pressed));
    assert!(is_open(cx));
    assert!(rig.settings.writes().is_empty());
}

// =========================================================
// Closing
// =========================================================

#[gpui::test]
fn the_close_button_is_disabled_from_the_start(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (_handle, _cx) = open(cx);
    assert!(
        rig.platform
            .state()
            .calls
            .contains(&"AuxiliaryWindow::set_close_enabled false".to_owned())
    );
}

#[gpui::test]
fn the_window_refuses_to_close_on_every_page(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    for number in 1..=4 {
        go_to(number, handle, &mut visual);
        assert!(
            !cx.update(|cx| registry::close(WindowId::Welcome, cx)),
            "page {number}"
        );
        assert!(is_open(cx));
    }
}

/// A Linux desktop that leaves the frame to the app shows the welcome's
/// bar without a close button, and its own close (Alt+F4) is refused.
#[gpui::test]
fn the_drawn_bar_offers_no_close_and_the_systems_close_is_refused(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    visual.simulate_window_decorations_change(
        handle.into(),
        gpui::Decorations::Client {
            tiling: gpui::Tiling::default(),
        },
    );
    visual.run_until_parked();
    assert!(exists(&mut visual, "window-button-minimize"));
    assert!(!exists(&mut visual, "window-button-close"));
    assert!(!visual.simulate_close());
    visual.run_until_parked();
    assert!(is_open(cx));
}

#[gpui::test]
fn a_finished_window_releases_its_models_and_resets_the_state(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    let weak = handle.entity(&visual).expect("the root").downgrade();
    let model = handle
        .read_with(&visual, |welcome, _| welcome.model.downgrade())
        .expect("the window is open");
    drop(visual);

    assert!(cx.update(lifecycle::finish_from_link));
    cx.run_until_parked();

    weak.assert_released();
    model.assert_released();
    assert!(!rig.state.may_close());
}

#[gpui::test]
fn a_reopened_welcome_starts_on_its_first_page(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let (handle, visual) = open(cx);
    let mut visual = visual;
    go_to(4, handle, &mut visual);
    drop(visual);
    assert!(cx.update(lifecycle::finish_from_link));
    cx.run_until_parked();
    assert_eq!(answer_handed_over(&rig.state), None);

    let (handle, mut visual) = open(cx);
    assert_eq!(page(handle, &mut visual), 1);
}

#[gpui::test]
fn show_welcome_on_an_open_window_keeps_its_page(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(3, handle, &mut visual);
    cx.update(|cx| registry::open(OpenRequest::Welcome, cx))
        .expect("brings it forward");
    assert_eq!(page(handle, &mut visual), 3);
}

// =========================================================
// Keyboard, size and motion
// =========================================================

#[gpui::test]
fn the_bindings_have_handlers_and_tab_walks_the_controls(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let (handle, mut visual) = open(cx);
    let focus = handle
        .read_with(&visual, |welcome, cx| welcome.focus_handle(cx))
        .expect("the window is open");
    visual.update(|window, cx| {
        testing::assert_bindings_have_handlers(
            window,
            &focus,
            &keys().bindings(gpui::OperatingSystem::Mac),
            cx,
        );
    });
    let forward = testing::tab_order(&mut visual, true);
    assert!(!forward.is_empty(), "the forward button is a tab stop");
}

#[gpui::test]
fn the_window_has_the_planned_size_and_a_transparent_title_bar(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    let options = cx.update(|cx| Welcome::options(&(), cx));
    let Some(gpui::WindowBounds::Windowed(bounds)) = options.window_bounds else {
        panic!("a windowed window");
    };
    assert_eq!(
        (f32::from(bounds.size.width), f32::from(bounds.size.height)),
        (640.0, 520.0)
    );
    let minimum = options.window_min_size.expect("a minimum size");
    assert_eq!(
        (f32::from(minimum.width), f32::from(minimum.height)),
        (560.0, 480.0)
    );
    let titlebar = options.titlebar.expect("a title bar");
    assert!(titlebar.appears_transparent);
    assert_eq!(titlebar.title.as_deref(), Some(WindowId::Welcome.title()));
}

/// Where the first frame of the first page sits, with Reduce Motion as
/// given.
fn first_frame_top(reduce_motion: bool, cx: &mut TestAppContext) -> f32 {
    app(&[], &[], cx);
    cx.update(|cx| Theme::set_reduce_motion(reduce_motion, cx));
    let (_handle, mut visual) = open(cx);
    let bounds = visual.debug_bounds("welcome-page").expect("the page");
    f32::from(bounds.origin.y)
}

#[gpui::test]
fn a_page_starts_low_and_settles_into_place(cx: &mut TestAppContext) {
    let low = first_frame_top(false, cx);
    let resting = first_frame_top(true, cx);
    // The animation runs on the wall clock, so the frame the test draws
    // may be a few milliseconds in: below its place, by at most 6 points.
    let offset = low - resting;
    assert!(offset > 0.0 && offset <= 6.0, "{offset}");
}

#[gpui::test]
fn reduce_motion_shows_a_page_in_place_at_once(cx: &mut TestAppContext) {
    app(&[], &[], cx);
    cx.update(|cx| Theme::set_reduce_motion(true, cx));
    let (handle, mut visual) = open(cx);
    let first = visual.debug_bounds("welcome-page").expect("the page");
    click(&mut visual, "welcome-forward");
    let second = visual.debug_bounds("welcome-page").expect("the page");
    assert_eq!(first.origin.y, second.origin.y);
    assert_eq!(page(handle, &mut visual), 2);
}

// =========================================================
// The mascot
// =========================================================

#[gpui::test]
fn snappy_stands_on_the_last_page_when_the_export_is_there(cx: &mut TestAppContext) {
    let rig = app(&[], &[], cx);
    let resources = tempfile::tempdir().expect("tempdir");
    crate::test_support::mascot_set::link_pack_into(resources.path());
    rig.platform.state().resource_dir = Some(resources.path().to_path_buf());

    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    assert!(exists(&mut visual, "welcome-mascot"));
}

#[gpui::test]
fn the_last_page_has_no_mascot_without_the_export(cx: &mut TestAppContext) {
    app(&[("global_shortcut", json!("Super+Shift+Space"))], &[], cx);
    let (handle, mut visual) = open(cx);
    go_to(4, handle, &mut visual);
    assert!(!exists(&mut visual, "welcome-mascot"));
    assert!(exists(&mut visual, "welcome-keys"));
}

#[test]
fn the_heading_element_carries_the_text_it_is_given() {
    use gpui::{Element as _, Role, accesskit::Node};

    let heading = heading(
        Page::Done,
        Page::Done.heading_for(false, Features::ALL),
        &Metrics::standard(),
    );
    let mut node = Node::new(Role::Heading);
    heading.write_a11y_info(&mut node);
    assert_eq!(node.label(), Some("Almost set"));
}

#[test]
fn every_page_heading_is_a_level_one_heading_with_its_own_id() {
    use gpui::{Element as _, Role, accesskit::Node};
    use std::collections::HashSet;

    let pages = [Page::Welcome, Page::Shortcut, Page::Choices, Page::Done];
    let mut ids = HashSet::new();
    for page in pages {
        let heading = heading(page, page.heading(), &Metrics::standard());
        assert_eq!(heading.a11y_role(), Some(Role::Heading), "{page:?}");
        let mut node = Node::new(Role::Heading);
        heading.write_a11y_info(&mut node);
        assert_eq!(node.label(), Some(page.heading()), "{page:?}");
        assert_eq!(node.level(), Some(1), "{page:?}");
        ids.insert(gpui::Element::id(&heading).expect("a heading has an id"));
    }
    assert_eq!(ids.len(), pages.len());
}

#[test]
fn a_page_fades_in_over_280_ms_from_six_points_below() {
    assert_eq!(PAGE_FADE_DURATION, Duration::from_millis(280));
    assert_eq!(fade_step(0.0), (0.0, 6.0));
    assert_eq!(fade_step(1.0), (1.0, 0.0));
    let (opacity, offset) = fade_step(0.5);
    assert!(opacity > 0.5, "ease-out is ahead of linear: {opacity}");
    assert!((offset - 6.0 * (1.0 - opacity)).abs() < 1e-6);
}

#[test]
fn a_progress_outside_the_range_is_clamped() {
    assert_eq!(fade_step(-1.0), fade_step(0.0));
    assert_eq!(fade_step(2.0), fade_step(1.0));
}
