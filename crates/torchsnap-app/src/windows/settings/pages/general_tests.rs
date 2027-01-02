// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::{Element, ElementId, Modifiers, TestAppContext, VisualTestContext, accesskit::Node};
use serde_json::json;
use torchsnap_platform::Features;
use torchsnap_platform::fake::Fake;

use torchsnap_ui::a11y::Role;
use torchsnap_ui::keys::PhysicalKey;

use super::*;
use crate::models::settings::QUIET_PERIOD;
use crate::shell::spec::WindowId;
use crate::shell::testing::tab_order;
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::shortcuts::{FakeShortcuts, shortcuts_model};
use crate::test_support::update::{FakeUpdate, install_model};
use torchsnap_updates::state::Phase;

struct NoKeys;

impl KeySource for NoKeys {
    fn physical_code(&self) -> Option<u16> {
        None
    }
    fn physical_key(&self) -> Option<PhysicalKey> {
        None
    }
    fn pause_hotkeys(&self) {}
    fn resume_hotkeys(&self) {}
}

struct FakeHost {
    calls: RefCell<Vec<&'static str>>,
    info: Cell<Option<BuildInfo>>,
}

impl GeneralHost for FakeHost {
    fn build_info(&self) -> Option<BuildInfo> {
        self.info.get()
    }
    fn check_for_updates(&self, _: &mut App) {
        self.calls.borrow_mut().push("check");
    }
    fn show_welcome(&self, _: &mut App) {
        self.calls.borrow_mut().push("welcome");
    }
    fn quit(&self, _: &mut App) {
        self.calls.borrow_mut().push("quit");
    }
}

struct Rig {
    /// Whether the switch took input when the page was built.
    ready_at_start: bool,
    page: Entity<General>,
    fake: Fake,
    settings: Arc<FakeSettings>,
    host: Rc<FakeHost>,
}

/// The page in a window over fakes. The window has run no task yet,
/// so the system has not answered the login read.
fn rig<'a>(
    fake: Fake,
    stored: &[(&'static str, serde_json::Value)],
    cx: &'a mut TestAppContext,
) -> (Rig, &'a mut VisualTestContext) {
    let platform = fake.platform();
    rig_over(fake, platform, false, stored, cx)
}

/// `rig` over `platform`, which a test can give another opener, with
/// the opener's calls on core's pool when `core_pool` and on GPUI's test
/// executor otherwise.
fn rig_over<'a>(
    fake: Fake,
    platform: torchsnap_platform::Platform,
    core_pool: bool,
    stored: &[(&'static str, serde_json::Value)],
    cx: &'a mut TestAppContext,
) -> (Rig, &'a mut VisualTestContext) {
    let settings = FakeSettings::new(stored.iter().cloned());
    let shortcuts = FakeShortcuts::new([]);
    let host = Rc::new(FakeHost {
        calls: RefCell::default(),
        info: Cell::new(Some(BuildInfo {
            version: "0.16.0",
            git_hash: "abc1234",
        })),
    });
    let (settings_entity, shortcuts_entity) = cx.update(|cx| {
        (
            settings_model(settings.clone(), cx),
            shortcuts_model(shortcuts, cx),
        )
    });
    let features = platform.features;
    let login_item = platform.login_item;
    let login = features
        .login_item
        .then(|| cx.update(|cx| cx.new(|cx| LoginItemModel::on_test_executor(login_item, cx))));
    let services = Services {
        features,
        login,
        opener: if core_pool {
            cx.update(|cx| OpenerJobs::new(platform.opener, cx))
        } else {
            OpenerJobs::on_test_executor(platform.opener)
        },
        resources: platform.resources,
        keys: Rc::new(NoKeys),
        host: host.clone(),
        settings: settings_entity,
        shortcuts: shortcuts_entity,
    };
    let ready_at_start = Rc::new(Cell::new(true));
    let seen = ready_at_start.clone();
    let (page, window) = cx.add_window_view(|window, cx| {
        let page = General::new(services, window, cx);
        seen.set(page.login_ready(cx));
        page
    });
    (
        Rig {
            ready_at_start: ready_at_start.get(),
            page,
            fake,
            settings,
            host,
        },
        window,
    )
}

impl Rig {
    fn on(&self, cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| self.page.read(cx).launch_at_login(cx))
    }

    fn ready(&self, cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| self.page.read(cx).login_ready(cx))
    }

    fn error(&self, cx: &mut VisualTestContext) -> Option<String> {
        cx.update(|_, cx| self.page.read(cx).login_error(cx))
    }

    /// Asks the page for `enabled` and reports what it shows before any
    /// task ran: whether the switch is on and whether it takes input.
    fn change(&self, enabled: bool, cx: &mut VisualTestContext) -> (bool, bool) {
        cx.update(|_, cx| {
            let login = self
                .page
                .read(cx)
                .services
                .login
                .clone()
                .expect("the platform has a login item");
            login.update(cx, |login, cx| {
                login.set(enabled, cx);
                (login.shown(), login.ready())
            })
        })
    }

    fn set_logins(&self) -> usize {
        self.fake
            .calls()
            .iter()
            .filter(|call| call.starts_with("LoginItem::set_enabled"))
            .count()
    }
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), Modifiers::none());
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(QUIET_PERIOD);
    cx.run_until_parked();
}

