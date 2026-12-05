// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetSource`: the source of a gadget's page (architecture section
//! 8.5).
//!
//! Values live under `gadgets.<id>.<key>`. The settings model announces
//! a write to the gadget host, which tells the gadget through
//! `on-setting-changed`. Stats and actions are messages with the
//! reserved `settings_` prefix, sent through the gadgets model. The
//! payload names the kind of item, `{"kind":"stats"}` or
//! `{"kind":"action"}`.

use std::rc::Rc;

use gpui::{App, Entity, SharedString, Subscription, Task, Window};
use serde::Deserialize;
use serde_json::Value;
use torchsnap_core::error::SharedError;
use torchsnap_core::settings::page::SettingsPage;

use crate::app_state;
use crate::models::gadgets::GadgetsModel;
use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::windows::settings::page_view::{ActionOutcome, PageSource, PageView, StatLine};

/// The payload of a `stats` item's call. A stats and an action item share
/// the method namespace, so the payload tells the gadget which of the two
/// it is asked.
const STATS_CALL: &str = r#"{"kind":"stats"}"#;

/// The payload of an `action` item's call.
const ACTION_CALL: &str = r#"{"kind":"action"}"#;

pub struct GadgetSource {
    id: String,
    settings: Entity<SettingsModel>,
    gadgets: Entity<GadgetsModel>,
}

impl GadgetSource {
    pub fn new(
        id: impl Into<String>,
        settings: Entity<SettingsModel>,
        gadgets: Entity<GadgetsModel>,
    ) -> Self {
        Self {
            id: id.into(),
            settings,
            gadgets,
        }
    }

    fn settings_key(&self, key: &str) -> String {
        format!("gadgets.{}.{key}", self.id)
    }
}

impl PageSource for GadgetSource {
    fn value(&self, key: &str, cx: &App) -> Option<Value> {
        self.settings
            .read(cx)
            .get_raw(&self.settings_key(key))
            .cloned()
    }

    fn set_value(&self, key: &str, value: Value, cx: &mut App) {
        let key = self.settings_key(key);
        self.settings
            .update(cx, |settings, cx| settings.set_raw(&key, value, cx));
    }

    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<Vec<StatLine>, PortError>> {
        let answer = self
            .gadgets
            .read(cx)
            .message(&self.id, source, STATS_CALL, cx);
        cx.spawn(async move |_| parse_stats(&answer.await?))
    }

    fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>> {
        let answer = self
            .gadgets
            .read(cx)
            .message(&self.id, action, ACTION_CALL, cx);
        cx.spawn(async move |_| parse_outcome(&answer.await?))
    }

    fn enabled(&self, cx: &App) -> bool {
        self.gadgets.read(cx).is_enabled(&self.id, cx)
    }

    fn observe(&self, cx: &mut App, mut on_change: Box<dyn FnMut(&mut App)>) -> Subscription {
        // The enabled flag and every value are settings entries.
        cx.observe(&self.settings, move |_, cx| on_change(cx))
    }
}

