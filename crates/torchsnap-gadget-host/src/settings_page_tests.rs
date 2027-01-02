// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::host_fixture::*;
use std::sync::Arc;
use torchsnap_base::console::{Collector, Level, Record, Value};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::commands::types::{ActionOutcome, Effect, ViewRequest};
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, GadgetMessage};
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

#[test]
fn a_settings_action_hands_the_stamp_of_its_click_to_the_gadget() {
    let (fixture, seen, _sink) = stamp_fixture();

    fixture
        .host
        .settings_action(
            &gid("stamper"),
            "sign-in",
            Some(stamp_of(7, std::time::Duration::ZERO)),
        )
        .expect("answers");

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        ["settings action sign-in Some(7)"]
    );
}

/// A gadget that answers one statistics item (`totals`) and one
/// action item (`clear`) of its settings page. The action answers with
/// the effects `on_clear`.
struct SettingsPageGadget {
    id: GadgetId,
    on_clear: Vec<Effect>,
}

impl Gadget for SettingsPageGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    /// `totals` is a facts tree; `button` holds an actionable, which a
    /// stats tree may not.
    fn stats(&self, item: &str) -> anyhow::Result<torchsnap_gadget_ui::wire::TreeJson> {
        let tree = match item {
            "totals" => serde_json::to_value(totals()).expect("a facts tree writes"),
            "button" => serde_json::json!({ "actionable": { "key": "go", "label": "Go",
                "actions": { "primary": { "command": "go" } },
                "child": { "text": { "text": "Go" } } } }),
            _ => anyhow::bail!("no statistics \"{item}\""),
        };
        Ok(torchsnap_gadget_ui::wire::TreeJson::from_json(
            tree.to_string(),
        ))
    }

    fn settings_action(
        &self,
        item: &str,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<ActionOutcome> {
        anyhow::ensure!(item == "clear", "no action \"{item}\"");
        Ok(outcome_of(self.on_clear.clone()))
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }
}

/// A host over a `SettingsPageGadget` with the id `id`, started. Its action
/// fails.
fn settings_page_fixture(id: &'static str) -> Fixture {
    page_fixture_answering(id, vec![Effect::Fail("the cache is locked".into())])
}

fn page_fixture_answering(id: &'static str, on_clear: Vec<Effect>) -> Fixture {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(SettingsPageGadget {
        id: gid(id),
        on_clear,
    }));
    start(&mut fixture);
    fixture
}

/// The facts `SettingsPageGadget` answers for its `totals` item.
fn totals() -> torchsnap_ui_kit::Primitive<String> {
    use torchsnap_ui_kit::components::{Fact, FactValue, Facts, STATS_TEXT_SIZE, facts};
    use torchsnap_ui_kit::text::Line;
    facts(Facts {
        size: STATS_TEXT_SIZE,
        ..Facts::new(vec![Fact {
            label: Line::sanitized("Entries"),
            value: FactValue::Text(Line::sanitized("3")),
        }])
    })
}

#[test]
fn the_stats_and_actions_of_a_settings_page_go_to_the_gadget_that_owns_them() {
    let fixture = settings_page_fixture("pager");
    let host = &fixture.host;

    let tree = host
        .stats(&gid("pager"), "totals")
        .expect("the gadget answers");
    assert_eq!(tree, totals());
    let error = host
        .stats(&gid("pager"), "other")
        .expect_err("no such item");
    assert_eq!(format!("{error:#}"), "no statistics \"other\"");
    let refused = host
        .stats(&gid("pager"), "button")
        .expect_err("a stats tree may hold nothing to run");
    assert!(
        format!("{refused:#}").contains("Could not show the statistics: "),
        "{refused:#}"
    );

    let error = host
        .settings_action(&gid("pager"), "clear", None)
        .expect_err("a message is the action's failure");
    let message = error.downcast_ref::<GadgetMessage>();
    assert_eq!(
        message.map(|message| message.0.as_str()),
        Some("the cache is locked")
    );
    let error = host
        .settings_action(&gid("pager"), "other", None)
        .expect_err("no such item");
    assert_eq!(format!("{error:#}"), "no action \"other\"");
}

#[test]
fn a_refused_statistics_tree_writes_a_warning_of_the_gadget() {
    let mut fixture = settings_page_fixture("pager");
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());

    fixture
        .host
        .stats(&gid("pager"), "totals")
        .expect("the gadget answers");
    let warnings = || {
        let mut records = collector.records();
        records.retain(|record| record.level == Level::Warn);
        records
    };
    assert!(warnings().is_empty(), "a shown tree writes none");
    fixture
        .host
        .stats(&gid("pager"), "button")
        .expect_err("a stats tree may hold nothing to run");

    let records = warnings();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].target, "gadget.ui");
    assert_eq!(records[0].gadget.as_deref(), Some("pager"));
    assert!(
        records[0]
            .message
            .starts_with("refused the tree of the statistics \"button\": "),
        "{}",
        records[0].message
    );
}

#[test]
fn the_stats_and_actions_of_a_gadget_that_is_unknown_or_off_are_refused() {
    let fixture = settings_page_fixture("pager");
    let host = &fixture.host;

    let unknown = host.stats(&gid("ghost"), "totals").expect_err("unknown");
    assert_eq!(unknown.to_string(), "There is no gadget with the id ghost");
    let unknown = host
        .settings_action(&gid("ghost"), "clear", None)
        .expect_err("unknown");
    assert_eq!(unknown.to_string(), "There is no gadget with the id ghost");

    host.slots[0].mark_enabled(false);
    let off = host.stats(&gid("pager"), "totals").expect_err("off");
    assert_eq!(off.to_string(), "The gadget is turned off");
    let off = host
        .settings_action(&gid("pager"), "clear", None)
        .expect_err("off");
    assert_eq!(off.to_string(), "The gadget is turned off");
}