// =========================================================
// Launch at login
// =========================================================

#[test]
fn the_login_error_is_an_alert_named_by_its_text() {
    let line = login_error_line("Could not register the login item");
    assert_eq!(Element::a11y_role(&line), Some(Role::Alert));
    let mut node = Node::new(Role::Alert);
    Element::write_a11y_info(&line, &mut node);
    assert_eq!(node.label(), Some("Could not register the login item"));
}

#[gpui::test]
fn the_switch_waits_for_the_system_and_then_shows_its_state(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.state().login_enabled = true;
    let (rig, cx) = rig(fake, &[], cx);
    assert!(!rig.ready_at_start, "no input before the system answered");

    cx.run_until_parked();

    assert!(rig.ready(cx));
    assert!(rig.on(cx), "the system has launch at login on");
}

#[gpui::test]
fn an_unreadable_state_shows_off_and_stays_usable(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.fail("LoginItem::is_enabled");
    let (rig, cx) = rig(fake, &[], cx);
    cx.run_until_parked();
    assert!(rig.ready(cx));
    assert!(!rig.on(cx));

    click(cx, "general-launch-at-login");
    cx.run_until_parked();

    assert!(rig.on(cx));
    assert!(rig.fake.state().login_enabled);
}

#[gpui::test]
fn turning_it_on_shows_at_once_and_reaches_the_system(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    assert_eq!(
        rig.change(true, cx),
        (true, false),
        "shown at once, and no input until the system answers"
    );
    cx.run_until_parked();

    assert!(rig.on(cx));
    assert!(rig.ready(cx));
    assert!(rig.fake.state().login_enabled);
    assert_eq!(rig.error(cx), None);
}

#[gpui::test]
fn turning_it_off_reaches_the_system(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.state().login_enabled = true;
    let (rig, cx) = rig(fake, &[], cx);
    cx.run_until_parked();

    click(cx, "general-launch-at-login");
    cx.run_until_parked();

    assert!(!rig.on(cx));
    assert!(!rig.fake.state().login_enabled);
}

#[gpui::test]
fn a_refused_turn_on_goes_back_and_says_why(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.fail("LoginItem::set_enabled");
    let (rig, cx) = rig(fake, &[], cx);
    cx.run_until_parked();

    assert_eq!(rig.change(true, cx), (true, false));
    cx.run_until_parked();

    assert!(!rig.on(cx), "back to what the system has");
    assert!(rig.ready(cx));
    let error = rig.error(cx).expect("the refusal is shown");
    assert!(
        error.starts_with("Launch at login could not be changed"),
        "{error}"
    );
    assert!(cx.debug_bounds("general-launch-error").is_some());
}

