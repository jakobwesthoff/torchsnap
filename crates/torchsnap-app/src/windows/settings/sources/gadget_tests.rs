// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;

use gpui::{
    AppContext as _, Context, IntoElement, Modifiers, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window, div, px,
};
use serde_json::json;
use torchsnap_base::error::SharedError;
use torchsnap_base::settings::page::{ActionStyle, Item, Section, SettingsPage};

use super::*;
use crate::ports::launcher::{EndReason, ViewMessage};
use crate::test_support::gadgets::{FakeGadgets, bundled, gadgets_model};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::windows::settings::page_view::PageView;

#[test]
fn a_reply_with_a_message_is_a_failure_the_page_shows_in_red() {
    let reply = SettingsActionReply {
        message: Some("Could not reach the server".to_owned()),
    };

    let error = outcome_of_settings_action(reply).expect_err("a message is a failure");

    assert_eq!(error.message, "Could not reach the server");
}

#[test]
fn a_reply_without_a_message_is_a_success() {
    for message in [None, Some(String::new())] {
        assert_eq!(
            outcome_of_settings_action(SettingsActionReply { message }),
            Ok(())
        );
    }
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
    let gadgets = FakeGadgets::new(vec![bundled("bangs", "Bangs")]);
    script(&gadgets);
    open(page, gadgets, stored, cx)
}

