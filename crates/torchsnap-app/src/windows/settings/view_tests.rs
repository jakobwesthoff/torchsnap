// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shell's window tests: behaviour over
//! fake ports, bindings, release after close, tab order and the fixed
//! sizes.

use std::sync::Arc;

use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use torchsnap_platform::fake::Fake;
use torchsnap_platform::{Features, Platform};

use super::*;
use crate::app::app_state::{AppState, Models};
use crate::models::gadgets::MIN_RETRY_DISPLAY_DURATION;
use crate::models::launcher_session::LauncherSession;
use crate::shell::spec::{OpenRequest, WindowId, WindowSpec};
use crate::shell::{registry, testing};
use crate::test_support::gadgets::{FakeGadgets, bundled, gadgets_model};
use crate::test_support::settings::{
    FakeSettings, MakeSettings, run_held_writes, settings_model, settings_model_held,
};
use crate::test_support::shortcuts::FakeShortcuts;
use crate::windows::settings::{MINIMUM_SIZE, WINDOW_SIZE, init, keys};

/// The sidebar items the shell has before any gadget.
const FIXED_ITEMS: usize = 6;

/// The tab stops of the General page, which the window starts on: its
/// four switches, the shortcut recorder, the Escape control, three buttons
/// and the website link.
const GENERAL_STOPS: usize = 10;

/// The app state with models over fakes, and the gadget fake to script.
fn app(cx: &mut TestAppContext, gadgets: &[(&str, &str)]) -> Arc<FakeGadgets> {
    app_over(cx, gadgets, FakeSettings::new([]))
}

/// [`app`] over a settings store the test keeps a handle to.
fn app_over(
    cx: &mut TestAppContext,
    gadgets: &[(&str, &str)],
    store: Arc<FakeSettings>,
) -> Arc<FakeGadgets> {
    app_over_on(cx, gadgets, store, settings_model)
}

/// [`app_over`] with the settings model `make_settings` builds, on a
/// platform with every feature whose services all refuse.
fn app_over_on(
    cx: &mut TestAppContext,
    gadgets: &[(&str, &str)],
    store: Arc<FakeSettings>,
    make_settings: MakeSettings,
) -> Arc<FakeGadgets> {
    let platform = Platform {
        features: Features::ALL,
        ..Platform::unsupported()
    };
    app_on_platform(cx, gadgets, store, make_settings, platform)
}

/// [`app_over_on`] on `platform`.
fn app_on_platform(
    cx: &mut TestAppContext,
    gadgets: &[(&str, &str)],
    store: Arc<FakeSettings>,
    make_settings: MakeSettings,
    platform: Platform,
) -> Arc<FakeGadgets> {
    let fake = FakeGadgets::new(gadgets.iter().map(|(id, name)| bundled(id, name)).collect());
    cx.update(|cx| {
        let settings = make_settings(store, cx);
        let gadgets = gadgets_model(fake.clone(), settings.clone(), cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let mut state = AppState::new(platform);
        state.models = Some(Models {
            settings,
            gadgets,
            launcher_session,
        });
        cx.set_global(state);
        crate::models::shortcuts::init(FakeShortcuts::new([]), cx);
        crate::test_support::maintenance::install_stores(cx);
        crate::test_support::app::on_test_executor(cx);
        init(cx);
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
    });
    fake
}

fn open_at(
    cx: &mut TestAppContext,
    section: Option<&str>,
) -> (WindowHandle<Settings>, VisualTestContext) {
    let request = OpenRequest::Settings {
        section: section.map(str::to_owned),
    };
    testing::open(request, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<Settings>(cx))
        .expect("the window is open");
    let visual = VisualTestContext::from_window(handle.into(), cx);
    visual.run_until_parked();
    (handle, visual)
}

fn snapshot(handle: WindowHandle<Settings>, cx: &mut VisualTestContext) -> serde_json::Value {
    handle
        .read_with(cx, |settings, cx| settings.snapshot(cx))
        .expect("the window is open")
}

fn section(handle: WindowHandle<Settings>, cx: &mut VisualTestContext) -> String {
    snapshot(handle, cx)["section"]
        .as_str()
        .expect("a section id")
        .to_owned()
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), Modifiers::none());
}

// =========================================================
// Routing
// =========================================================

#[gpui::test]
fn a_fresh_window_starts_on_general(cx: &mut TestAppContext) {
    app(cx, &[]);
    let (handle, mut cx) = open_at(cx, None);
    assert_eq!(section(handle, &mut cx), "general");
}

#[gpui::test]
fn the_start_section_names_the_page(cx: &mut TestAppContext) {
    app(cx, &[("calculator", "Calculator")]);
    let (handle, mut cx) = open_at(cx, Some("calculator"));
    assert_eq!(section(handle, &mut cx), "calculator");
}

#[gpui::test]
fn an_unknown_start_section_opens_the_gadgets_page(cx: &mut TestAppContext) {
    app(cx, &[("calculator", "Calculator")]);
    let (handle, mut cx) = open_at(cx, Some("no-such-page"));
    assert_eq!(section(handle, &mut cx), "gadgets");
}

/// Asks the registry for the settings window from outside it, as the
/// tray does.
fn request(cx: &mut TestAppContext, section: Option<&str>) {
    let request = OpenRequest::Settings {
        section: section.map(str::to_owned),
    };
    cx.update(|cx| registry::open(request, cx)).expect("opens");
    cx.run_until_parked();
}

