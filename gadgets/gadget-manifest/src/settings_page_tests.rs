// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::Manifest;
use crate::page::{ActionStyle, Item, Test};
use crate::test_helpers::minimal;
use serde_json::json;

fn page(extra: &str) -> crate::page::SettingsPage {
    Manifest::parse(&minimal(extra))
        .expect("manifest parses")
        .settings_page
        .expect("manifest declares a page")
}

fn rejection(extra: &str) -> String {
    let error = Manifest::parse(&minimal(extra)).expect_err("page breaks a rule");
    crate::chain::Chain(&error).to_string()
}

#[test]
fn tables_that_do_not_have_the_pages_shape_are_unreadable_at_the_page() {
    let error = Manifest::parse(&minimal("[settings-page]\nsection = 5\n"))
        .expect_err("the page tables have the wrong shape");

    let super::ManifestError::InvalidSettingsPage { source } = &error else {
        panic!("expected an invalid settings page, got {error:?}");
    };
    assert_eq!(source.at(), &super::PageLocation::Page);
    assert!(
        matches!(source.problem(), super::PageProblem::Unreadable { .. }),
        "{source}"
    );
    assert!(
        crate::chain::Chain(&error)
            .to_string()
            .starts_with("invalid settings page: "),
    );
}

/// The only item of a one-section page whose item table body is
/// `item`, with `settings` declared before it.
fn only_item(settings: &str, item: &str) -> Item {
    let mut page = page(&format!(
        "[settings]\n{settings}\n[[settings-page.section]]\n[[settings-page.section.item]]\n{item}"
    ));
    page.sections.remove(0).items.remove(0)
}

fn item_rejection(settings: &str, item: &str) -> String {
    rejection(&format!(
        "[settings]\n{settings}\n[[settings-page.section]]\ntitle = \"Main\"\n\
             [[settings-page.section.item]]\n{item}"
    ))
}

const CALCULATOR: &str = r#"
        [settings]
        heuristic_enabled = true
        history_enabled = true
        retention_days = 30

        [[settings-page.section]]
        title = "Evaluation"

          [[settings-page.section.item]]
          type = "toggle"
          key = "heuristic_enabled"
          label = "Evaluate without the = prefix"
          description = "Shows a result for text that looks like maths."

        [[settings-page.section]]
        title = "History"

          [[settings-page.section.item]]
          type = "toggle"
          key = "history_enabled"
          label = "Keep a history"

          [[settings-page.section.item]]
          type = "slider"
          key = "retention_days"
          label = "Keep entries for"
          min = 1
          max = 365
          step = 1
          format = { unit = "day", plural = "days", labels = { "365" = "1 year" } }
          enabled-when = { key = "history_enabled", is = true }

          [[settings-page.section.item]]
          type = "stats"
          id = "stats"
          refresh = true

          [[settings-page.section.item]]
          type = "action"
          label = "Clear history"
          id = "clear-history"
          style = "destructive"
          confirm = "Clear the whole history?"
    "#;

// =====================================================
// The calculator page of the architecture plan
// =====================================================

#[test]
fn calculator_page_parses() {
    let page = page(CALCULATOR);
    let titles: Vec<_> = page.sections.iter().map(|s| s.title.as_deref()).collect();
    assert_eq!(titles, [Some("Evaluation"), Some("History")]);

    let history = &page.sections[1].items;
    let types: Vec<_> = history.iter().map(Item::type_name).collect();
    assert_eq!(types, ["toggle", "slider", "stats", "action"]);

    let Item::Slider {
        key,
        min,
        max,
        step,
        integer,
        format,
        enabled_when,
        ..
    } = &history[1]
    else {
        panic!("second item is the slider");
    };
    assert_eq!(key, "retention_days");
    assert_eq!((*min, *max, *step, *integer), (1.0, 365.0, 1.0, true));
    assert_eq!(format.display(365.0), "1 year");
    assert_eq!(format.display(30.0), "30 days");
    assert_eq!(enabled_when.len(), 1);
    assert_eq!(enabled_when[0].key, "history_enabled");
    assert_eq!(enabled_when[0].test, Test::Is(json!(true)));

    assert_eq!(
        history[2],
        Item::Stats {
            label: None,
            source: "stats".into(),
            refresh: true,
        }
    );
    let Item::Action {
        action,
        style,
        confirm,
        ..
    } = &history[3]
    else {
        panic!("fourth item is the action");
    };
    assert_eq!(action, "clear-history");
    assert_eq!(*style, ActionStyle::Destructive);
    assert_eq!(confirm.as_deref(), Some("Clear the whole history?"));
}