#[gpui::test]
fn a_refused_turn_off_goes_back_to_on(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.state().login_enabled = true;
    fake.fail("LoginItem::set_enabled");
    let (rig, cx) = rig(fake, &[], cx);
    cx.run_until_parked();

    assert_eq!(rig.change(false, cx), (false, false));
    cx.run_until_parked();

    assert!(rig.on(cx));
    assert!(rig.fake.state().login_enabled);
}

#[gpui::test]
fn the_next_change_clears_the_refusal(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.fail("LoginItem::set_enabled");
    let (rig, cx) = rig(fake, &[], cx);
    cx.run_until_parked();
    click(cx, "general-launch-at-login");
    cx.run_until_parked();
    assert!(rig.error(cx).is_some());

    rig.fake.state().failing.clear();
    click(cx, "general-launch-at-login");
    cx.run_until_parked();

    assert_eq!(rig.error(cx), None);
    assert!(rig.on(cx));
}

#[gpui::test]
fn a_second_click_while_the_system_answers_changes_nothing(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    rig.change(true, cx);
    rig.change(false, cx);
    cx.run_until_parked();

    assert_eq!(rig.set_logins(), 1);
    assert!(rig.on(cx));
}

// =========================================================
// Settings switches
// =========================================================

#[gpui::test]
fn automatic_checks_are_off_until_the_user_answers(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    click(cx, "general-automatic-checks");
    settle(cx);

    assert_eq!(
        rig.settings.stored("updates.automatic_checks"),
        Some(json!(true))
    );
}

#[gpui::test]
fn automatic_checks_turn_off_by_a_stored_false(cx: &mut TestAppContext) {
    let (rig, cx) = rig(
        Fake::new(),
        &[("updates.automatic_checks", json!(true))],
        cx,
    );
    cx.run_until_parked();

    click(cx, "general-automatic-checks");
    settle(cx);

    assert_eq!(
        rig.settings.stored("updates.automatic_checks"),
        Some(json!(false))
    );
}

#[gpui::test]
fn show_in_dock_is_off_until_the_user_asks(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    click(cx, "general-show-in-dock");
    settle(cx);

    assert_eq!(rig.settings.stored("show_in_dock"), Some(json!(true)));
}

#[gpui::test]
fn show_in_dock_turns_off_by_a_stored_true(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[("show_in_dock", json!(true))], cx);
    cx.run_until_parked();

    click(cx, "general-show-in-dock");
    settle(cx);

    assert_eq!(rig.settings.stored("show_in_dock"), Some(json!(false)));
}

#[gpui::test]
fn the_pages_dock_switch_activates_the_app_when_it_turns_on(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();
    let settings = cx.update(|_, cx| rig.page.read(cx).services.settings.clone());
    let recorder = cx.update(|_, cx| {
        let recorder = crate::test_support::surface::Recorder::install(cx);
        crate::app::dock::start(rig.fake.main_thread().activation, settings, cx);
        recorder
    });
    let before = recorder.activations();

    click(cx, "general-show-in-dock");
    settle(cx);

    assert_eq!(
        recorder.activations(),
        before + 1,
        "the user turned the switch on in the window"
    );
}

#[gpui::test]
fn escape_clears_the_search_until_a_stored_mode_says_otherwise(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| rig.page.read(cx).escape_mode(cx)),
        EscapeMode::Clear
    );

    let (rig, cx) = self::rig(Fake::new(), &[("launcher.escape", json!("close"))], cx);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| rig.page.read(cx).escape_mode(cx)),
        EscapeMode::Close
    );
}

#[gpui::test]
fn destructive_actions_run_without_asking_until_the_switch_turns_it_on(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    click(cx, "general-confirm-destructive");
    settle(cx);

    assert_eq!(
        rig.settings.stored("launcher.confirm_destructive"),
        Some(json!(true))
    );
}