#[gpui::test]
fn reopening_with_a_section_moves_the_open_window(cx: &mut TestAppContext) {
    app(cx, &[("calculator", "Calculator")]);
    let (handle, mut window) = open_at(cx, None);
    request(cx, Some("calculator"));
    assert_eq!(section(handle, &mut window), "calculator");
    request(cx, Some("nowhere"));
    assert_eq!(section(handle, &mut window), "gadgets");
}

#[gpui::test]
fn reopening_without_a_section_keeps_the_page(cx: &mut TestAppContext) {
    app(cx, &[]);
    let (handle, mut window) = open_at(cx, Some("appearance"));
    request(cx, None);
    assert_eq!(section(handle, &mut window), "appearance");
}

#[gpui::test]
fn a_closed_window_starts_over_on_the_next_open(cx: &mut TestAppContext) {
    app(cx, &[]);
    let (_, cx_visual) = open_at(cx, Some("frecency"));
    drop(cx_visual);
    assert!(cx.update(|cx| registry::close(WindowId::Settings, cx)));
    cx.run_until_parked();
    let (handle, mut cx) = open_at(cx, None);
    assert_eq!(section(handle, &mut cx), "general");
}

#[gpui::test]
fn the_page_of_a_gadget_that_left_the_list_shows_the_gadgets_page(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator")]);
    let (handle, mut cx) = open_at(cx, Some("calculator"));
    fake.set_gadgets(Vec::new());
    cx.update(|_, cx| crate::test_support::gadgets::reread_list(cx));
    cx.run_until_parked();
    assert_eq!(section(handle, &mut cx), "gadgets");
}

#[gpui::test]
fn an_install_request_switches_to_the_gadgets_page(cx: &mut TestAppContext) {
    app(cx, &[]);
    let (handle, mut cx) = open_at(cx, Some("appearance"));
    handle
        .update(&mut cx, |settings, _, cx| settings.show_install_queue(cx))
        .expect("the window is open");
    assert_eq!(section(handle, &mut cx), "gadgets");
}

#[gpui::test]
fn the_snapshot_lists_the_pages_in_sidebar_order(cx: &mut TestAppContext) {
    app(cx, &[("calculator", "Calculator"), ("bangs", "Bangs")]);
    let (handle, mut cx) = open_at(cx, None);
    assert_eq!(
        snapshot(handle, &mut cx)["sections"],
        serde_json::json!([
            "general",
            "gadgets",
            "appearance",
            "frecency",
            "website-metadata",
            "developer",
            "calculator",
            "bangs"
        ])
    );
}

// =========================================================
// Sidebar
// =========================================================

#[gpui::test]
fn clicking_a_sidebar_item_shows_its_page(cx: &mut TestAppContext) {
    app(cx, &[("calculator", "Calculator")]);
    let (handle, mut cx) = open_at(cx, None);
    click(&mut cx, "sidebar-item-settings-nav-appearance");
    assert_eq!(section(handle, &mut cx), "appearance");
    click(&mut cx, "sidebar-item-settings-nav-calculator");
    assert_eq!(section(handle, &mut cx), "calculator");
}

#[gpui::test]
fn a_click_on_a_sidebar_item_shows_no_focus_ring_but_a_key_does(cx: &mut TestAppContext) {
    use torchsnap_ui::test_support::ring::{keyboard_input, ring_quad};

    app(cx, &[]);
    let (_, mut cx) = open_at(cx, None);
    // A key before the click, as when the window was reached from the
    // keyboard, must not leave the ring on a row the pointer then picks.
    keyboard_input(&mut cx);
    click(&mut cx, "sidebar-item-settings-nav-gadgets");
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(ring_quad(&mut cx).is_none(), "a click shows the ring");
    keyboard_input(&mut cx);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(ring_quad(&mut cx).is_some(), "a key does not show the ring");
}

#[gpui::test]
fn without_gadgets_the_sidebar_has_no_gadgets_group(cx: &mut TestAppContext) {
    app(cx, &[]);
    let (_, mut cx) = open_at(cx, None);
    assert!(
        cx.debug_bounds("sidebar-item-settings-nav-website-metadata")
            .is_some()
    );
    assert_eq!(sidebar::order(&[]).len(), FIXED_ITEMS);
}

// =========================================================
// The failed-start card
// =========================================================

#[gpui::test]
fn a_failed_gadget_shows_its_reason_and_retry_starts_it_again(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator")]);
    fake.set_failures([("calculator", "no memory")]);
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("banner-action").is_some(),
        "the card shows Retry"
    );

    click(&mut cx, "banner-action");
    cx.run_until_parked();

    assert!(fake.calls().contains(&"retry_enable calculator".to_owned()));
    assert!(
        cx.debug_bounds("banner-action").is_none(),
        "Retrying... has no button"
    );
    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();
    assert!(cx.debug_bounds("banner-action").is_some());
}

