// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use std::rc::Rc;

use gpui::{
    AppContext as _, Context, IntoElement, Modifiers, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window, div, px,
};
use serde_json::json;
use torchsnap_base::error::SharedError;
use torchsnap_base::settings::page::{ActionStyle, Item, Section, SettingsPage};

use super::*;
use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::windows::settings::page_view::PageView;

#[test]
fn a_reply_with_a_message_is_a_failure_the_page_shows_in_red() {
    let reply = SettingsActionReply {
        message: Some("Could not reach the server".to_owned()),
        notice: None,
    };

    let error = outcome_of_settings_action(reply).expect_err("a message is a failure");

    assert_eq!(error.message, "Could not reach the server");
}

#[test]
fn a_reply_without_a_message_or_a_notice_reports_nothing() {
    for message in [None, Some(String::new())] {
        for notice in [None, Some(String::new())] {
            assert_eq!(
                outcome_of_settings_action(SettingsActionReply {
                    message: message.clone(),
                    notice,
                }),
                Ok(ActionOutcome::default())
            );
        }
    }
}

#[test]
fn a_reply_with_a_notice_is_the_note_the_page_shows_for_a_few_seconds() {
    let reply = SettingsActionReply {
        message: None,
        notice: Some("Found 214 applications".to_owned()),
    };

    assert_eq!(
        outcome_of_settings_action(reply),
        Ok(ActionOutcome {
            message: Some("Found 214 applications".to_owned()),
        })
    );
}

#[test]
fn a_message_beside_a_notice_is_still_the_failure() {
    let reply = SettingsActionReply {
        message: Some("Could not reach the server".to_owned()),
        notice: Some("Found 214 applications".to_owned()),
    };

    let error = outcome_of_settings_action(reply).expect_err("a message is a failure");

    assert_eq!(error.message, "Could not reach the server");
}

// =========================================================
// A page over a gadget
// =========================================================

struct Harness {
    page: Entity<PageView>,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(640.)).child(self.page.clone())
    }
}

struct Rig {
    cx: VisualTestContext,
    page: Entity<PageView>,
    settings: Entity<SettingsModel>,
    gadgets: std::sync::Arc<FakeGadgets>,
}