#[gpui::test]
fn the_confirm_switch_turns_off_by_a_stored_true(cx: &mut TestAppContext) {
    let (rig, cx) = rig(
        Fake::new(),
        &[("launcher.confirm_destructive", json!(true))],
        cx,
    );
    cx.run_until_parked();

    click(cx, "general-confirm-destructive");
    settle(cx);

    assert_eq!(
        rig.settings.stored("launcher.confirm_destructive"),
        Some(json!(false))
    );
}

#[gpui::test]
fn choosing_an_escape_mode_writes_the_key(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    // Clear, Step back, Close: the second.
    click(cx, "segment-1");
    settle(cx);

    assert_eq!(
        rig.settings.stored("launcher.escape"),
        Some(json!("prefix"))
    );
}

#[gpui::test]
fn the_escape_description_follows_the_choice(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();
    let description = |rig: &Rig, cx: &mut VisualTestContext| {
        cx.update(|_, cx| rig.page.read(cx).escape_description(cx))
    };
    assert_eq!(
        description(&rig, cx),
        escape_texts(EscapeMode::Clear).description
    );

    click(cx, "segment-2");
    settle(cx);

    assert_eq!(
        description(&rig, cx),
        escape_texts(EscapeMode::Close).description
    );
}

#[test]
fn the_escape_texts_read_as_the_page_offers_them() {
    let texts: Vec<(&str, &str, &str)> = EscapeMode::ALL
        .into_iter()
        .map(escape_texts)
        .map(|texts| (texts.segment, texts.spoken, texts.description))
        .collect();
    assert_eq!(
        texts,
        [
            (
                "Clear",
                "Clear the search field, then close",
                "Escape empties the search field. With an empty field it closes the \
                     launcher, or goes back from a view that a result or another view \
                     opened. Example: =2+2 \u{2192} (empty) \u{2192} closed",
            ),
            (
                "Step back",
                "Step back through the text after a prefix, then the prefix, then close",
                "Escape removes what you typed after a prefix, then the prefix, then \
                     closes, or goes back from a view that a result or another view \
                     opened. Example: =2+2 \u{2192} = \u{2192} (empty) \u{2192} closed",
            ),
            (
                "Close",
                "Close the launcher right away",
                "Escape closes the launcher right away, whatever you typed.",
            ),
        ]
    );
}

#[test]
fn each_spoken_escape_name_begins_with_the_word_on_its_segment() {
    for mode in EscapeMode::ALL {
        let texts = escape_texts(mode);
        assert!(texts.spoken.starts_with(texts.segment), "{mode:?}");
    }
}

#[gpui::test]
fn the_launcher_section_sits_between_the_shortcut_and_the_updates(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    let dock = cx
        .debug_bounds("general-show-in-dock")
        .expect("the dock switch");
    let escape = cx
        .debug_bounds("general-escape-mode")
        .expect("the escape select");
    let updates = cx
        .debug_bounds("general-automatic-checks")
        .expect("the updates switch");
    assert!(dock.bottom() <= escape.top());
    assert!(escape.bottom() <= updates.top());
}

#[gpui::test]
fn the_dock_switch_sits_under_launch_at_login(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    let login = cx
        .debug_bounds("general-launch-at-login")
        .expect("the login switch");
    let dock = cx
        .debug_bounds("general-show-in-dock")
        .expect("the dock switch");
    assert!(login.bottom() <= dock.top());
}

/// A fake platform with `features`.
fn fake_with(features: Features) -> Fake {
    let fake = Fake::new();
    fake.state().features = features;
    fake
}

#[gpui::test]
fn the_startup_section_holds_both_switches(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    let startup = cx
        .debug_bounds("general-startup")
        .expect("the startup section");
    for selector in ["general-launch-at-login", "general-show-in-dock"] {
        let switch = cx.debug_bounds(selector).expect(selector);
        assert!(startup.contains(&switch.center()), "{selector}");
    }
}

