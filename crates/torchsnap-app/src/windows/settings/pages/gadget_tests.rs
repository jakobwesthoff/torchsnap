// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use std::sync::Arc;

use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};
use serde_json::json;
use torchsnap_base::settings::page::{Item, Section as PageSection, SettingsPage};
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;
use torchsnap_platform::{Features, Platform};

use super::*;
use crate::app::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::ports::gadgets::GadgetDescription;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::test_support::gadgets::{FakeGadgets, bundled, gadgets_model};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::shortcuts::FakeShortcuts;

const SHORTCUT_KEY: &str = "gadgets.calculator.shortcut.open";

/// `calculator` declares a page of one shortcut and one switch,
/// `bangs` declares none.
fn app(
    problems: &[(&'static str, ShortcutProblem)],
    cx: &mut TestAppContext,
) -> (Arc<FakeSettings>, Arc<FakeGadgets>) {
    app_on(Features::ALL, problems, cx)
}

/// [`app`] on a platform with `features`.
fn app_on(
    features: Features,
    problems: &[(&'static str, ShortcutProblem)],
    cx: &mut TestAppContext,
) -> (Arc<FakeSettings>, Arc<FakeGadgets>) {
    let page = SettingsPage {
        sections: vec![PageSection {
            title: None,
            items: vec![
                Item::Shortcut {
                    key: "shortcut.open".to_owned(),
                    label: "Open".to_owned(),
                    description: None,
                },
                Item::Toggle {
                    key: "scientific".to_owned(),
                    label: "Scientific mode".to_owned(),
                    description: None,
                    enabled_when: Vec::new(),
                },
            ],
        }],
    };
    let declaring = GadgetDescription {
        settings_page: Some(page),
        description: "Evaluates expressions".to_owned(),
        ..bundled("calculator", "Calculator")
    };
    let fake = FakeGadgets::new(vec![declaring, bundled("bangs", "Bangs")]);
    let store = FakeSettings::new([]);
    let problems: Vec<_> = problems.to_vec();
    cx.update(|cx| {
        let settings = settings_model(store.clone(), cx);
        let gadgets = gadgets_model(fake.clone(), settings.clone(), cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let mut state = AppState::new(Platform {
            features,
            ..Platform::unsupported()
        });
        state.models = Some(Models {
            settings,
            gadgets,
            launcher_session,
        });
        cx.set_global(state);
        crate::models::shortcuts::init(FakeShortcuts::new(problems), cx);
        super::super::super::init(cx);
    });
    (store, fake)
}

fn open_at(cx: &mut TestAppContext, section: &str) -> VisualTestContext {
    let request = OpenRequest::Settings {
        section: Some(section.to_owned()),
    };
    crate::shell::testing::open(request, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<Settings>(cx))
        .expect("the window is open");
    let visual = VisualTestContext::from_window(handle.into(), cx);
    visual.run_until_parked();
    visual
}

/// Lets the settings model write what it holds to the store.
fn settle(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(crate::models::settings::QUIET_PERIOD);
    cx.run_until_parked();
}

#[gpui::test]
fn the_page_of_a_gadget_that_is_always_on_has_a_badge_and_no_switch(cx: &mut TestAppContext) {
    let (_, fake) = app(&[], cx);
    fake.set_gadgets(vec![GadgetDescription {
        always_on: true,
        ..bundled("commands", "Torchsnap Commands")
    }]);
    cx.update(crate::test_support::gadgets::reread_list);
    let mut cx = open_at(cx, "commands");

    assert!(cx.debug_bounds("gadget-page-always-on").is_some());
    assert!(cx.debug_bounds("gadget-enabled-switch").is_none());
}

#[gpui::test]
fn the_switch_turns_the_gadget_off_and_on(cx: &mut TestAppContext) {
    let (store, _) = app(&[], cx);
    let mut cx = open_at(cx, "calculator");
    let switch = cx
        .debug_bounds("gadget-enabled-switch")
        .expect("the switch is drawn");
    cx.simulate_click(switch.center(), Modifiers::none());
    settle(&mut cx);
    assert_eq!(store.stored("enabled.calculator"), Some(json!(false)));

    cx.simulate_click(switch.center(), Modifiers::none());
    settle(&mut cx);
    assert_eq!(store.stored("enabled.calculator"), Some(json!(true)));
}

#[gpui::test]
fn the_switch_is_off_limits_while_the_gadget_waits_to_be_removed(cx: &mut TestAppContext) {
    let (store, _) = app(&[], cx);
    cx.update(|cx| {
        let fake = crate::test_support::install::FakeInstall::new(
            Vec::new(),
            vec![(
                "calculator",
                crate::test_support::install::pending_gadget(
                    torchsnap_install::pending::PendingKind::Uninstalled,
                ),
            )],
        );
        crate::models::install::provide(crate::test_support::install::install_model(fake, cx), cx);
    });
    let mut cx = open_at(cx, "calculator");
    let switch = cx
        .debug_bounds("gadget-enabled-switch")
        .expect("the switch is drawn");
    cx.simulate_click(switch.center(), Modifiers::none());
    settle(&mut cx);
    assert_eq!(store.stored("enabled.calculator"), None);
}

#[gpui::test]
fn a_gadget_without_a_page_has_the_switch_and_nothing_more(cx: &mut TestAppContext) {
    app(&[], cx);
    let mut cx = open_at(cx, "bangs");
    assert!(cx.debug_bounds("gadget-enabled-switch").is_some());
    assert!(cx.debug_bounds("control-0-0").is_none());
}

#[gpui::test]
fn the_declared_page_follows_the_switch(cx: &mut TestAppContext) {
    let (store, _) = app(&[], cx);
    let mut cx = open_at(cx, "calculator");
    // The shortcut is the page's first item, the switch its second.
    let toggle = cx.debug_bounds("control-0-1").expect("the declared switch");
    cx.simulate_click(toggle.center(), Modifiers::none());
    settle(&mut cx);
    assert_eq!(
        store.stored("gadgets.calculator.scientific"),
        Some(json!(true))
    );
}

#[gpui::test]
fn a_shortcut_item_shows_the_problem_of_its_settings_key(cx: &mut TestAppContext) {
    let problem = ShortcutProblem::TakenBy {
        label: "Launcher".to_owned(),
    };
    app(&[(SHORTCUT_KEY, problem)], cx);
    let mut cx = open_at(cx, "calculator");
    assert!(
        cx.debug_bounds("gadget-shortcut-calculator-shortcut.open-problem-slot")
            .is_some(),
        "the sentence under the shortcut"
    );
}

#[gpui::test]
fn a_shortcut_without_a_problem_shows_no_sentence(cx: &mut TestAppContext) {
    app(&[], cx);
    let mut cx = open_at(cx, "calculator");
    assert!(
        cx.debug_bounds("gadget-shortcut-calculator-shortcut.open-problem-slot")
            .is_none()
    );
}

#[gpui::test]
fn without_a_global_shortcut_the_page_copies_the_command_that_triggers_it(cx: &mut TestAppContext) {
    let problem = ShortcutProblem::TakenBy {
        label: "Launcher".to_owned(),
    };
    let features = Features {
        global_shortcut: false,
        ..Features::ALL
    };
    app_on(features, &[(SHORTCUT_KEY, problem)], cx);
    let mut cx = open_at(cx, "calculator");
    assert!(
        cx.debug_bounds("gadget-shortcut-calculator-shortcut.open-problem-slot")
            .is_none(),
        "no recorder, so no problem of one"
    );

    let copy = cx.debug_bounds("copy-idle").expect("the copy button");
    cx.simulate_click(copy.center(), Modifiers::none());

    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("torchsnap --trigger calculator/open".to_owned())
    );
}

#[gpui::test]
fn with_a_global_shortcut_the_page_shows_no_command(cx: &mut TestAppContext) {
    app(&[], cx);
    let mut cx = open_at(cx, "calculator");
    assert!(cx.debug_bounds("copy-idle").is_none());
}

#[test]
fn the_instruction_follows_what_the_gadget_says_about_its_shortcut() {
    let shortcut = |description: Option<&str>| Item::Shortcut {
        key: "shortcut.open".to_owned(),
        label: "Open".to_owned(),
        description: description.map(str::to_owned),
    };
    let toggle = Item::Toggle {
        key: "scientific".to_owned(),
        label: "Scientific mode".to_owned(),
        description: None,
        enabled_when: Vec::new(),
    };
    let page = SettingsPage {
        sections: vec![PageSection {
            title: Some("Keys".to_owned()),
            items: vec![shortcut(None), shortcut(Some("Shows it.")), toggle.clone()],
        }],
    };

    let shown = with_trigger_commands(&gid("calculator"), page);

    let instruction = "Add a custom shortcut in your desktop's keyboard settings \
                       that runs this command: torchsnap --trigger calculator/open";
    assert_eq!(
        shown.sections,
        vec![PageSection {
            title: Some("Keys".to_owned()),
            items: vec![
                shortcut(Some(instruction)),
                shortcut(Some(&format!("Shows it.\n{instruction}"))),
                toggle,
            ],
        }]
    );
}

#[test]
fn a_shortcut_item_names_its_recorder_but_draws_no_label() {
    let item = Item::Shortcut {
        key: "shortcut.open".to_owned(),
        label: "Open".to_owned(),
        description: None,
    };
    let spec = shortcut_spec(&gid("calculator"), &item).expect("a shortcut item");
    assert_eq!(spec.label, "Open");
    assert!(!spec.show_label, "the row already shows the label");
    assert_eq!(spec.settings_key, SHORTCUT_KEY);
}

#[gpui::test]
fn the_page_says_after_one_second_that_its_gadget_starts(cx: &mut TestAppContext) {
    let (store, fake) = app(&[], cx);
    fake.set_starting(["calculator"]);
    let mut cx = open_at(cx, "calculator");
    let almost = crate::models::gadgets::SLOW_START - std::time::Duration::from_millis(1);

    cx.executor().advance_clock(almost);
    cx.run_until_parked();
    assert!(cx.debug_bounds("starting-calculator").is_none());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(1));
    cx.run_until_parked();

    assert!(cx.debug_bounds("starting-calculator").is_some());
    let switch = cx
        .debug_bounds("gadget-enabled-switch")
        .expect("the switch is drawn");
    cx.simulate_click(switch.center(), Modifiers::none());
    settle(&mut cx);
    assert_eq!(store.stored("enabled.calculator"), None);
}