#[gpui::test]
fn the_page_of_a_failed_gadget_removed_on_restart_offers_no_retry(cx: &mut TestAppContext) {
    use crate::test_support::install::{FakeInstall, install_model, pending_gadget};
    let fake = app(cx, &[("calculator", "Calculator")]);
    fake.set_failures([("calculator", "no memory")]);
    cx.update(|cx| {
        let removal = pending_gadget(torchsnap_install::pending::PendingKind::Uninstalled);
        let installs = FakeInstall::new(Vec::new(), vec![("calculator", removal)]);
        crate::models::install::provide(install_model(installs, cx), cx);
    });
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("gadget-banner").is_some(),
        "the page still says why it failed"
    );
    assert!(cx.debug_bounds("banner-action").is_none(), "no Retry");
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
fn tab_still_works_after_the_pressed_retry_button_turns_into_a_notice(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator")]);
    fake.set_failures([("calculator", "no memory")]);
    cx.update(|cx| cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac)));
    let (handle, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();
    // The tab stops are the sidebar, then Retry.
    cx.simulate_keystrokes("tab tab");
    cx.run_until_parked();
    press_and_release(&mut cx, "enter");
    assert!(fake.calls().contains(&"retry_enable calculator".to_owned()));
    assert!(
        cx.debug_bounds("banner-action").is_none(),
        "the button the focus was on is gone"
    );

    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    let root = handle
        .read_with(&cx, |settings, cx| settings.focus_handle(cx))
        .expect("the window is open");
    let focused = cx.update(|window, cx| window.focused(cx));
    assert!(
        focused.is_some_and(|focused| focused != root),
        "Tab moved focus on to a control of the window"
    );
}

#[gpui::test]
fn no_card_shows_for_a_gadget_that_runs_or_on_other_pages(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator"), ("bangs", "Bangs")]);
    fake.set_failures([("bangs", "boom")]);
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();
    assert!(cx.debug_bounds("banner-action").is_none());
    click(&mut cx, "sidebar-item-settings-nav-general");
    assert!(cx.debug_bounds("banner-action").is_none());
    click(&mut cx, "sidebar-item-settings-nav-bangs");
    assert!(cx.debug_bounds("banner-action").is_some());
}

#[gpui::test]
fn a_crash_note_of_a_gadget_that_is_switched_on_shows_a_banner(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator")]);
    fake.set_crashes([("calculator", "call the gadget's search(): wasm trap")]);
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("gadget-banner").is_some(),
        "a crash leaves the switch on, so the page says why it is off"
    );
}

#[gpui::test]
fn the_page_of_a_crashed_gadget_says_why_and_its_retry_starts_it_again(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator")]);
    fake.set_crashes([("calculator", "call the gadget's search(): wasm trap")]);
    fake.script_retry("calculator", Ok(()), None);
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("gadget-banner").is_some(),
        "the banner shows"
    );
    click(&mut cx, "banner-action");
    cx.run_until_parked();
    assert!(fake.calls().contains(&"retry_enable calculator".to_owned()));
    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("gadget-banner").is_none(),
        "a start of the gadget clears it"
    );
}

#[gpui::test]
fn the_page_of_a_running_gadget_shows_the_problem_it_reported_and_offers_no_retry(
    cx: &mut TestAppContext,
) {
    let fake = app(cx, &[("calculator", "Calculator")]);
    fake.set_problems([("calculator", "the token expired")]);
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("gadget-banner").is_some(),
        "the banner shows"
    );
    assert!(cx.debug_bounds("banner-action").is_none(), "no Retry");

    fake.set_problems([]);
    cx.run_until_parked();
    assert!(cx.debug_bounds("gadget-banner").is_none());
}

#[gpui::test]
fn the_page_of_a_gadget_shows_every_notice_of_it(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator")]);
    fake.set_failures([("calculator", "no memory")]);
    fake.set_problems([("calculator", "the token expired")]);
    fake.set_host_notes([(
        "calculator",
        vec!["a call took too long", "a picture hangs"],
    )]);
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();

    for card in [
        "start-failure-calculator",
        "problem-calculator",
        "host-note-calculator-0",
        "host-note-calculator-1",
    ] {
        assert!(cx.debug_bounds(card).is_some(), "{card}");
    }
}

#[gpui::test]
fn the_page_of_a_switched_off_gadget_shows_the_hosts_notes(cx: &mut TestAppContext) {
    let fake = app_over(
        cx,
        &[("calculator", "Calculator")],
        FakeSettings::new([("enabled.calculator", serde_json::json!(false))]),
    );
    fake.set_crashes([("calculator", "wasm trap")]);
    fake.set_host_notes([("calculator", vec!["the SQL worker gave up"])]);
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("crash-calculator").is_none(),
        "a gadget that is off is not failed"
    );
    assert!(cx.debug_bounds("host-note-calculator-0").is_some());
}

#[gpui::test]
fn the_page_of_a_gadget_says_what_waits_for_a_restart(cx: &mut TestAppContext) {
    use crate::test_support::install::{FakeInstall, install_model, pending_gadget};
    let _fake = app(cx, &[("calculator", "Calculator")]);
    cx.update(|cx| {
        let removal = pending_gadget(torchsnap_install::pending::PendingKind::Uninstalled);
        let installs = FakeInstall::new(Vec::new(), vec![("calculator", removal)]);
        crate::models::install::provide(install_model(installs, cx), cx);
    });
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();

    assert!(cx.debug_bounds("gadget-restart-reason").is_some());
}

