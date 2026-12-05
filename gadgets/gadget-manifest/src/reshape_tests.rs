// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The manifest of the gadget API 0.11: schedules, ids of entries,
//! settings page item ids, and the permissions that are left.

use crate::Manifest;
use crate::test_helpers::{minimal, minimal_declaring};

/// The text of the first error in the chain of a refusal, with its causes.
fn refusal(source: &str) -> String {
    let error = Manifest::parse(source).expect_err("the manifest is refused");
    crate::chain::Chain(&error).to_string()
}

/// A settings page with one stats item whose `id` is `id`.
fn page_with_item_id(id: &str) -> String {
    minimal(&format!(
        "[[settings-page.section]]\n\
         [[settings-page.section.item]]\n\
         type = \"stats\"\n\
         id = {id:?}\n"
    ))
}

// ----- schedules ---------------------------------------------------------

#[test]
fn a_schedule_is_a_table_keyed_by_its_id() {
    let manifest = Manifest::parse(&minimal(
        "[schedules.heartbeat]\ncron = \"*/5 * * * *\"\n\
         [schedules.cleanup]\ncron = \"0 3 * * *\"",
    ))
    .expect("the manifest parses");
    assert!(
        manifest.unknown_keys.is_empty(),
        "{:?}",
        manifest.unknown_keys
    );
    let ids: Vec<&str> = manifest.schedules.keys().map(String::as_str).collect();
    assert_eq!(ids, ["cleanup", "heartbeat"]);
    assert_eq!(manifest.schedules["heartbeat"].cron, "*/5 * * * *");
}

#[test]
fn a_schedule_with_a_bad_cron_expression_is_refused_naming_its_id() {
    let text = refusal(&minimal("[schedules.heartbeat]\ncron = \"every minute\""));
    assert!(text.contains("heartbeat"), "{text}");
}

#[test]
fn a_schedule_takes_no_other_key() {
    refusal(&minimal(
        "[schedules.heartbeat]\ncron = \"* * * * *\"\nschedule = \"* * * * *\"",
    ));
}

#[test]
fn a_tasks_array_is_refused_with_the_new_form() {
    let text = refusal(&minimal(
        "[[tasks]]\nid = \"heartbeat\"\nschedule = \"* * * * *\"",
    ));
    assert!(
        text.contains("[schedules.<id>]") && text.contains("cron"),
        "{text}"
    );
}

#[test]
fn a_tasks_array_of_a_gadget_for_another_api_is_not_judged() {
    let manifest = Manifest::parse(&minimal_declaring(
        "0.2",
        "[[tasks]]\nid = \"heartbeat\"\nschedule = \"* * * * *\"",
    ))
    .expect("the header parses");
    assert!(manifest.schedules.is_empty());
}

// ----- ids of entries ----------------------------------------------------

/// What an id may not look like, each refused on its own.
const BAD_IDS: [&str; 5] = ["", "Bad", "-x", "a_b", "a b"];

#[test]
fn a_schedule_id_outside_the_charset_is_refused() {
    for id in BAD_IDS {
        let source = minimal(&format!("[schedules.{id:?}]\ncron = \"* * * * *\""));
        let text = refusal(&source);
        assert!(
            text.contains("schedule id") && text.contains(&format!("`{id}`")),
            "{id:?}: {text}"
        );
    }
}

#[test]
fn a_shortcut_id_outside_the_charset_is_refused() {
    for id in BAD_IDS {
        let source = minimal(&format!(
            "[shortcuts.{id:?}]\nlabel = \"Open\"\ndefault = \"CmdOrCtrl+O\""
        ));
        let text = refusal(&source);
        assert!(
            text.contains("shortcut id") && text.contains(&format!("`{id}`")),
            "{id:?}: {text}"
        );
    }
}

#[test]
fn a_settings_item_id_outside_the_charset_is_refused() {
    for id in BAD_IDS.into_iter().filter(|id| !id.is_empty()) {
        let text = refusal(&page_with_item_id(id));
        assert!(
            text.contains("settings item id") && text.contains(&format!("`{id}`")),
            "{id:?}: {text}"
        );
    }
    let text = refusal(&page_with_item_id(""));
    assert!(text.contains("id must not be empty"), "{text}");
}

#[test]
fn ids_of_lowercase_letters_digits_and_inner_hyphens_are_accepted() {
    let manifest = Manifest::parse(&minimal(
        "[schedules.nightly-2]\ncron = \"0 3 * * *\"\n\
         [shortcuts.open-history]\nlabel = \"Open\"\ndefault = \"CmdOrCtrl+O\"",
    ))
    .expect("the manifest parses");
    assert_eq!(manifest.schedules.len(), 1);
    assert_eq!(manifest.shortcuts.len(), 1);
}

#[test]
fn an_entry_id_is_judged_by_the_same_rule_as_a_gadget_id() {
    for id in ["a", "a1", "a-b", "a--b", "1"] {
        crate::validate_entry_id("schedule", id).expect(id);
    }
    for id in BAD_IDS {
        let error = crate::validate_entry_id("schedule", id).expect_err(id);
        assert!(error.to_string().contains("schedule id"), "{error}");
    }
}

// ----- settings page item ids -------------------------------------------

#[test]
fn a_settings_item_takes_an_id_not_a_message() {
    let manifest = Manifest::parse(&page_with_item_id("stats")).expect("the page parses");
    let page = manifest.settings_page.expect("a page");
    let item = &page.sections[0].items[0];
    assert!(
        matches!(item, crate::page::Item::Stats { source, .. } if source == "stats"),
        "{item:?}"
    );

    let text = refusal(&minimal(
        "[[settings-page.section]]\n\
         [[settings-page.section.item]]\n\
         type = \"stats\"\n\
         message = \"settings_stats\"\n",
    ));
    assert!(text.contains("message"), "{text}");
}

#[test]
fn two_items_with_one_id_are_refused() {
    let text = refusal(&minimal(
        "[[settings-page.section]]\n\
         [[settings-page.section.item]]\ntype = \"stats\"\nid = \"stats\"\n\
         [[settings-page.section.item]]\ntype = \"action\"\nlabel = \"Go\"\nid = \"stats\"\n",
    ));
    assert!(text.contains("`stats`") && text.contains("twice"), "{text}");
}

// ----- permissions -------------------------------------------------------

#[test]
fn a_storage_table_alone_grants_the_database() {
    let manifest = Manifest::parse(&minimal("[storage.sql]\nmigrations = []"))
        .expect("the storage table is the grant");
    assert!(
        manifest
            .storage
            .is_some_and(|storage| storage.sql.is_some())
    );
}

#[test]
fn the_permission_keys_that_went_are_refused() {
    for key in ["sql-storage", "settings", "frecency", "icon-cache"] {
        let text = refusal(&minimal(&format!("[permissions]\n{key} = true")));
        assert!(
            text.contains(&format!("unknown field `{key}`")),
            "{key}: {text}"
        );
    }
}

#[test]
fn the_app_icons_key_grants_app_icons() {
    let manifest = Manifest::parse(&minimal("[permissions]\napp-icons = true"))
        .expect("app-icons is a permission");
    assert!(manifest.permissions.is_some_and(|p| p.app_icons));
}
