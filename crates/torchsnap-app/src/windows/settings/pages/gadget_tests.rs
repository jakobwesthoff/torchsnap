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
use crate::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::ports::gadgets::GadgetDescription;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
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
        ..native("calculator", "Calculator")
    };
    let fake = FakeGadgets::new(vec![declaring, native("bangs", "Bangs")]);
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
        crate::shortcuts::init(FakeShortcuts::new(problems), cx);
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
        crate::install::provide(crate::test_support::install::install_model(fake, cx), cx);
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
fn without_a_global_shortcut_the_page_has_no_shortcut_item(cx: &mut TestAppContext) {
    let problem = ShortcutProblem::TakenBy {
        label: "Launcher".to_owned(),
    };
    let features = Features {
        global_shortcut: false,
        ..Features::ALL
    };
    let (store, _) = app_on(features, &[(SHORTCUT_KEY, problem)], cx);
    let mut cx = open_at(cx, "calculator");
    assert!(
        cx.debug_bounds("gadget-shortcut-calculator-shortcut.open-problem-slot")
            .is_none()
    );
    // The switch is the page's only item left.
    assert!(cx.debug_bounds("control-0-1").is_none());
    let toggle = cx.debug_bounds("control-0-0").expect("the declared switch");
    cx.simulate_click(toggle.center(), Modifiers::none());
    settle(&mut cx);
    assert_eq!(
        store.stored("gadgets.calculator.scientific"),
        Some(json!(true))
    );
}

fn shortcut_item(key: &str) -> Item {
    Item::Shortcut {
        key: key.to_owned(),
        label: key.to_owned(),
        description: None,
    }
}

fn toggle_item(key: &str) -> Item {
    Item::Toggle {
        key: key.to_owned(),
        label: key.to_owned(),
        description: None,
        enabled_when: Vec::new(),
    }
}

#[test]
fn without_shortcuts_drops_the_shortcut_items_and_keeps_the_rest_in_order() {
    let page = SettingsPage {
        sections: vec![PageSection {
            title: Some("Keys".to_owned()),
            items: vec![
                toggle_item("first"),
                shortcut_item("open"),
                toggle_item("second"),
            ],
        }],
    };
    let shown = without_shortcuts(page);
    assert_eq!(
        shown.sections,
        vec![PageSection {
            title: Some("Keys".to_owned()),
            items: vec![toggle_item("first"), toggle_item("second")],
        }]
    );
}

/// A section left without items would draw an empty card, with its title
/// above when it has one.
#[test]
fn without_shortcuts_drops_a_section_that_held_only_shortcuts() {
    let page = SettingsPage {
        sections: vec![
            PageSection {
                title: None,
                items: vec![shortcut_item("open")],
            },
            PageSection {
                title: Some("Keys".to_owned()),
                items: vec![shortcut_item("close"), shortcut_item("paste")],
            },
            PageSection {
                title: None,
                items: vec![toggle_item("scientific")],
            },
        ],
    };
    let shown = without_shortcuts(page);
    assert_eq!(
        shown.sections,
        vec![PageSection {
            title: None,
            items: vec![toggle_item("scientific")],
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