#[gpui::test]
fn the_page_of_a_gadget_lists_its_prefixes_and_marks_the_one_it_lost(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator"), ("bangs", "Bangs")]);
    fake.set_prefixes("calculator", &[("=", None), ("!", Some("bangs"))]);
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();

    assert!(cx.debug_bounds("gadget-prefix-=").is_some());
    assert!(cx.debug_bounds("gadget-prefix-!").is_some());
    assert!(cx.debug_bounds("gadget-prefix-conflict-=").is_none());
    assert!(cx.debug_bounds("gadget-prefix-conflict-!").is_some());

    fake.set_prefixes("calculator", &[]);
    cx.run_until_parked();
    assert!(cx.debug_bounds("gadget-prefix-=").is_none());
}

#[gpui::test]
fn the_page_of_a_gadget_lists_its_view_prefixes_apart_with_their_views(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator"), ("notes", "Notes")]);
    fake.set_prefixes("calculator", &[("calc ", None)]);
    fake.set_view_prefixes(
        "calculator",
        &[("=", "calc", None), ("n:", "history", Some("notes"))],
    );
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();

    assert!(cx.debug_bounds("gadget-prefixes-calculator").is_some());
    assert!(cx.debug_bounds("gadget-view-prefixes-calculator").is_some());
    assert!(cx.debug_bounds("gadget-view-prefix-=").is_some());
    assert!(cx.debug_bounds("gadget-view-prefix-n:").is_some());
    assert!(cx.debug_bounds("gadget-view-prefix-conflict-=").is_none());
    assert!(cx.debug_bounds("gadget-view-prefix-conflict-n:").is_some());
    assert!(
        cx.debug_bounds("gadget-prefix-=").is_none(),
        "a view prefix is not listed as a search prefix"
    );
}

#[test]
fn a_view_prefix_row_names_its_view_by_its_title_and_without_one_by_its_name() {
    use crate::windows::settings::pages::gadget::shown_view_name;
    use torchsnap_gadget_services::host_api::gadget_contract::PrefixClaim;
    let claim = |title: Option<&str>| PrefixClaim {
        prefix: "=".into(),
        lost_to: None,
        view: Some("calc".into()),
        view_title: title.map(str::to_owned),
    };
    assert_eq!(shown_view_name(&claim(Some("Calculator"))), "Calculator");
    assert_eq!(shown_view_name(&claim(None)), "calc");
    // A title that shows nothing never makes "Opens the  view".
    assert_eq!(shown_view_name(&claim(Some("  "))), "calc");
}

#[test]
fn a_view_prefix_row_names_its_view_and_the_owner_it_lost_to() {
    use crate::windows::settings::pages::gadget::view_prefix_text;
    assert_eq!(view_prefix_text("calc", None), "Opens the calc view");
    assert_eq!(
        view_prefix_text("history", Some("Notes")),
        "Opens the history view. Notes owns this prefix, so this gadget is not asked for it"
    );
}

// =========================================================
// Window contract
// =========================================================

#[test]
fn the_bindings_parse() {
    // `KeyBinding::new` panics on a keystroke it cannot parse.
    assert_eq!(keys().bindings(gpui::OperatingSystem::Mac).len(), 2);
}

#[gpui::test]
fn every_binding_has_a_handler(cx: &mut TestAppContext) {
    app(cx, &[]);
    let (handle, mut cx) = open_at(cx, None);
    let focus = handle
        .read_with(&cx, |settings, cx| settings.focus_handle(cx))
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
    app(cx, &[("calculator", "Calculator")]);
    testing::assert_released_after_close::<Settings>(
        OpenRequest::Settings { section: None },
        cx,
        || {},
    );
}

#[gpui::test]
fn tab_walks_the_sidebar_in_order_and_shift_tab_walks_back(cx: &mut TestAppContext) {
    app(cx, &[("calculator", "Calculator"), ("bangs", "Bangs")]);
    let (_, mut cx) = open_at(cx, None);
    let forward = testing::tab_order(&mut cx, true);
    // The sidebar is one stop, whatever the number of gadgets.
    assert_eq!(forward.len(), 1 + GENERAL_STOPS);
    let mut backward = testing::tab_order(&mut cx, false);
    backward.reverse();
    assert_eq!(forward, backward);
}

#[gpui::test]
fn tab_reaches_the_retry_button_after_the_sidebar(cx: &mut TestAppContext) {
    let fake = app(cx, &[("calculator", "Calculator")]);
    fake.set_failures([("calculator", "no memory")]);
    let (_, mut cx) = open_at(cx, Some("calculator"));
    cx.run_until_parked();
    let order = testing::tab_order(&mut cx, true);
    // The sidebar, the Retry button, then the gadget's enable switch.
    assert_eq!(order.len(), 1 + 1 + 1);
}

#[gpui::test]
fn the_window_has_its_size_and_the_page_fills_what_the_sidebar_leaves(cx: &mut TestAppContext) {
    app(cx, &[]);
    let (_, mut cx) = open_at(cx, None);
    let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
    let content = cx
        .debug_bounds("settings-content")
        .expect("the page column");
    assert_eq!(
        f32::from(sidebar.size.width),
        torchsnap_ui::layout::sidebar::Sidebar::WIDTH
    );
    assert_eq!(f32::from(sidebar.size.height), WINDOW_SIZE.1);
    assert_eq!(
        f32::from(content.size.width),
        WINDOW_SIZE.0 - f32::from(sidebar.size.width)
    );
    assert_eq!(f32::from(content.size.height), WINDOW_SIZE.1);
}