fn open_page(
    stored: &[(&'static str, Value)],
    script: impl FnOnce(&FakeGadgets),
    cx: &mut TestAppContext,
) -> Rig {
    let items = vec![
        Item::Toggle {
            key: "on".to_owned(),
            label: "On".to_owned(),
            description: None,
            enabled_when: Vec::new(),
        },
        Item::Stats {
            label: Some("Lists".to_owned()),
            source: "settings_stats".to_owned(),
            refresh: false,
        },
        Item::Action {
            label: "Refresh".to_owned(),
            description: None,
            action: "settings_refresh".to_owned(),
            style: ActionStyle::Normal,
            button: None,
            confirm: None,
            enabled_when: Vec::new(),
        },
    ];
    let page = SettingsPage {
        sections: vec![Section { title: None, items }],
    };
    let gadgets = FakeGadgets::new(vec![native("bangs", "Bangs")]);
    script(&gadgets);
    let (settings, models) = cx.update(|cx| {
        let settings = settings_model(FakeSettings::new(stored.iter().cloned()), cx);
        let models = gadgets_model(gadgets.clone(), settings.clone(), cx);
        (settings, models)
    });
    let source: Rc<dyn PageSource> =
        Rc::new(GadgetSource::new(gid("bangs"), settings.clone(), models));
    let (harness, cx) = cx.add_window_view(|window, cx| {
        let page = cx.new(|cx| PageView::new("bangs", page, source, window, cx));
        Harness { page }
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let page = harness.read_with(cx, |harness, _| harness.page.clone());
    Rig {
        cx: cx.clone(),
        page,
        settings,
        gadgets,
    }
}

impl Rig {
    fn stored(&mut self, key: &str) -> Option<Value> {
        self.settings
            .read_with(&self.cx, |settings, _| settings.get_raw(key).cloned())
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self.cx.debug_bounds(selector).expect(selector);
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn values_live_under_the_gadgets_settings_prefix(cx: &mut TestAppContext) {
    let mut rig = open_page(&[("gadgets.bangs.on", json!(false))], |_| {}, cx);
    rig.click("control-0-0");
    assert_eq!(rig.stored("gadgets.bangs.on"), Some(json!(true)));
    assert_eq!(rig.stored("on"), None);
}

#[gpui::test]
fn stats_are_asked_of_the_gadget_and_show_its_rows(cx: &mut TestAppContext) {
    let rig = open_page(
        &[],
        |gadgets| {
            gadgets.script_stats(
                "bangs",
                "settings_stats",
                Ok(crate::windows::settings::page_view::stats_tree(&[
                    crate::windows::settings::page_view::StatLine {
                        label: "Lists".to_owned(),
                        value: "3".to_owned(),
                    },
                ])),
            );
        },
        cx,
    );
    assert_eq!(
        rig.gadgets.calls().last().map(String::as_str),
        Some("stats bangs settings_stats")
    );
    let rows = rig
        .page
        .read_with(&rig.cx, |page, _| page.stat_rows((0, 1)));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].value, "3");
}

#[gpui::test]
fn the_message_of_an_action_reply_is_the_rows_inline_error(cx: &mut TestAppContext) {
    let mut rig = open_page(
        &[],
        |gadgets| {
            gadgets.script_action(
                "bangs",
                "settings_refresh",
                Ok(SettingsActionReply {
                    message: Some("it failed".to_owned()),
                    notice: None,
                }),
            );
        },
        cx,
    );
    rig.click("control-0-2");
    let error = rig
        .page
        .read_with(&rig.cx, |page, _| page.action_error((0, 2)));
    assert_eq!(error, Some("it failed".to_owned()));
}

#[gpui::test]
fn the_notice_of_an_action_reply_is_the_rows_note(cx: &mut TestAppContext) {
    let mut rig = open_page(
        &[],
        |gadgets| {
            gadgets.script_action(
                "bangs",
                "settings_refresh",
                Ok(SettingsActionReply {
                    message: None,
                    notice: Some("Found 3 lists".to_owned()),
                }),
            );
        },
        cx,
    );
    rig.click("control-0-2");
    let (error, message) = rig.page.read_with(&rig.cx, |page, _| {
        (page.action_error((0, 2)), page.action_message((0, 2)))
    });
    assert_eq!(error, None);
    assert_eq!(message, Some("Found 3 lists".to_owned()));
}

#[gpui::test]
fn an_action_press_runs_the_item_of_its_page(cx: &mut TestAppContext) {
    let mut rig = open_page(&[], |_| {}, cx);
    rig.click("control-0-2");
    assert!(
        rig.gadgets
            .calls()
            .iter()
            .any(|call| call == "settings_action bangs settings_refresh"),
        "{:?}",
        rig.gadgets.calls()
    );
}

#[gpui::test]
fn an_action_press_is_an_interaction_whose_stamp_goes_with_the_action(cx: &mut TestAppContext) {
    let mut rig = open_page(&[], |_| {}, cx);
    let before = rig
        .cx
        .update(|_, cx| cx.default_global::<InteractionCounter>().current());

    rig.click("control-0-2");

    let after = rig
        .cx
        .update(|_, cx| cx.default_global::<InteractionCounter>().current());
    assert_eq!(after, before + 1, "the click counts once");
    assert_eq!(rig.gadgets.action_stamps(), [after]);
}

#[gpui::test]
fn a_gadget_error_is_the_rows_inline_error(cx: &mut TestAppContext) {
    let mut rig = open_page(
        &[],
        |gadgets| {
            gadgets.script_action(
                "bangs",
                "settings_refresh",
                Err(PortError::caused_by(
                    "The gadget did not answer",
                    SharedError::msg("offline"),
                )),
            );
        },
        cx,
    );
    rig.click("control-0-2");
    let error = rig
        .page
        .read_with(&rig.cx, |page, _| page.action_error((0, 2)));
    assert_eq!(error, Some("The gadget did not answer: offline".to_owned()));
}

#[gpui::test]
fn a_disabled_gadget_greys_the_page_and_loads_nothing(cx: &mut TestAppContext) {
    let mut rig = open_page(&[("enabled.bangs", json!(false))], |_| {}, cx);
    assert!(
        !rig.gadgets
            .calls()
            .iter()
            .any(|call| call.starts_with("stats") || call.starts_with("settings_action")),
        "a disabled gadget is not asked for stats"
    );
    rig.click("control-0-0");
    assert_eq!(rig.stored("gadgets.bangs.on"), None, "the switch is off");
    rig.click("control-0-2");
    assert!(
        !rig.gadgets
            .calls()
            .iter()
            .any(|call| call.starts_with("stats") || call.starts_with("settings_action")),
        "the action does not run"
    );
}

#[gpui::test]
fn the_stats_load_once_the_gadget_is_switched_on(cx: &mut TestAppContext) {
    let mut rig = open_page(&[("enabled.bangs", json!(false))], |_| {}, cx);
    rig.settings.update(&mut rig.cx, |settings, cx| {
        settings.set_raw("enabled.bangs", json!(true), cx);
    });
    rig.cx.run_until_parked();
    assert_eq!(
        rig.gadgets.calls().last().map(String::as_str),
        Some("stats bangs settings_stats")
    );
}
