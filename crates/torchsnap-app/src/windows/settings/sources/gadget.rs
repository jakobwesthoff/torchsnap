// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetSource`: the source of a gadget's page (architecture section
//! 8.5).
//!
//! Values live under `gadgets.<id>.<key>`. The settings model announces
//! a write to the gadget host, which tells the gadget through the
//! `setting-changed` event of `gadget-events.update`. Stats and actions are asked of the gadget through
//! the gadgets model, by the name of their item.

use std::rc::Rc;

use gpui::{App, Entity, SharedString, Subscription, Task, Window};
use serde_json::Value;
use torchsnap_core::gadgets::SettingsActionReply;
use torchsnap_core::settings::page::SettingsPage;

use crate::app_state;
use crate::models::gadgets::GadgetsModel;
use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::windows::settings::page_view::{ActionOutcome, PageSource, PageView, StatLine};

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
        let answer = self.gadgets.read(cx).stats(&self.id, source, cx);
        cx.spawn(async move |_| {
            Ok(answer
                .await?
                .into_iter()
                .map(|row| StatLine {
                    label: row.label,
                    value: row.value,
                })
                .collect())
        })
    }

    fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>> {
        let answer = self.gadgets.read(cx).settings_action(&self.id, action, cx);
        cx.spawn(async move |_| outcome_of_settings_action(answer.await?))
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

/// How an action's reply reaches the page. A message of the gadget is a
/// failure: the page shows it in red under the action until the next run.
/// This one function decides between that and a plain note under the
/// action.
fn outcome_of_settings_action(reply: SettingsActionReply) -> Result<ActionOutcome, PortError> {
    match reply.message.filter(|message| !message.is_empty()) {
        Some(message) => Err(PortError::new(message)),
        None => Ok(ActionOutcome::default()),
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{
        AppContext as _, Context, IntoElement, Modifiers, ParentElement as _, Render, Styled as _,
        TestAppContext, VisualTestContext, Window, div, px,
    };
    use serde_json::json;
    use torchsnap_core::error::SharedError;
    use torchsnap_core::settings::page::{ActionStyle, Item, Section, SettingsPage};

    use super::*;
    use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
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
    fn a_reply_without_a_message_reports_nothing() {
        for message in [None, Some(String::new())] {
            assert_eq!(
                outcome_of_settings_action(SettingsActionReply { message }),
                Ok(ActionOutcome::default())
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
    fn stats_are_asked_of_the_gadget_and_show_its_rows(cx: &mut TestAppContext) {
        let rig = open_page(
            &[],
            |gadgets| {
                gadgets.script_stats(
                    "bangs",
                    "settings_stats",
                    Ok(vec![torchsnap_core::gadgets::StatLine {
                        label: "Lists".to_owned(),
                        value: "3".to_owned(),
                    }]),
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
}