#[gpui::test]
fn at_the_minimum_size_the_page_keeps_a_usable_width(cx: &mut TestAppContext) {
    app(cx, &[]);
    let (_, mut cx) = open_at(cx, None);
    cx.simulate_resize(gpui::size(
        gpui::px(MINIMUM_SIZE.0),
        gpui::px(MINIMUM_SIZE.1),
    ));
    cx.run_until_parked();
    let content = cx
        .debug_bounds("settings-content")
        .expect("the page column");
    assert_eq!(
        f32::from(content.size.width),
        MINIMUM_SIZE.0 - torchsnap_ui::layout::sidebar::Sidebar::WIDTH
    );
    assert_eq!(f32::from(content.size.height), MINIMUM_SIZE.1);
}

#[gpui::test]
fn the_options_ask_for_the_specified_sizes(cx: &mut TestAppContext) {
    let options = cx.update(|cx| Settings::options(&None, cx));
    let Some(gpui::WindowBounds::Windowed(bounds)) = options.window_bounds else {
        panic!("a windowed window");
    };
    assert_eq!(
        (f32::from(bounds.size.width), f32::from(bounds.size.height)),
        WINDOW_SIZE
    );
    let minimum = options.window_min_size.expect("a minimum size");
    assert_eq!(
        (f32::from(minimum.width), f32::from(minimum.height)),
        MINIMUM_SIZE
    );
    let titlebar = options.titlebar.expect("a transparent title bar");
    assert!(titlebar.appears_transparent);
    assert!(titlebar.traffic_light_position.is_some());
    assert_eq!(
        titlebar.title.as_deref(),
        Some(crate::shell::spec::WindowId::Settings.title())
    );
}

// =========================================================
// Gadget icons
// =========================================================

#[gpui::test]
fn the_sidebar_asks_for_a_gadgets_image_icon(cx: &mut TestAppContext) {
    let fake = app(cx, &[]);
    let mut pictured = bundled("pictured", "Pictured");
    pictured.icon = torchsnap_gadget_manifest::GadgetIcon::Asset("icon.png".to_owned());
    fake.set_gadgets(vec![pictured]);
    cx.update(crate::test_support::gadgets::reread_list);

    let (_handle, _cx) = open_at(cx, None);

    assert!(
        fake.calls().contains(&"icon_image pictured".to_owned()),
        "the sidebar reads the icon file: {:?}",
        fake.calls()
    );
}

// =========================================================
// The standard window keys
// =========================================================

#[gpui::test]
fn cmd_w_typed_in_the_open_settings_window_closes_it(cx: &mut TestAppContext) {
    app(cx, &[]);
    cx.update(|cx| crate::app::keymap::install(gpui::OperatingSystem::Mac, cx));
    let (_, mut window) = open_at(cx, None);
    assert!(cx.update(|cx| registry::is_open(WindowId::Settings, cx)));

    // The keystroke goes through the keymap and the focused element, as a
    // press on the keyboard does, not straight to the action.
    window.simulate_keystrokes("cmd-w");
    cx.run_until_parked();

    assert!(!cx.update(|cx| registry::is_open(WindowId::Settings, cx)));
}

// =========================================================
// The frame the app draws
// =========================================================

/// The open settings window as a Linux desktop that leaves the frame to
/// the app shows it, untiled.
fn open_with_a_drawn_frame(cx: &mut TestAppContext) -> VisualTestContext {
    app(cx, &[]);
    let (handle, window) = open_at(cx, None);
    window.simulate_window_decorations_change(
        handle.into(),
        gpui::Decorations::Client {
            tiling: gpui::Tiling::default(),
        },
    );
    window.run_until_parked();
    window
}

#[gpui::test]
fn the_drawn_close_button_closes_the_window(cx: &mut TestAppContext) {
    let mut window = open_with_a_drawn_frame(cx);
    click(&mut window, "window-button-close");
    window.run_until_parked();
    assert!(!cx.update(|cx| registry::is_open(WindowId::Settings, cx)));
}

/// The drawn window buttons sit in the title bar's strip, which the
/// page and the sidebar leave free: the page under an opaque strip as
/// high as the bar, so the buttons never sit on its text when it scrolls.
#[gpui::test]
fn the_drawn_window_buttons_sit_in_a_strip_the_page_and_sidebar_leave_free(
    cx: &mut TestAppContext,
) {
    use torchsnap_ui::layout::window_chrome::WindowChrome;

    let mut window = open_with_a_drawn_frame(cx);
    let buttons = window
        .debug_bounds("window-buttons")
        .expect("the window buttons");
    let first_item = window
        .debug_bounds("sidebar-item-settings-nav-general")
        .expect("the first sidebar item");
    let content = window
        .debug_bounds("settings-content")
        .expect("the page column");
    let cover = window
        .debug_bounds("settings-title-bar-cover")
        .expect("the strip");
    assert!(buttons.bottom() <= first_item.top());
    assert_eq!(cover.origin, content.origin);
    assert_eq!(cover.size.width, content.size.width);
    assert_eq!(f32::from(cover.size.height), WindowChrome::TITLE_HEIGHT);
    assert!(buttons.top() >= cover.top() && buttons.bottom() <= cover.bottom());
}

// =========================================================
// A failed save
// =========================================================

/// Changes a setting of the General page through the model and lets its
/// drain run.
fn change_a_setting(cx: &mut VisualTestContext) {
    change_a_setting_to(false, cx);
}