#[gpui::test]
fn without_a_dock_the_page_has_no_dock_switch(cx: &mut TestAppContext) {
    let features = Features {
        dock: false,
        ..Features::ALL
    };
    let (_rig, cx) = rig(fake_with(features), &[], cx);
    cx.run_until_parked();

    assert!(cx.debug_bounds("general-show-in-dock").is_none());
    assert!(cx.debug_bounds("general-launch-at-login").is_some());
}

#[gpui::test]
fn without_a_login_item_the_page_has_no_login_switch(cx: &mut TestAppContext) {
    let features = Features {
        login_item: false,
        ..Features::ALL
    };
    let (_rig, cx) = rig(fake_with(features), &[], cx);
    cx.run_until_parked();

    assert!(cx.debug_bounds("general-launch-at-login").is_none());
    assert!(cx.debug_bounds("general-show-in-dock").is_some());
}

/// A titled section without a row would show as an empty card.
#[gpui::test]
fn without_both_the_page_has_no_startup_section(cx: &mut TestAppContext) {
    let features = Features {
        dock: false,
        login_item: false,
        ..Features::ALL
    };
    let (_rig, cx) = rig(fake_with(features), &[], cx);
    cx.run_until_parked();

    assert!(cx.debug_bounds("general-startup").is_none());
}

#[gpui::test]
fn the_page_records_the_global_shortcut_where_the_app_registers_it(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    assert!(cx.debug_bounds("general-shortcut-label").is_some());
    assert!(cx.debug_bounds("general-desktop-shortcut").is_none());
}

#[gpui::test]
fn without_a_global_shortcut_the_page_explains_the_desktop_shortcut(cx: &mut TestAppContext) {
    let features = Features {
        global_shortcut: false,
        ..Features::ALL
    };
    let (_rig, cx) = rig(fake_with(features), &[], cx);
    cx.run_until_parked();

    assert!(cx.debug_bounds("general-desktop-shortcut").is_some());
    assert!(cx.debug_bounds("general-shortcut-label").is_none());
}

// =========================================================
// Actions and footer
// =========================================================

#[gpui::test]
fn the_buttons_call_the_host(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    click(cx, "general-show-welcome");
    click(cx, "general-check-updates");
    click(cx, "general-quit");

    assert_eq!(*rig.host.calls.borrow(), ["welcome", "check", "quit"]);
}

#[gpui::test]
fn the_emblem_link_opens_the_website(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    click(cx, "general-emblem");

    assert!(
        rig.fake
            .calls()
            .contains(&"Opener::open_url https://torchsnap.app/".to_owned())
    );
}

/// A fake whose resource directory holds `ACKNOWLEDGEMENTS.txt`.
fn fake_with_acknowledgements(dir: &std::path::Path) -> Fake {
    std::fs::write(dir.join("ACKNOWLEDGEMENTS.txt"), "notices").expect("create the file");
    let fake = Fake::new();
    fake.state().resource_dir = Some(dir.to_owned());
    fake
}

#[gpui::test]
fn the_acknowledgements_link_opens_the_shipped_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (rig, cx) = rig(fake_with_acknowledgements(dir.path()), &[], cx);
    cx.run_until_parked();

    click(cx, "general-acknowledgements");

    let opened = format!(
        "Opener::open_path {}",
        dir.path().join("ACKNOWLEDGEMENTS.txt").display()
    );
    assert!(rig.fake.calls().contains(&opened), "{:?}", rig.fake.calls());
}

/// The page with `ACKNOWLEDGEMENTS.txt` present and `opener` in place
/// of the platform fake's.
fn acknowledgements_over<'a>(
    dir: &std::path::Path,
    opener: Arc<dyn torchsnap_platform::Opener>,
    cx: &'a mut TestAppContext,
) -> &'a mut VisualTestContext {
    let fake = fake_with_acknowledgements(dir);
    let mut platform = fake.platform();
    platform.opener = opener;
    cx.update(crate::test_support::app::on_core);
    let (_rig, cx) = rig_over(fake, platform, true, &[], cx);
    cx.run_until_parked();
    cx
}