/// The view of the page `gadget` declares. It is window state under the
/// gadget's id, so it lives while a frame draws it and goes, with its
/// tasks, in the first frame that does not.
pub fn page_view(
    gadget: &str,
    page: &SettingsPage,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PageView> {
    let models = app_state::models(cx);
    let key = SharedString::from(format!("gadget-page-{gadget}"));
    window.use_keyed_state(key, cx, |window, cx| {
        let source: Rc<dyn PageSource> =
            Rc::new(GadgetSource::new(gadget, models.settings, models.gadgets));
        PageView::new(gadget.to_owned(), page.clone(), source, window, cx)
    })
}

// =========================================================
// What a gadget answers
// =========================================================

#[derive(Deserialize)]
struct StatsReply {
    rows: Vec<StatRowReply>,
}

#[derive(Deserialize)]
struct StatRowReply {
    label: String,
    value: String,
}

#[derive(Deserialize)]
struct ActionReply {
    message: Option<String>,
}

fn unreadable(error: serde_json::Error) -> PortError {
    PortError::caused_by(
        "The gadget sent an answer the page cannot read",
        SharedError::new(error),
    )
}

/// `{"rows":[{"label":"..","value":".."}]}`
fn parse_stats(answer: &str) -> Result<Vec<StatLine>, PortError> {
    let reply: StatsReply = serde_json::from_str(answer).map_err(unreadable)?;
    Ok(reply
        .rows
        .into_iter()
        .map(|row| StatLine {
            label: row.label,
            value: row.value,
        })
        .collect())
}

/// `{}` or `{"message":".."}`; a gadget that answers nothing (`null`)
/// reports nothing.
fn parse_outcome(answer: &str) -> Result<ActionOutcome, PortError> {
    let reply: Option<ActionReply> = serde_json::from_str(answer).map_err(unreadable)?;
    let message = reply
        .and_then(|reply| reply.message)
        .filter(|message| !message.is_empty());
    Ok(ActionOutcome { message })
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{
        AppContext as _, Context, IntoElement, Modifiers, ParentElement as _, Render, Styled as _,
        TestAppContext, VisualTestContext, Window, div, px,
    };
    use serde_json::json;
    use torchsnap_core::settings::page::{ActionStyle, Item, Section, SettingsPage};

    use super::*;
    use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
    use crate::test_support::settings::{FakeSettings, settings_model};
    use crate::windows::settings::page_view::PageView;

    fn line(label: &str, value: &str) -> StatLine {
        StatLine {
            label: label.to_owned(),
            value: value.to_owned(),
        }
    }

    #[test]
    fn stats_rows_keep_their_order() {
        let answer = r#"{"rows":[{"label":"Lists","value":"3"},{"label":"Age","value":"2 days"}]}"#;
        assert_eq!(
            parse_stats(answer),
            Ok(vec![line("Lists", "3"), line("Age", "2 days")])
        );
    }

    #[test]
    fn an_empty_stats_answer_has_no_rows() {
        assert_eq!(parse_stats(r#"{"rows":[]}"#), Ok(Vec::new()));
    }

    #[test]
    fn a_stats_answer_of_another_shape_is_an_error_with_its_cause() {
        for answer in [
            "null",
            "{}",
            "not json",
            r#"{"rows":[{"label":"Lists","value":3}]}"#,
            r#"{"rows":[{"label":"Lists"}]}"#,
        ] {
            let error = parse_stats(answer).expect_err(answer);
            assert_eq!(
                error.message,
                "The gadget sent an answer the page cannot read"
            );
            assert!(error.detail().is_some(), "{answer} names its cause");
            assert!(
                error.cause.is_some(),
                "{answer} keeps its cause for the log"
            );
        }
    }

    #[test]
    fn an_action_answer_may_carry_a_message() {
        assert_eq!(
            parse_outcome(r#"{"message":"Updated 3 lists"}"#),
            Ok(ActionOutcome {
                message: Some("Updated 3 lists".to_owned())
            })
        );
    }

    #[test]
    fn an_action_answer_without_a_message_reports_nothing() {
        for answer in ["{}", "null", r#"{"message":null}"#, r#"{"message":""}"#] {
            assert_eq!(
                parse_outcome(answer),
                Ok(ActionOutcome::default()),
                "{answer}"
            );
        }
    }

    #[test]
    fn an_action_answer_of_another_shape_is_an_error() {
        for answer in ["[]", "not json", r#"{"message":4}"#] {
            assert!(parse_outcome(answer).is_err(), "{answer}");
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
        let gadgets = FakeGadgets::new(vec![native("bangs", "Bangs")]);
        script(&gadgets);
        let (settings, models) = cx.update(|cx| {
            let settings = settings_model(FakeSettings::new(stored.iter().cloned()), cx);
            let models = gadgets_model(gadgets.clone(), settings.clone(), cx);
            (settings, models)
        });
        let source: Rc<dyn PageSource> =
            Rc::new(GadgetSource::new("bangs", settings.clone(), models));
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
    fn stats_are_a_message_to_the_gadget_and_show_its_rows(cx: &mut TestAppContext) {
        let rig = open_page(
            &[],
            |gadgets| {
                gadgets.script_message(
                    "bangs",
                    "settings_stats",
                    Ok(r#"{"rows":[{"label":"Lists","value":"3"}]}"#),
                );
            },
            cx,
        );
        assert_eq!(
            rig.gadgets.calls().last().map(String::as_str),
            Some(r#"message bangs settings_stats {"kind":"stats"}"#)
        );
        let rows = rig
            .page
            .read_with(&rig.cx, |page, _| page.stat_rows((0, 1)));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].value, "3");
    }

    #[gpui::test]
    fn an_action_is_a_message_whose_reply_message_shows(cx: &mut TestAppContext) {
        let mut rig = open_page(
            &[],
            |gadgets| {
                gadgets.script_message(
                    "bangs",
                    "settings_refresh",
                    Ok(r#"{"message":"Updated 3 lists"}"#),
                );
            },
            cx,
        );
        rig.click("control-0-2");
        let message = rig
            .page
            .read_with(&rig.cx, |page, _| page.action_message((0, 2)));
        assert_eq!(message, Some("Updated 3 lists".to_owned()));
    }

    #[gpui::test]
    fn an_action_press_names_the_kind_of_its_item_in_the_payload(cx: &mut TestAppContext) {
        let mut rig = open_page(&[], |_| {}, cx);
        rig.click("control-0-2");
        assert!(
            rig.gadgets
                .calls()
                .iter()
                .any(|call| call == r#"message bangs settings_refresh {"kind":"action"}"#),
            "{:?}",
            rig.gadgets.calls()
        );
    }

    #[gpui::test]
    fn a_gadget_error_is_the_rows_inline_error(cx: &mut TestAppContext) {
        let mut rig = open_page(
            &[],
            |gadgets| {
                gadgets.script_message(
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
                .any(|call| call.starts_with("message")),
            "a disabled gadget is not asked for stats"
        );
        rig.click("control-0-0");
        assert_eq!(rig.stored("gadgets.bangs.on"), None, "the switch is off");
        rig.click("control-0-2");
        assert!(
            !rig.gadgets
                .calls()
                .iter()
                .any(|call| call.starts_with("message")),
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
            Some(r#"message bangs settings_stats {"kind":"stats"}"#)
        );
    }
}