/// [`change_a_setting`] to `value`. A value equal to the one the model
/// holds changes nothing, so a second change takes the other value.
fn change_a_setting_to(value: bool, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let settings = crate::app::app_state::models(cx).settings;
        settings.update(cx, |settings, cx| {
            settings.set_raw("frecency.enabled", serde_json::json!(value), cx);
        });
    });
    cx.executor()
        .advance_clock(crate::models::settings::QUIET_PERIOD);
    cx.run_until_parked();
}

fn shown_save_failure(
    handle: WindowHandle<Settings>,
    cx: &mut VisualTestContext,
) -> Option<String> {
    handle
        .read_with(cx, |settings, _| {
            settings.save.failure.as_ref().map(ToString::to_string)
        })
        .expect("the window is open")
}

#[gpui::test]
fn without_a_failure_the_window_shows_no_save_banner(cx: &mut TestAppContext) {
    app(cx, &[]);
    let (handle, mut cx) = open_at(cx, None);
    assert_eq!(shown_save_failure(handle, &mut cx), None);
    assert!(cx.debug_bounds("save-failure").is_none());
}

#[gpui::test]
fn a_failed_save_of_a_general_setting_shows_a_banner_with_the_cause(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over(cx, &[], store.clone());
    let (handle, mut cx) = open_at(cx, None);
    store.fail_saves();

    change_a_setting(&mut cx);

    assert_eq!(
        shown_save_failure(handle, &mut cx).as_deref(),
        Some("Could not save the settings: disk full")
    );
    assert!(cx.debug_bounds("save-failure").is_some());
}

#[gpui::test]
fn the_banner_sits_above_the_scrolling_page_and_stays_when_it_scrolls(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over(cx, &[], store.clone());
    let (handle, mut cx) = open_at(cx, None);
    store.fail_saves();
    change_a_setting(&mut cx);

    let banner = cx.debug_bounds("save-failure").expect("the banner shows");
    let scroll = cx
        .debug_bounds("settings-page-scroll")
        .expect("the page scrolls");
    assert!(
        banner.bottom() <= scroll.top(),
        "the banner is not part of the page"
    );

    handle
        .update(&mut cx, |settings, _, _| {
            settings.scroll.set_offset(point(px(0.), px(-200.)));
        })
        .expect("the window is open");
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("save-failure"), Some(banner));
}

#[gpui::test]
fn the_banner_shows_on_a_gadget_page_too(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over(cx, &[("calculator", "Calculator")], store.clone());
    let (handle, mut cx) = open_at(cx, Some("calculator"));
    store.fail_saves();

    change_a_setting(&mut cx);

    assert!(shown_save_failure(handle, &mut cx).is_some());
    assert!(cx.debug_bounds("save-failure").is_some());
}

#[gpui::test]
fn an_error_without_a_cause_shows_only_the_message(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over(cx, &[], store.clone());
    let (handle, mut cx) = open_at(cx, None);
    store.fail_saves_without_cause();

    change_a_setting(&mut cx);

    assert_eq!(
        shown_save_failure(handle, &mut cx).as_deref(),
        Some("Could not save the settings")
    );
}

#[gpui::test]
fn the_shortcut_row_keeps_its_own_message_while_the_banner_shows(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over(cx, &[], store.clone());
    let (_, mut cx) = open_at(cx, None);
    store.fail_saves();
    cx.update(|_, cx| {
        let settings = crate::app::app_state::models(cx).settings;
        settings.update(cx, |settings, cx| {
            settings.set_raw("global_shortcut", serde_json::json!("Control+K"), cx);
        });
    });
    cx.executor()
        .advance_clock(crate::models::settings::QUIET_PERIOD);
    cx.run_until_parked();

    assert!(cx.debug_bounds("save-failure").is_some());
    assert!(
        cx.debug_bounds("general-shortcut-save-error-slot")
            .is_some()
    );
}

#[gpui::test]
fn the_banner_clears_after_the_next_successful_save(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over(cx, &[], store.clone());
    let (handle, mut cx) = open_at(cx, None);
    store.fail_saves();
    change_a_setting(&mut cx);
    store.heal_saves();

    cx.update(|_, cx| {
        let settings = crate::app::app_state::models(cx).settings;
        settings.update(cx, |settings, cx| {
            settings.set_raw("frecency.enabled", serde_json::json!(true), cx);
        });
    });
    cx.executor()
        .advance_clock(crate::models::settings::QUIET_PERIOD);
    cx.run_until_parked();

    assert_eq!(shown_save_failure(handle, &mut cx), None);
    assert!(cx.debug_bounds("save-failure").is_none());
}

/// Clicks the Retry button of the save banner. The start-failure card
/// has a button of its own under another selector.
fn click_save_retry(cx: &mut VisualTestContext) {
    click(cx, "save-failure-action");
}

#[gpui::test]
fn retry_on_the_banner_saves_again(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over(cx, &[], store.clone());
    let (handle, mut cx) = open_at(cx, None);
    store.fail_saves();
    change_a_setting(&mut cx);
    store.heal_saves();

    click_save_retry(&mut cx);
    cx.run_until_parked();

    assert_eq!(shown_save_failure(handle, &mut cx), None);
    assert!(cx.debug_bounds("save-failure").is_none());
}