// =========================================================
// What an action's effects do
// =========================================================

/// What came of an action that answered with some effects.
struct Ran {
    fixture: Fixture,
    answer: Result<(), String>,
    records: Vec<Arc<Record>>,
}

impl Ran {
    fn records_of(&self, target: &str) -> Vec<&Arc<Record>> {
        self.records
            .iter()
            .filter(|record| record.target == target)
            .collect()
    }

    fn problem(&self) -> Option<String> {
        self.fixture
            .host
            .status()
            .borrow()
            .get(&gid("pager"))
            .and_then(|status| status.problem.clone())
    }
}

fn running_clear_with(effects: Vec<Effect>) -> Ran {
    let mut fixture = page_fixture_answering("pager", effects);
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    let answer = fixture
        .host
        .settings_action(&gid("pager"), "clear", None)
        .map_err(|error| format!("{error:#}"));
    Ran {
        records: collector.records(),
        answer,
        fixture,
    }
}

#[test]
fn a_settings_action_without_effects_worked_and_writes_no_record() {
    let ran = running_clear_with(Vec::new());

    assert_eq!(ran.answer, Ok(()));
    assert!(ran.records_of("gadget.settings_action").is_empty());
    assert!(ran.records_of("gadget.effect").is_empty());
}

#[test]
fn a_settings_action_that_fails_writes_one_warning_with_the_item_and_the_reason() {
    let ran = running_clear_with(vec![Effect::Fail("the cache is locked".into())]);

    assert_eq!(ran.answer, Err("the cache is locked".to_owned()));
    let records = ran.records_of("gadget.settings_action");
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, Level::Warn);
    assert_eq!(records[0].gadget.as_deref(), Some("pager"));
    assert_eq!(
        records[0].message,
        "Could not run the settings action clear: the cache is locked"
    );
    let field = |name: &str, text: &str| (name.to_owned(), Value::Text(text.to_owned()));
    assert_eq!(
        records[0].fields,
        [
            field("item", "clear"),
            field("reason", "the cache is locked")
        ]
    );
}

#[test]
fn a_second_message_of_a_settings_action_is_dropped_with_a_warning() {
    let ran = running_clear_with(vec![
        Effect::Fail("first".into()),
        Effect::Fail("second".into()),
        Effect::Fail("third".into()),
    ]);

    assert_eq!(ran.answer, Err("first".to_owned()));
    let dropped = ran.records_of("gadget.effect");
    assert_eq!(dropped.len(), 1, "{dropped:#?}");
    assert_eq!(dropped[0].level, Level::Warn);
    assert!(
        dropped[0].message.contains("fail")
            && dropped[0].message.contains("2 in all")
            && dropped[0].message.contains("a settings action"),
        "{}",
        dropped[0].message
    );
}

#[test]
fn a_settings_action_that_reports_or_clears_a_problem_reaches_the_status() {
    let ran = running_clear_with(vec![Effect::ReportProblem("it broke".into())]);
    assert_eq!(ran.answer, Ok(()), "a problem is no failure of the action");
    assert_eq!(ran.problem().as_deref(), Some("it broke"));

    let ran = running_clear_with(vec![
        Effect::ReportProblem("it broke".into()),
        Effect::ClearProblem,
    ]);
    assert_eq!(ran.answer, Ok(()));
    assert_eq!(ran.problem(), None);
}

#[test]
fn a_settings_action_drops_an_effect_it_has_no_use_for_and_warns_once_by_kind() {
    let ran = running_clear_with(vec![
        Effect::Dismiss,
        Effect::CloseView,
        Effect::OpenView(ViewRequest::named("calendar")),
        Effect::Dismiss,
        Effect::SetQuery("q".into()),
        Effect::Select("row".into()),
    ]);

    assert_eq!(ran.answer, Ok(()));
    assert!(ran.fixture.services.calls().is_empty());
    let dropped: Vec<_> = ran
        .records_of("gadget.effect")
        .iter()
        .map(|record| (record.level, record.fields.clone()))
        .collect();
    let drop_of = |name: &str, count: i64| {
        (
            Level::Warn,
            vec![
                ("effect".to_owned(), Value::Text(name.to_owned())),
                ("count".to_owned(), Value::Int(count)),
            ],
        )
    };
    assert_eq!(
        dropped,
        [
            drop_of("dismiss", 2),
            drop_of("close-view", 1),
            drop_of("open-view", 1),
            drop_of("set-query", 1),
            drop_of("select", 1)
        ]
    );
}

#[test]
fn a_settings_action_that_opens_settings_does_nothing_and_says_nothing() {
    let ran = running_clear_with(vec![Effect::OpenSettings]);
    assert_eq!(ran.answer, Ok(()));
    assert!(ran.fixture.services.calls().is_empty());
    assert!(ran.records_of("gadget.effect").is_empty());

    // It does not stand in for a launcher that closes, so a failure beside
    // it still counts.
    let ran = running_clear_with(vec![
        Effect::OpenSettings,
        Effect::Fail("no network".into()),
    ]);
    assert_eq!(ran.answer, Err("no network".to_owned()));
}