#[test]
fn manifest_without_a_page_has_none() {
    let manifest = Manifest::parse(&minimal("[settings]\nflag = true")).expect("parses");
    assert!(manifest.settings_page.is_none());
}

// =====================================================
// Item types and fields
// =====================================================

#[test]
fn unknown_item_type_rejects_the_manifest() {
    let error = rejection(&CALCULATOR.replace("type = \"stats\"", "type = \"chart\""));
    assert_eq!(
        error,
        "invalid settings page: section 2 \"History\", item 3: unknown item type \"chart\""
    );
}

#[test]
fn item_without_a_string_type_is_rejected() {
    assert_eq!(
        item_rejection("flag = true", "key = \"flag\"\nlabel = \"Flag\""),
        "invalid settings page: section 1 \"Main\", item 1: the item has no type"
    );
    assert_eq!(
        item_rejection("flag = true", "type = 1"),
        "invalid settings page: section 1 \"Main\", item 1: type must be a string, found integer"
    );
}

#[test]
fn field_of_another_type_is_rejected() {
    let error = item_rejection(
        "flag = true",
        "type = \"toggle\"\nkey = \"flag\"\nlabel = \"Flag\"\nplaceholder = \"x\"",
    );
    assert!(
        error.starts_with(
            "invalid settings page: section 1 \"Main\", item 1 (toggle): unknown field `placeholder`"
        ),
        "{error}"
    );
}

#[test]
fn missing_required_field_is_rejected() {
    let error = item_rejection("flag = true", "type = \"toggle\"\nkey = \"flag\"");
    assert_eq!(
        error,
        "invalid settings page: section 1 \"Main\", item 1 (toggle): missing field `label`"
    );
}

#[test]
fn unknown_fields_of_page_and_section_are_rejected() {
    let error = rejection("[settings-page]\nsection = []\ncolumns = 2");
    assert!(error.contains("unknown field `columns`"), "{error}");

    let error = rejection(
        "[[settings-page.section]]\ntitle = \"A\"\nicon = \"x\"\n\
             [[settings-page.section.item]]\ntype = \"note\"\ntext = \"Hi\"",
    );
    assert!(error.contains("unknown field `icon`"), "{error}");
}

#[test]
fn page_and_sections_need_content() {
    let error = rejection("[settings-page]");
    assert!(error.contains("missing field `section`"), "{error}");
    assert_eq!(
        rejection("[settings-page]\nsection = []"),
        "invalid settings page: the page has no sections"
    );
    assert_eq!(
        rejection("[[settings-page.section]]\ntitle = \"Empty\""),
        "invalid settings page: section 1 \"Empty\": the section has no items"
    );
}

#[test]
fn defaults_of_optional_fields() {
    let Item::Slider { step, format, .. } = only_item(
        "days = 7",
        "type = \"slider\"\nkey = \"days\"\nlabel = \"Days\"\nmin = 1\nmax = 30",
    ) else {
        panic!("slider");
    };
    assert_eq!(step, 1.0);
    assert_eq!(format, Default::default());

    let Item::Text { secret, .. } = only_item(
        "name = \"\"",
        "type = \"text\"\nkey = \"name\"\nlabel = \"Name\"",
    ) else {
        panic!("text");
    };
    assert!(!secret);

    assert_eq!(
        only_item("", "type = \"stats\"\nid = \"stats\""),
        Item::Stats {
            label: None,
            source: "stats".into(),
            refresh: false,
        }
    );

    let Item::Action { style, confirm, .. } = only_item(
        "",
        "type = \"action\"\nlabel = \"Refresh\"\nid = \"refresh\"",
    ) else {
        panic!("action");
    };
    assert_eq!(style, ActionStyle::Normal);
    assert_eq!(confirm, None);
}