#[gpui::test]
fn retry_on_the_save_banner_does_not_retry_the_gadget(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    let fake = app_over(cx, &[("calculator", "Calculator")], store.clone());
    fake.set_failures([("calculator", "no memory")]);
    let (handle, mut cx) = open_at(cx, Some("calculator"));
    store.fail_saves();
    change_a_setting(&mut cx);
    store.heal_saves();
    assert!(
        cx.debug_bounds("banner-action").is_some(),
        "the gadget card shows Retry"
    );

    click_save_retry(&mut cx);
    cx.run_until_parked();

    assert_eq!(shown_save_failure(handle, &mut cx), None);
    assert!(!fake.calls().contains(&"retry_enable calculator".to_owned()));
}

#[gpui::test]
fn a_window_opened_after_the_failure_shows_the_banner_at_once(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over(cx, &[], store.clone());
    store.fail_saves();
    cx.update(|cx| {
        let settings = crate::app::app_state::models(cx).settings;
        settings.update(cx, |settings, cx| {
            settings.set_raw("frecency.enabled", serde_json::json!(false), cx);
        });
    });
    cx.executor()
        .advance_clock(crate::models::settings::QUIET_PERIOD);
    cx.run_until_parked();

    let (handle, mut cx) = open_at(cx, None);

    assert!(shown_save_failure(handle, &mut cx).is_some());
    assert!(cx.debug_bounds("save-failure").is_some());
}

fn shown_save_bar(handle: WindowHandle<Settings>, cx: &mut VisualTestContext) -> Option<SaveBar> {
    handle
        .read_with(cx, |settings, _| settings.save_bar())
        .expect("the window is open")
}

/// Runs the settings writes the held model keeps and what follows.
fn run_writes(cx: &mut VisualTestContext) {
    run_held_writes();
    cx.run_until_parked();
}

#[gpui::test]
fn a_retry_that_fails_again_shows_while_it_runs_and_alerts_again(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over_on(cx, &[], store.clone(), settings_model_held);
    let (handle, mut cx) = open_at(cx, None);
    store.fail_saves();
    change_a_setting(&mut cx);
    run_writes(&mut cx);
    let failed = shown_save_bar(handle, &mut cx).expect("the bar shows");
    assert!(failed.retry);

    click_save_retry(&mut cx);

    let running = shown_save_bar(handle, &mut cx).expect("the bar stays");
    assert_eq!(running.message.as_ref(), RETRYING_SAVE);
    assert_eq!(running.kind, BannerKind::Notice, "a status, not an alert");
    assert!(!running.retry);
    assert!(cx.debug_bounds("save-failure").is_some());
    assert!(
        cx.debug_bounds("save-failure-action").is_none(),
        "no second Retry while one runs"
    );

    run_writes(&mut cx);

    let again = shown_save_bar(handle, &mut cx).expect("the bar shows");
    assert_eq!(again.message, failed.message);
    assert_eq!(again.kind, BannerKind::Error);
    assert!(cx.debug_bounds("save-failure-action").is_some());
    // Only the message is a new node, which is announced; the bar and its
    // Retry button stay the nodes they were.
    assert_eq!(again.id, failed.id);
    assert_ne!(
        again.announcement, failed.announcement,
        "a new alert, which is announced"
    );
}

#[gpui::test]
fn a_retry_that_succeeds_removes_the_bar(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over_on(cx, &[], store.clone(), settings_model_held);
    let (handle, mut cx) = open_at(cx, None);
    store.fail_saves();
    change_a_setting(&mut cx);
    run_writes(&mut cx);
    store.heal_saves();

    click_save_retry(&mut cx);
    assert!(shown_save_bar(handle, &mut cx).is_some_and(|bar| !bar.retry));
    run_writes(&mut cx);

    assert_eq!(shown_save_bar(handle, &mut cx), None);
    assert!(cx.debug_bounds("save-failure").is_none());
}

#[gpui::test]
fn an_ordinary_change_that_fails_again_after_the_interval_is_a_new_alert(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over(cx, &[], store.clone());
    let (handle, mut cx) = open_at(cx, None);
    store.fail_saves();
    change_a_setting_to(false, &mut cx);
    let failed = shown_save_bar(handle, &mut cx).expect("the bar shows");

    cx.executor()
        .advance_clock(crate::models::settings::REALERT_DELAY);
    change_a_setting_to(true, &mut cx);

    let again = shown_save_bar(handle, &mut cx).expect("the bar shows");
    assert_eq!(again.id, failed.id);
    assert_eq!(again.kind, BannerKind::Error);
    assert_eq!(again.message, failed.message);
    assert_ne!(
        again.announcement, failed.announcement,
        "a new alert, which is announced"
    );
}

#[gpui::test]
fn a_new_alert_keeps_the_focus_on_retry(cx: &mut TestAppContext) {
    let store = FakeSettings::new([]);
    app_over_on(cx, &[], store.clone(), settings_model_held);
    cx.update(|cx| cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac)));
    let (handle, mut cx) = open_at(cx, None);
    store.fail_saves();
    change_a_setting_to(false, &mut cx);
    run_writes(&mut cx);
    let failed = shown_save_bar(handle, &mut cx).expect("the bar shows");
    // The tab stops are the sidebar, then the bar's Retry above the page.
    cx.simulate_keystrokes("tab tab");
    cx.run_until_parked();

    cx.executor()
        .advance_clock(crate::models::settings::REALERT_DELAY);
    change_a_setting_to(true, &mut cx);
    run_writes(&mut cx);
    let again = shown_save_bar(handle, &mut cx).expect("the bar shows");
    assert_ne!(again.announcement, failed.announcement, "announced again");
    press_and_release(&mut cx, "enter");

    let running = shown_save_bar(handle, &mut cx).expect("the bar stays");
    assert_eq!(
        running.message.as_ref(),
        RETRYING_SAVE,
        "Enter reached the Retry button the focus stayed on"
    );
}