#[gpui::test]
async fn the_acknowledgements_reach_the_opener_off_the_test_thread(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().expect("tempdir");
    let (probe, mut seen) = ProbeOpener::new(false);
    let cx = acknowledgements_over(dir.path(), probe, cx);

    click(cx, "general-acknowledgements");
    let thread = seen.next().await.expect("the opener ran");
    cx.run_until_parked();

    assert_ne!(thread, std::thread::current().id());
}

#[gpui::test]
async fn a_panicking_opener_leaves_the_page_usable(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().expect("tempdir");
    let (probe, mut seen) = ProbeOpener::new(true);
    let cx = acknowledgements_over(dir.path(), probe, cx);

    click(cx, "general-acknowledgements");
    seen.next().await.expect("the opener ran");
    cx.run_until_parked();

    assert!(cx.debug_bounds("general-acknowledgements").is_some());
}

#[gpui::test]
fn without_a_file_to_open_the_acknowledgements_row_is_left_out(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    assert!(cx.debug_bounds("general-acknowledgements").is_none());
    assert!(cx.debug_bounds("general-quit").is_some(), "Quit stays");
    assert!(
        cx.debug_bounds("general-emblem").is_some(),
        "the website link stays"
    );
    assert!(
        !rig.fake
            .calls()
            .iter()
            .any(|call| call.starts_with("Opener::open_path"))
    );
}

#[gpui::test]
fn a_failing_opener_for_the_acknowledgements_is_logged_and_the_page_stays(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = fake_with_acknowledgements(dir.path());
    fake.fail("Opener::open_path");
    let (rig, cx) = rig(fake, &[], cx);
    cx.run_until_parked();

    click(cx, "general-acknowledgements");

    assert!(cx.debug_bounds("general-acknowledgements").is_some());
    assert!(
        rig.fake
            .calls()
            .iter()
            .any(|call| call.starts_with("Opener::open_path"))
    );
}

#[gpui::test]
fn a_failing_opener_is_logged_and_the_page_stays(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.fail("Opener::open_url");
    let (rig, cx) = rig(fake, &[], cx);
    cx.run_until_parked();

    click(cx, "general-emblem");

    assert!(cx.debug_bounds("general-emblem").is_some());
    assert!(
        rig.fake
            .calls()
            .iter()
            .any(|call| call.starts_with("Opener::open_url"))
    );
}

#[gpui::test]
fn the_build_line_names_version_and_hash(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| rig.page.read(cx).build_line()),
        Some("Build: v0.16.0 (abc1234)".to_owned())
    );
}

#[gpui::test]
fn the_build_line_is_a_label_node_below_its_element(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("general-build-line").is_some());
    let line = cx
        .update(|_, cx| rig.page.read(cx).build_line())
        .expect("the host reports a build");
    let node = build_line_text(line);
    assert_eq!(Element::a11y_role(&node), Some(Role::Label));
    let mut accessible = Node::new(Role::Label);
    Element::write_a11y_info(&node, &mut accessible);
    assert_eq!(accessible.value(), Some("Build: v0.16.0 (abc1234)"));
    assert_eq!(
        node.id(),
        Some(&ElementId::from((
            ElementId::from("general-build-line"),
            "text"
        )))
    );
}

#[test]
fn the_app_host_reports_the_hash_of_the_build() {
    let info = AppHost.build_info().expect("the app knows its build");
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(info.git_hash, env!("TORCHSNAP_GIT_HASH"));
    assert_ne!(info.git_hash, "gpui", "the placeholder is gone");
}