#[test]
fn an_action_button_caption_is_read_from_the_manifest() {
    let Item::Action { button, .. } = only_item(
        "",
        "type = \"action\"\nlabel = \"Clear history\"\nid = \"clear\"\nbutton = \"Clear\"",
    ) else {
        panic!("action");
    };
    assert_eq!(button.as_deref(), Some("Clear"));
}

#[test]
fn an_action_without_a_button_caption_has_none() {
    let Item::Action { button, .. } = only_item(
        "",
        "type = \"action\"\nlabel = \"Refresh\"\nid = \"refresh\"",
    ) else {
        panic!("action");
    };
    assert_eq!(button, None);
}

#[test]
fn a_blank_action_button_caption_is_rejected() {
    let error = item_rejection(
        "",
        "type = \"action\"\nlabel = \"Go\"\nid = \"go\"\nbutton = \" \"",
    );
    assert!(error.ends_with("button must not be empty"), "{error}");
}

#[test]
fn a_button_caption_is_no_field_of_other_item_types() {
    let error = item_rejection("", "type = \"stats\"\nid = \"stats\"\nbutton = \"Show\"");
    assert!(error.contains("button"), "{error}");
}

#[test]
fn unknown_action_style_is_rejected() {
    let error = item_rejection(
        "",
        "type = \"action\"\nlabel = \"Go\"\nid = \"go\"\nstyle = \"loud\"",
    );
    assert!(
        error.contains("item 1 (action): unknown variant `loud`"),
        "{error}"
    );
}

#[test]
fn choice_option_values_are_strings() {
    let item = only_item(
        "mascot_mode = \"full\"",
        r#"type = "choice"
               key = "mascot_mode"
               label = "Mascot"
               options = [
                 { value = "off", label = "Off" },
                 { value = "full", label = "Full" },
                 { value = "sidekick", label = "Sidekick" },
               ]"#,
    );
    let Item::Choice { options, .. } = item else {
        panic!("choice");
    };
    let values: Vec<_> = options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(values, ["off", "full", "sidekick"]);

    let error = item_rejection(
        "level = 1",
        r#"type = "choice"
               key = "level"
               label = "Level"
               options = [{ value = 1, label = "One" }, { value = 2, label = "Two" }]"#,
    );
    assert!(
        error.contains("item 1 (choice): invalid type: integer `1`"),
        "{error}"
    );
}

#[test]
fn note_with_link_parses() {
    assert_eq!(
        only_item(
            "",
            "type = \"note\"\ntext = \"Data from DuckDuckGo.\"\n\
                 link = { label = \"DuckDuckGo\", url = \"https://duckduckgo.com\" }",
        ),
        Item::Note {
            text: "Data from DuckDuckGo.".into(),
            link: Some(crate::page::Link {
                label: "DuckDuckGo".into(),
                url: "https://duckduckgo.com".into(),
            }),
        }
    );
}

// =====================================================
// Integer or float storage follows the default
// =====================================================

#[test]
fn integer_default_makes_an_integer_item() {
    let integer_of = |item: Item| match item {
        Item::Slider { integer, .. } | Item::Number { integer, .. } => integer,
        other => panic!("unexpected {}", other.type_name()),
    };
    let slider = "type = \"slider\"\nkey = \"v\"\nlabel = \"V\"\nmin = 0\nmax = 1\nstep = 1";
    assert!(integer_of(only_item("v = 1", slider)));
    assert!(!integer_of(only_item(
        "v = 0.5",
        &slider.replace("step = 1", "step = 0.1")
    )));

    let number = "type = \"number\"\nkey = \"v\"\nlabel = \"V\"";
    assert!(integer_of(only_item("v = 3", number)));
    assert!(!integer_of(only_item("v = 3.0", number)));
}