// =========================================================
// The page's scrollbar
// =========================================================

/// The General page in a window on a system that hides idle scrollbars
/// when `hides`, after the frame the scrollbar asks for once it has seen
/// the layout. The page is taller than the window.
fn general_page_on(
    hides: bool,
    cx: &mut TestAppContext,
) -> (
    torchsnap_ui::test_support::scrollbars::SystemScrollbars,
    WindowHandle<Settings>,
    VisualTestContext,
) {
    let system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(hides);
    app(cx, &[]);
    let (handle, mut cx) = open_at(cx, None);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let overflow = handle
        .read_with(&cx, |settings, _| f32::from(settings.scroll.max_offset().y))
        .expect("the window is open");
    assert!(overflow > 0.0, "the General page fits the window");
    (system, handle, cx)
}

/// The page's scrollbar thumb, if one is drawn.
fn page_thumb(cx: &mut VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
    let page = cx
        .debug_bounds("settings-page-scroll")
        .expect("the page scrolls");
    cx.debug_bounds(torchsnap_ui::scroll::scrollbar::THUMB_SELECTOR)
        .filter(|thumb| page.contains(&thumb.center()))
}

#[gpui::test]
fn scrolling_the_page_does_not_show_its_scrollbar(cx: &mut TestAppContext) {
    let (_system, handle, mut cx) = general_page_on(true, cx);
    let page = cx
        .debug_bounds("settings-page-scroll")
        .expect("the page scrolls");
    cx.simulate_event(gpui::ScrollEvent {
        position: page.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-80.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let offset = handle
        .read_with(&cx, |settings, _| f32::from(settings.scroll.offset().y))
        .expect("the window is open");
    assert!(offset < 0.0, "the page scrolled");
    assert!(page_thumb(&mut cx).is_none());
}

#[gpui::test]
fn the_pointer_at_the_pages_edge_shows_its_scrollbar(cx: &mut TestAppContext) {
    let (_system, _, mut cx) = general_page_on(true, cx);
    let page = cx
        .debug_bounds("settings-page-scroll")
        .expect("the page scrolls");
    cx.simulate_mouse_move(page.center(), None, Modifiers::none());
    assert!(page_thumb(&mut cx).is_none(), "the pointer over the page");
    let edge = gpui::point(page.right() - px(4.), page.center().y);
    cx.simulate_mouse_move(edge, None, Modifiers::none());
    assert!(page_thumb(&mut cx).is_some(), "the pointer at the edge");
    // Leaving starts the fade, which keeps the bar for a moment.
    cx.simulate_mouse_move(page.center(), None, Modifiers::none());
    assert!(page_thumb(&mut cx).is_some(), "the bar fades after");
}

#[gpui::test]
fn a_system_that_shows_scrollbars_shows_the_pages_scrollbar(cx: &mut TestAppContext) {
    let (_system, _, mut cx) = general_page_on(false, cx);
    assert!(page_thumb(&mut cx).is_some());
}

#[gpui::test]
fn the_pages_thumb_stays_below_the_title_bar_and_above_the_rounded_corners(
    cx: &mut TestAppContext,
) {
    use torchsnap_ui::layout::window_chrome::WindowChrome;

    let (_system, handle, mut cx) = general_page_on(false, cx);
    let page = cx
        .debug_bounds("settings-page-scroll")
        .expect("the page scrolls");

    let first = page_thumb(&mut cx).expect("the page shows its bar");
    assert!(
        first.top() >= page.top() + px(WindowChrome::TITLE_HEIGHT),
        "the thumb starts at {:?}, inside the title bar",
        first.top()
    );

    handle
        .read_with(&cx, |settings, _| {
            settings
                .scroll
                .set_offset(gpui::point(px(0.), -settings.scroll.max_offset().y));
        })
        .expect("the window is open");
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let last = page_thumb(&mut cx).expect("the page shows its bar");
    assert!(
        last.bottom() <= page.bottom() - px(WindowChrome::CORNER_RADIUS),
        "the thumb ends at {:?}, in the rounded corner",
        last.bottom()
    );
}

// =========================================================
// Features of the platform
// =========================================================

/// Whether opening the window on General asked `fake`'s login item
/// anything.
fn general_asks_the_login_item(fake: &Fake, cx: &mut TestAppContext) -> bool {
    app_on_platform(
        cx,
        &[],
        FakeSettings::new([]),
        settings_model,
        fake.platform(),
    );
    let (_, cx) = open_at(cx, None);
    cx.run_until_parked();
    fake.calls()
        .iter()
        .any(|call| call.starts_with("LoginItem::"))
}

#[gpui::test]
fn general_reads_the_login_item_where_the_platform_has_one(cx: &mut TestAppContext) {
    assert!(general_asks_the_login_item(&Fake::new(), cx));
}

/// The read would fail on such a platform and log an error each time
/// the page opens.
#[gpui::test]
fn general_reads_no_login_item_where_the_platform_has_none(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.state().features.login_item = false;
    assert!(!general_asks_the_login_item(&fake, cx));
}
