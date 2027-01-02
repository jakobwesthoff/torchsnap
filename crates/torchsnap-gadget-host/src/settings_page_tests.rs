// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::host_fixture::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::commands::types::ActionOutcome;
use torchsnap_gadget_services::host_api::gadget_contract::Gadget;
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
/// action item (`clear`) of its settings page. The action reports a
/// failure.
struct SettingsPageGadget {
    id: GadgetId,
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
    ) -> anyhow::Result<torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply>
    {
        anyhow::ensure!(item == "clear", "no action \"{item}\"");
        Ok(
            torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply {
                message: Some("the cache is locked".into()),
            },
        )
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }
}

/// A host over a `SettingsPageGadget` with the id `id`, started.
fn settings_page_fixture(id: &'static str) -> Fixture {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(SettingsPageGadget { id: gid(id) }));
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
        format!("{refused:#}").contains("a tree the host refused"),
        "{refused:#}"
    );

    let reply = host
        .settings_action(&gid("pager"), "clear", None)
        .expect("answers");
    assert_eq!(reply.message.as_deref(), Some("the cache is locked"));
    let error = host
        .settings_action(&gid("pager"), "other", None)
        .expect_err("no such item");
    assert_eq!(format!("{error:#}"), "no action \"other\"");
}

#[test]
fn the_stats_and_actions_of_a_gadget_that_is_unknown_or_off_are_refused() {
    let fixture = settings_page_fixture("pager");
    let host = &fixture.host;

    let unknown = host.stats(&gid("ghost"), "totals").expect_err("unknown");
    assert_eq!(unknown.to_string(), "unknown gadget source: ghost");
    let unknown = host
        .settings_action(&gid("ghost"), "clear", None)
        .expect_err("unknown");
    assert_eq!(unknown.to_string(), "unknown gadget source: ghost");

    host.slots[0].enabled.store(false, Ordering::SeqCst);
    let off = host.stats(&gid("pager"), "totals").expect_err("off");
    assert_eq!(off.to_string(), "gadget `pager` is disabled");
    let off = host
        .settings_action(&gid("pager"), "clear", None)
        .expect_err("off");
    assert_eq!(off.to_string(), "gadget `pager` is disabled");
}