#[test]
fn integer_item_with_fractional_step_is_rejected() {
    let error = item_rejection(
        "days = 7",
        "type = \"slider\"\nkey = \"days\"\nlabel = \"Days\"\nmin = 1\nmax = 30\nstep = 0.5",
    );
    assert_eq!(
        error,
        "invalid settings page: section 1 \"Main\", item 1 (slider \"days\"): \
             step 0.5 must be a whole number, since the default is an integer"
    );
}

// =====================================================
// Validation against [settings]
// =====================================================

#[test]
fn key_missing_from_settings_is_rejected() {
    assert_eq!(
        item_rejection("", "type = \"toggle\"\nkey = \"flag\"\nlabel = \"Flag\""),
        "invalid settings page: section 1 \"Main\", item 1 (toggle \"flag\"): \
             key \"flag\" is not declared in [settings]"
    );
}

#[test]
fn datetime_default_counts_as_undeclared() {
    let error = item_rejection(
        "since = 2026-11-15",
        "type = \"text\"\nkey = \"since\"\nlabel = \"Since\"",
    );
    assert!(
        error.ends_with("key \"since\" is not declared in [settings]"),
        "{error}"
    );
}

#[test]
fn default_out_of_range_is_rejected() {
    let error = rejection(&CALCULATOR.replace("retention_days = 30", "retention_days = 400"));
    assert_eq!(
        error,
        "invalid settings page: section 2 \"History\", item 2 (slider \"retention_days\"): \
             default 400 is outside min 1 and max 365"
    );
}

#[test]
fn an_id_outside_the_id_rule_is_rejected() {
    let error = rejection(&CALCULATOR.replace("id = \"stats\"", "id = \"settings_stats\""));
    assert_eq!(
        error,
        "invalid settings page: section 2 \"History\", item 3 (stats \"settings_stats\"): \
             settings item id `settings_stats` is not valid: use lowercase letters, digits and \
             hyphens between them"
    );
}

// =====================================================
// Shortcut items
// =====================================================

const SHORTCUTS: &str = "[shortcuts]\n\
        open-history = { label = \"Open History\", default = \"CmdOrCtrl+Shift+H\" }\n";

#[test]
fn shortcut_item_needs_no_settings_entry() {
    let page = page(&format!(
        "{SHORTCUTS}[[settings-page.section]]\n\
             [[settings-page.section.item]]\ntype = \"shortcut\"\nshortcut = \"open-history\""
    ));
    assert_eq!(
        page.sections[0].items[0],
        Item::Shortcut {
            key: "shortcut.open-history".into(),
            label: "Open History".into(),
            description: None,
        }
    );
}

#[test]
fn shortcut_item_label_overrides_the_shortcut_label() {
    let page = page(&format!(
        "{SHORTCUTS}[[settings-page.section]]\n\
             [[settings-page.section.item]]\ntype = \"shortcut\"\nshortcut = \"open-history\"\n\
             label = \"History window\"\ndescription = \"Opens the history from anywhere.\""
    ));
    let Item::Shortcut {
        label, description, ..
    } = &page.sections[0].items[0]
    else {
        panic!("shortcut");
    };
    assert_eq!(label, "History window");
    assert_eq!(
        description.as_deref(),
        Some("Opens the history from anywhere.")
    );
}

#[test]
fn unknown_shortcut_id_is_rejected() {
    let error = rejection(&format!(
        "{SHORTCUTS}[[settings-page.section]]\ntitle = \"Keys\"\n\
             [[settings-page.section.item]]\ntype = \"shortcut\"\nshortcut = \"open-clipboard\""
    ));
    assert_eq!(
        error,
        "invalid settings page: section 1 \"Keys\", item 1 (shortcut \"open-clipboard\"): \
             shortcut \"open-clipboard\" is not declared in [shortcuts]"
    );
}