/// `page` of the gadget `bangs`, drawn over `gadgets`.
fn open(
    page: SettingsPage,
    gadgets: std::sync::Arc<FakeGadgets>,
    stored: &[(&'static str, Value)],
    cx: &mut TestAppContext,
) -> Rig {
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
                Ok(crate::windows::settings::page_view::stats_tree([(
                    "Lists", "3",
                )])),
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

// =========================================================
// A view item and the gadget's start
// =========================================================

const VIEW_LINE: &str = "view-error-0-0";

/// The page of the gadget `bangs` with one view item. The page opens its
/// view unless `gadgets` were stopped before.
fn open_view_page(gadgets: std::sync::Arc<FakeGadgets>, cx: &mut TestAppContext) -> Rig {
    let page = SettingsPage {
        sections: vec![Section {
            title: None,
            items: vec![Item::View {
                label: None,
                view: "statistics".to_owned(),
            }],
        }],
    };
    open(page, gadgets, &[], cx)
}

impl Rig {
    fn switch_gadget(&mut self, on: bool) {
        self.settings.update(&mut self.cx, |settings, cx| {
            settings.set_raw("enabled.bangs", json!(on), cx);
        });
        self.cx.run_until_parked();
    }

    fn has(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }
}

#[gpui::test]
fn a_view_item_of_a_gadget_that_starts_waits_for_it_and_then_opens(cx: &mut TestAppContext) {
    let gadgets = FakeGadgets::new(vec![bundled("bangs", "Bangs")]);
    let mut rig = open_view_page(gadgets.clone(), cx);
    rig.switch_gadget(false);

    // The host hears of the switch after the page does.
    gadgets.stop_gadgets();
    rig.switch_gadget(true);
    assert_eq!(gadgets.open_settings_views(), 0);
    assert!(!rig.has(VIEW_LINE), "a start is no failure");

    gadgets.run_gadgets();
    rig.cx.run_until_parked();
    assert_eq!(gadgets.open_settings_views(), 1);
    assert!(!rig.has(VIEW_LINE));
}

#[gpui::test]
fn the_view_of_a_crashed_gadget_says_so_and_is_not_opened_again(cx: &mut TestAppContext) {
    let gadgets = FakeGadgets::new(vec![bundled("bangs", "Bangs")]);
    let mut rig = open_view_page(gadgets.clone(), cx);

    end_the_view(&gadgets, EndReason::Crashed);
    rig.cx.run_until_parked();
    gadgets.run_gadgets();
    rig.cx.run_until_parked();

    assert_eq!(gadgets.open_settings_views(), 0);
    assert!(rig.has(VIEW_LINE));
}

#[gpui::test]
fn the_view_of_a_gadget_its_last_crash_turned_off_opens_again_after_a_retry(
    cx: &mut TestAppContext,
) {
    let gadgets = FakeGadgets::new(vec![bundled("bangs", "Bangs")]);
    let mut rig = open_view_page(gadgets.clone(), cx);

    end_the_view(&gadgets, EndReason::Crashed);
    gadgets.set_crashes([("bangs", "wasm trap")]);
    rig.cx.run_until_parked();
    assert!(!rig.has(VIEW_LINE), "the page's banner says it crashed");

    // As a Retry does: the host drops the crash when the start begins.
    gadgets.set_crashes([]);
    rig.cx.run_until_parked();
    gadgets.run_gadgets();
    rig.cx.run_until_parked();

    assert_eq!(gadgets.open_settings_views(), 1);
    assert!(!rig.has(VIEW_LINE));
}

#[gpui::test]
fn a_view_opened_just_before_its_gadget_stops_opens_again_on_the_next_run(cx: &mut TestAppContext) {
    let gadgets = FakeGadgets::new(vec![bundled("bangs", "Bangs")]);
    let mut rig = open_view_page(gadgets.clone(), cx);
    // Off and on again before the host has heard of either: the page opens
    // its view on the run that is about to stop.
    rig.switch_gadget(false);
    rig.switch_gadget(true);
    let old = gadgets
        .settings_view_session("statistics")
        .expect("the view is open");

    end_the_view(&gadgets, EndReason::Disabled);
    rig.cx.run_until_parked();
    assert_eq!(gadgets.open_settings_views(), 0);
    assert!(!rig.has(VIEW_LINE));

    gadgets.run_gadgets();
    rig.cx.run_until_parked();
    let new = gadgets
        .settings_view_session("statistics")
        .expect("the view opens again");
    assert_ne!(new.id, old.id);
}

/// Ends the open view as the host does when its gadget's run ends: the
/// gadget counts as not running from then on.
fn end_the_view(gadgets: &FakeGadgets, reason: EndReason) {
    let session = gadgets
        .settings_view_session("statistics")
        .expect("the view is open");
    gadgets.stop_gadgets();
    gadgets.send_to_settings_view(
        "statistics",
        ViewMessage::Ended {
            session: session.id,
            reason,
        },
    );
}

// =========================================================
// A stats item and the gadget's start
// =========================================================

const STATS_LINE: &str = "stats-error-0-1";

#[gpui::test]
fn stats_that_met_a_starting_gadget_load_once_it_runs(cx: &mut TestAppContext) {
    let mut rig = open_page(&[("enabled.bangs", json!(false))], |_| {}, cx);
    let gadgets = rig.gadgets.clone();

    gadgets.stop_gadgets();
    rig.switch_gadget(true);
    assert!(rig.has(STATS_LINE), "the gadget cannot answer yet");

    gadgets.run_gadgets();
    rig.cx.run_until_parked();
    assert!(!rig.has(STATS_LINE));
}

#[gpui::test]
fn failed_stats_are_asked_again_only_after_a_change_from_outside(cx: &mut TestAppContext) {
    let refuse = |gadgets: &FakeGadgets| {
        for _ in 0..2 {
            gadgets.script_stats(
                "bangs",
                "settings_stats",
                Err(PortError::new("no database")),
            );
        }
    };
    let mut rig = open_page(&[], refuse, cx);
    let asked = |rig: &Rig| {
        rig.gadgets
            .calls()
            .iter()
            .filter(|call| *call == "stats bangs settings_stats")
            .count()
    };
    assert_eq!(asked(&rig), 1);
    assert!(rig.has(STATS_LINE));

    rig.gadgets.announce();
    rig.cx.run_until_parked();
    assert_eq!(asked(&rig), 2);
    assert!(rig.has(STATS_LINE), "a running gadget's error still shows");
}