#[gpui::test]
fn the_app_host_starts_a_manual_update_check(cx: &mut TestAppContext) {
    let update = FakeUpdate::new(Phase::Idle);
    cx.update(|cx| {
        install_model(&update, cx);
        AppHost.check_for_updates(cx);
    });
    cx.run_until_parked();
    assert_eq!(update.calls(), ["check Manual"]);
}

#[gpui::test]
fn the_app_host_opens_the_welcome_window_through_the_registry(cx: &mut TestAppContext) {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let seen = requests.clone();
    cx.update(|cx| {
        registry::register_opener(
            WindowId::Welcome,
            move |request, _| {
                seen.borrow_mut().push(request);
                Ok(())
            },
            cx,
        );
        AppHost.show_welcome(cx);
    });
    assert_eq!(*requests.borrow(), [OpenRequest::Welcome]);
}

#[gpui::test]
fn the_app_host_survives_a_welcome_window_that_is_not_registered(cx: &mut TestAppContext) {
    cx.update(|cx| AppHost.show_welcome(cx));
}

#[gpui::test]
fn the_app_host_survives_a_check_without_an_update_model(cx: &mut TestAppContext) {
    cx.update(|cx| AppHost.check_for_updates(cx));
}

#[gpui::test]
fn without_build_info_no_line_shows(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    rig.host.info.set(None);
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| rig.page.read(cx).build_line()), None);
}

// =========================================================
// Tab order
// =========================================================

#[gpui::test]
fn tab_visits_every_control_in_page_order_and_shift_tab_walks_back(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    let forward = tab_order(cx, true);
    let mut backward = tab_order(cx, false);
    backward.reverse();

    // Launch at login, Show in Dock, the shortcut recorder, the confirm
    // switch, the Escape control, automatic checks, Show Welcome, Check
    // for Updates, Quit, the emblem link.
    assert_eq!(forward.len(), 10);
    assert_eq!(forward, backward);
}

#[gpui::test]
fn open_quit_and_then_the_emblem_close_the_tab_order(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (rig, cx) = rig(fake_with_acknowledgements(dir.path()), &[], cx);
    cx.run_until_parked();

    let order = tab_order(cx, true);
    let (open, emblem) = cx.update(|_, cx| {
        let page = rig.page.read(cx);
        (
            page.open_focus.clone(),
            page.emblem.read(cx).focus_handle().clone(),
        )
    });
    assert_eq!(order.len(), 11);
    assert_eq!(order[8], open, "Open follows Check for Updates");
    assert_eq!(order[10], emblem, "the emblem comes last");
}

#[gpui::test]
fn about_ends_with_quit_between_the_updates_and_the_footer(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (_rig, cx) = rig(fake_with_acknowledgements(dir.path()), &[], cx);
    cx.run_until_parked();

    let updates = cx
        .debug_bounds("general-check-updates")
        .expect("the updates buttons");
    let about = cx.debug_bounds("general-about").expect("about section");
    let open = cx
        .debug_bounds("general-acknowledgements")
        .expect("the Open button");
    let quit = cx.debug_bounds("general-quit").expect("the Quit button");
    let emblem = cx.debug_bounds("general-emblem").expect("emblem");
    assert!(updates.bottom() <= about.top());
    assert!(open.bottom() <= quit.top());
    assert!(quit.bottom() <= about.bottom());
    assert!(about.bottom() <= emblem.top());
}

#[test]
fn the_open_button_is_named_for_what_it_opens() {
    assert_eq!(ACKNOWLEDGEMENTS_OPEN, "Open acknowledgements");
}

#[gpui::test]
fn the_launch_switch_leaves_the_tab_order_while_the_system_answers(cx: &mut TestAppContext) {
    let (rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();
    rig.change(true, cx);
    assert_eq!(tab_order(cx, true).len(), 9);
}

#[gpui::test]
fn the_page_no_longer_has_the_developer_switches(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(Fake::new(), &[], cx);
    cx.run_until_parked();

    assert!(cx.debug_bounds("general-control-api").is_none());
    assert!(cx.debug_bounds("general-dev-console").is_none());
}