#[test]
fn shortcut_item_takes_no_key_and_no_condition() {
    let error = rejection(&format!(
        "{SHORTCUTS}[settings]\nflag = true\n[[settings-page.section]]\n\
             [[settings-page.section.item]]\ntype = \"shortcut\"\nshortcut = \"open-history\"\n\
             enabled-when = {{ key = \"flag\", is = true }}"
    ));
    assert!(error.contains("unknown field `enabled-when`"), "{error}");
}

// =====================================================
// enabled-when
// =====================================================

const TOGGLE: &str = "type = \"toggle\"\nkey = \"b\"\nlabel = \"B\"\n";
const SETTINGS: &str = "a = true\nb = false\nmode = \"full\"";

fn conditions_of(enabled_when: &str) -> Vec<crate::page::Condition> {
    only_item(SETTINGS, &format!("{TOGGLE}enabled-when = {enabled_when}"))
        .enabled_when()
        .to_vec()
}

#[test]
fn enabled_when_takes_one_table_or_an_array() {
    let one = conditions_of("{ key = \"a\", is = true }");
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].test, Test::Is(json!(true)));

    let two = conditions_of("[{ key = \"a\", is = true }, { key = \"mode\", is-not = \"off\" }]");
    assert_eq!(two.len(), 2);
    assert_eq!(two[1].key, "mode");
    assert_eq!(two[1].test, Test::IsNot(json!("off")));
}

fn condition_rejection(enabled_when: &str) -> String {
    item_rejection(SETTINGS, &format!("{TOGGLE}enabled-when = {enabled_when}"))
}

#[test]
fn enabled_when_needs_exactly_one_test() {
    for both_or_none in [
        "{ key = \"a\", is = true, is-not = false }",
        "{ key = \"a\" }",
    ] {
        assert_eq!(
            condition_rejection(both_or_none),
            "invalid settings page: section 1 \"Main\", item 1 (toggle): \
                 enabled-when on \"a\" needs exactly one of is and is-not",
            "{both_or_none}"
        );
    }
}

#[test]
fn enabled_when_shape_errors() {
    assert!(condition_rejection("[]").ends_with("enabled-when must list at least one condition"));
    assert!(
        condition_rejection("\"a\"")
            .ends_with("enabled-when must be a table or an array of tables, found string")
    );
    assert!(
        condition_rejection("[\"a\"]")
            .ends_with("enabled-when entries must be tables, found string")
    );
    assert!(
        condition_rejection("{ key = \"a\", is = [true] }")
            .ends_with("enabled-when is on \"a\" must be a boolean, number or string, found array")
    );
    assert!(
        condition_rejection("{ key = \"a\", equals = true }")
            .contains("enabled-when: unknown field `equals`")
    );
}

#[test]
fn enabled_when_is_checked_against_settings() {
    assert!(
        condition_rejection("{ key = \"missing\", is = true }")
            .ends_with("enabled-when key \"missing\" is not declared in [settings]")
    );
    assert!(
        condition_rejection("{ key = \"mode\", is = 1 }")
            .ends_with("enabled-when is 1 is a number, but the default of \"mode\" is \"full\"")
    );
}

// =====================================================
// View items
// =====================================================

#[test]
fn a_view_item_reads_its_view_and_label() {
    assert_eq!(
        only_item("", "type = \"view\"\nview = \"history\""),
        Item::View {
            label: None,
            view: "history".into(),
        }
    );
    assert_eq!(
        only_item(
            "",
            "type = \"view\"\nview = \"history\"\nlabel = \"Recent entries\""
        ),
        Item::View {
            label: Some("Recent entries".into()),
            view: "history".into(),
        }
    );
}

#[test]
fn a_view_item_takes_no_other_field() {
    for extra in [
        "key = \"x\"",
        "enabled-when = { key = \"x\", is = true }",
        "id = \"x\"",
    ] {
        let error = item_rejection("", &format!("type = \"view\"\nview = \"history\"\n{extra}"));
        assert!(error.contains("unknown field"), "{extra}: {error}");
    }
}

#[test]
fn a_view_item_needs_its_view() {
    let error = item_rejection("", "type = \"view\"");
    assert!(error.contains("missing field `view`"), "{error}");
}

#[test]
fn a_view_name_outside_the_rule_is_rejected_by_the_manifest() {
    let error = item_rejection("", "type = \"view\"\nview = \"Recent_Entries\"");
    assert_eq!(
        error,
        "invalid settings page: section 1 \"Main\", item 1 (view \"Recent_Entries\"): view name \
         `Recent_Entries` is not valid: use lowercase letters, digits and hyphens between them"
    );
}

// =====================================================
// File items
// =====================================================

const DICTIONARY_FILE: &str = r#"
type = "file"
key = "data-file"
label = "Dictionary file"
description = "The word list of Ding, or its .gz archive."
button = "Choose File…"
extensions = ["txt", "gz"]
"#;

#[test]
fn a_file_item_parses_with_all_its_fields() {
    let page = page(&format!(
        "[settings]\ndata-file = \"\"\n[[settings-page.section]]\n[[settings-page.section.item]]\n{DICTIONARY_FILE}"
    ));

    assert_eq!(
        page.sections[0].items,
        [Item::File {
            key: "data-file".into(),
            label: "Dictionary file".into(),
            description: Some("The word list of Ding, or its .gz archive.".into()),
            button: Some("Choose File…".into()),
            extensions: vec!["txt".into(), "gz".into()],
        }]
    );
}

#[test]
fn a_file_item_needs_only_a_key_a_label_and_its_extensions() {
    let page = page(
        "[settings]\ndata-file = \"\"\n[[settings-page.section]]\n[[settings-page.section.item]]\n\
         type = \"file\"\nkey = \"data-file\"\nlabel = \"File\"\nextensions = [\"txt\"]",
    );

    assert_eq!(
        page.sections[0].items,
        [Item::File {
            key: "data-file".into(),
            label: "File".into(),
            description: None,
            button: None,
            extensions: vec!["txt".into()],
        }]
    );
}

#[test]
fn a_file_item_without_its_extensions_or_key_is_rejected() {
    let error = item_rejection(
        "data-file = \"\"",
        "type = \"file\"\nkey = \"data-file\"\nlabel = \"File\"",
    );
    assert!(error.contains("missing field `extensions`"), "{error}");

    let error = item_rejection(
        "data-file = \"\"",
        "type = \"file\"\nlabel = \"File\"\nextensions = [\"txt\"]",
    );
    assert!(error.contains("missing field `key`"), "{error}");
}

#[test]
fn a_file_item_takes_no_other_field() {
    for extra in [
        "enabled-when = { key = \"data-file\", is = \"\" }",
        "multiple = true",
        "drop = true",
    ] {
        let error = item_rejection(
            "data-file = \"\"",
            &format!(
                "type = \"file\"\nkey = \"data-file\"\nlabel = \"File\"\nextensions = [\"txt\"]\n{extra}"
            ),
        );
        assert!(error.contains("unknown field"), "{extra}: {error}");
    }
}

#[test]
fn the_manifest_names_the_item_and_the_rule_a_file_item_breaks() {
    let error = item_rejection(
        "data-file = \"words.txt\"",
        "type = \"file\"\nkey = \"data-file\"\nlabel = \"File\"\nextensions = [\"txt\"]",
    );
    assert_eq!(
        error,
        "invalid settings page: section 1 \"Main\", item 1 (file \"data-file\"): default \
         \"words.txt\" of key \"data-file\" must be an empty string, which stands for no file"
    );

    let error = item_rejection(
        "data-file = \"\"",
        "type = \"file\"\nkey = \"data-file\"\nlabel = \"File\"\nextensions = [\".txt\"]",
    );
    assert_eq!(
        error,
        "invalid settings page: section 1 \"Main\", item 1 (file \"data-file\"): extension \
         \".txt\" must be lowercase letters and digits without a dot"
    );
}
