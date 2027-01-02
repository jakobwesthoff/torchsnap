// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The full text of every `[settings-page]` validation error, as the
//! install review and the Gadgets page show it. Each test pins one
//! problem verbatim, from the manifest's TOML through to the text.

use torchsnap_gadget_manifest::Manifest;

use super::LoadFailure;
use torchsnap_gadget_services::gadget_source::test_helpers::minimal;

/// `[settings]` with one key of each default type.
const SETTINGS: &str = "[settings]\nflag = true\ndays = 30\nratio = 0.5\nname = \"\"\nmode = \"full\"\n\
                        tags = [\"a\"]\n[shortcuts.open]\nlabel = \"Open\"\ndefault = \"Cmd+O\"\n";

/// A manifest with one section "Main" holding the given items.
fn page(items: &str) -> String {
    format!("{SETTINGS}\n[[settings-page.section]]\ntitle = \"Main\"\n{items}")
}

/// One `[[settings-page.section.item]]` table.
fn item(body: &str) -> String {
    format!("[[settings-page.section.item]]\n{body}\n")
}

fn rejected(manifest: &str) -> String {
    let error: anyhow::Error = Manifest::parse(&minimal(manifest))
        .expect_err(manifest)
        .into();
    format!("{error:#}")
}

/// The text for a page of one item.
fn rejects_item(body: &str) -> String {
    rejected(&page(&item(body)))
}

fn reason(manifest: &str) -> String {
    let error: anyhow::Error = Manifest::parse(&minimal(manifest))
        .expect_err(manifest)
        .into();
    LoadFailure::new("test".into(), "/gadgets/test".into(), error).reason()
}

const AT: &str = "invalid settings page: section 1 \"Main\", item 1";

// =========================================================
// The document and its sections
// =========================================================

#[test]
fn a_field_the_page_does_not_define() {
    assert_eq!(
        rejected(&format!(
            "{SETTINGS}\n[[settings-page.section]]\ntitle = \"Main\"\nbogus = 1\n"
        )),
        "invalid settings page: unknown field `bogus`, expected `title` or `item`"
    );
}

#[test]
fn a_page_without_sections() {
    assert_eq!(
        rejected(&format!("{SETTINGS}\n[settings-page]\nsection = []\n")),
        "invalid settings page: the page has no sections"
    );
}

#[test]
fn a_section_without_items() {
    assert_eq!(
        rejected(&page("")),
        "invalid settings page: section 1 \"Main\": the section has no items"
    );
}

#[test]
fn an_untitled_section_without_items() {
    assert_eq!(
        rejected(&format!(
            "{SETTINGS}\n[[settings-page.section]]\n[[settings-page.section.item]]\ntype = \"note\"\ntext = \"x\"\n\
             [[settings-page.section]]\n"
        )),
        "invalid settings page: section 2: the section has no items"
    );
}

#[test]
fn a_blank_section_title() {
    assert_eq!(
        rejected(&format!(
            "{SETTINGS}\n[[settings-page.section]]\ntitle = \" \"\n{}",
            item("type = \"toggle\"\nkey = \"flag\"\nlabel = \"Flag\"")
        )),
        "invalid settings page: section 1 \" \": title must not be empty"
    );
}

// =========================================================
// Reading an item
// =========================================================

#[test]
fn an_item_type_that_is_not_a_string() {
    assert_eq!(
        rejects_item("type = 1"),
        format!("{AT}: type must be a string, found integer")
    );
}

#[test]
fn an_item_without_a_type() {
    assert_eq!(
        rejects_item("key = \"flag\""),
        format!("{AT}: the item has no type")
    );
}

#[test]
fn an_unknown_item_type() {
    assert_eq!(
        rejects_item("type = \"chart\""),
        format!("{AT}: unknown item type \"chart\"")
    );
}

#[test]
fn a_missing_field_of_an_item() {
    assert_eq!(
        rejects_item("type = \"toggle\"\nkey = \"flag\""),
        format!("{AT} (toggle): missing field `label`")
    );
}

#[test]
fn a_field_an_item_does_not_have() {
    assert_eq!(
        rejects_item("type = \"toggle\"\nkey = \"flag\"\nlabel = \"Flag\"\nextra = 1"),
        format!(
            "{AT} (toggle): unknown field `extra`, expected one of `key`, `label`, `description`, `enabled-when`"
        )
    );
}

#[test]
fn a_shortcut_item_naming_an_undeclared_shortcut() {
    assert_eq!(
        rejects_item("type = \"shortcut\"\nshortcut = \"close\""),
        format!("{AT} (shortcut \"close\"): shortcut \"close\" is not declared in [shortcuts]")
    );
}

// =========================================================
// enabled-when
// =========================================================

fn toggle_when(enabled_when: &str) -> String {
    rejects_item(&format!(
        "type = \"toggle\"\nkey = \"flag\"\nlabel = \"Flag\"\nenabled-when = {enabled_when}"
    ))
}

#[test]
fn an_empty_list_of_conditions() {
    assert_eq!(
        toggle_when("[]"),
        format!("{AT} (toggle): enabled-when must list at least one condition")
    );
}

#[test]
fn a_condition_list_entry_that_is_not_a_table() {
    assert_eq!(
        toggle_when("[1]"),
        format!("{AT} (toggle): enabled-when entries must be tables, found integer")
    );
}

#[test]
fn conditions_that_are_neither_a_table_nor_an_array() {
    assert_eq!(
        toggle_when("\"x\""),
        format!("{AT} (toggle): enabled-when must be a table or an array of tables, found string")
    );
}

#[test]
fn a_condition_with_an_unknown_field() {
    assert_eq!(
        toggle_when("{ key = \"flag\", is = true, extra = 1 }"),
        format!(
            "{AT} (toggle): enabled-when: unknown field `extra`, expected one of `key`, `is`, \
             `is-not`"
        )
    );
}

#[test]
fn a_condition_with_neither_test() {
    assert_eq!(
        toggle_when("{ key = \"flag\" }"),
        format!("{AT} (toggle): enabled-when on \"flag\" needs exactly one of is and is-not")
    );
}

#[test]
fn a_condition_with_both_tests() {
    assert_eq!(
        toggle_when("{ key = \"flag\", is = true, is-not = false }"),
        format!("{AT} (toggle): enabled-when on \"flag\" needs exactly one of is and is-not")
    );
}

#[test]
fn a_condition_value_that_is_not_a_scalar() {
    assert_eq!(
        toggle_when("{ key = \"flag\", is = [1] }"),
        format!(
            "{AT} (toggle): enabled-when is on \"flag\" must be a boolean, number or string, \
             found array"
        )
    );
}

#[test]
fn a_condition_value_that_is_a_table() {
    assert_eq!(
        toggle_when("{ key = \"flag\", is-not = { a = 1 } }"),
        format!(
            "{AT} (toggle): enabled-when is-not on \"flag\" must be a boolean, number or \
             string, found table"
        )
    );
}

#[test]
fn a_condition_on_an_undeclared_key() {
    assert_eq!(
        toggle_when("{ key = \"nope\", is = true }"),
        format!("{AT} (toggle \"flag\"): enabled-when key \"nope\" is not declared in [settings]")
    );
}

#[test]
fn a_condition_whose_value_has_another_type_than_the_default() {
    assert_eq!(
        toggle_when("{ key = \"flag\", is = 1 }"),
        format!(
            "{AT} (toggle \"flag\"): enabled-when is 1 is a number, but the default of \"flag\" \
             is true"
        )
    );
}

// =========================================================
// Keys and defaults
// =========================================================

fn toggle(key: &str) -> String {
    rejects_item(&format!(
        "type = \"toggle\"\nkey = \"{key}\"\nlabel = \"L\""
    ))
}

#[test]
fn a_key_that_is_not_declared() {
    assert_eq!(
        toggle("missing"),
        format!("{AT} (toggle \"missing\"): key \"missing\" is not declared in [settings]")
    );
}

#[test]
fn a_toggle_on_a_key_that_is_not_a_boolean() {
    assert_eq!(
        toggle("days"),
        format!("{AT} (toggle \"days\"): default 30 of key \"days\" must be a boolean")
    );
}

#[test]
fn a_text_item_on_a_key_that_is_not_a_string() {
    assert_eq!(
        rejects_item("type = \"text\"\nkey = \"flag\"\nlabel = \"L\""),
        format!("{AT} (text \"flag\"): default true of key \"flag\" must be a string")
    );
}

#[test]
fn a_slider_on_a_key_that_is_not_a_number() {
    assert_eq!(
        rejects_item("type = \"slider\"\nkey = \"name\"\nlabel = \"L\"\nmin = 1\nmax = 5"),
        format!("{AT} (slider \"name\"): default \"\" of key \"name\" must be a number")
    );
}

#[test]
fn a_key_used_by_two_items() {
    assert_eq!(
        rejected(&page(&format!(
            "{}{}",
            item("type = \"toggle\"\nkey = \"flag\"\nlabel = \"L\""),
            item("type = \"toggle\"\nkey = \"flag\"\nlabel = \"M\"")
        ))),
        "invalid settings page: section 1 \"Main\", item 2 (toggle \"flag\"): key \"flag\" is \
         already used by section 1 \"Main\", item 1 (toggle \"flag\")"
    );
}

#[test]
fn a_blank_label() {
    assert_eq!(
        rejects_item("type = \"toggle\"\nkey = \"flag\"\nlabel = \" \""),
        format!("{AT} (toggle \"flag\"): label must not be empty")
    );
}

#[test]
fn a_blank_description() {
    assert_eq!(
        rejects_item("type = \"toggle\"\nkey = \"flag\"\nlabel = \"L\"\ndescription = \"\""),
        format!("{AT} (toggle \"flag\"): description must not be empty")
    );
}

#[test]
fn a_blank_placeholder() {
    assert_eq!(
        rejects_item("type = \"text\"\nkey = \"name\"\nlabel = \"L\"\nplaceholder = \"\""),
        format!("{AT} (text \"name\"): placeholder must not be empty")
    );
}

// =========================================================
// Numbers
// =========================================================

fn slider(extra: &str) -> String {
    rejects_item(&format!(
        "type = \"slider\"\nkey = \"days\"\nlabel = \"L\"\nmin = 1\nmax = 365\n{extra}"
    ))
}

fn number(key: &str, extra: &str) -> String {
    rejects_item(&format!(
        "type = \"number\"\nkey = \"{key}\"\nlabel = \"L\"\n{extra}"
    ))
}

#[test]
fn a_slider_bound_that_is_not_finite() {
    assert_eq!(
        rejects_item("type = \"slider\"\nkey = \"days\"\nlabel = \"L\"\nmin = 1\nmax = inf"),
        format!("{AT} (slider \"days\"): max must be a finite number")
    );
}

#[test]
fn an_integer_slider_with_a_fractional_step() {
    assert_eq!(
        slider("step = 0.5"),
        format!(
            "{AT} (slider \"days\"): step 0.5 must be a whole number, since the default is an \
             integer"
        )
    );
}

#[test]
fn a_slider_whose_min_is_not_below_max() {
    assert_eq!(
        rejects_item("type = \"slider\"\nkey = \"days\"\nlabel = \"L\"\nmin = 5\nmax = 5"),
        format!("{AT} (slider \"days\"): min 5 must be less than max 5")
    );
}

#[test]
fn a_slider_step_that_is_not_positive() {
    assert_eq!(
        slider("step = 0"),
        format!("{AT} (slider \"days\"): step 0 must be greater than 0")
    );
}

#[test]
fn a_default_outside_the_slider_range() {
    assert_eq!(
        rejects_item("type = \"slider\"\nkey = \"days\"\nlabel = \"L\"\nmin = 31\nmax = 365"),
        format!("{AT} (slider \"days\"): default 30 is outside min 31 and max 365")
    );
}

#[test]
fn a_fractional_bound_on_an_integer_number() {
    assert_eq!(
        number("days", "min = 0.5"),
        format!(
            "{AT} (number \"days\"): min 0.5 must be a whole number, since the default is an integer"
        )
    );
}

#[test]
fn a_number_min_above_its_max() {
    assert_eq!(
        number("ratio", "min = 2\nmax = 1"),
        format!("{AT} (number \"ratio\"): min 2 must not be greater than max 1")
    );
}

#[test]
fn a_number_default_below_its_min() {
    assert_eq!(
        number("ratio", "min = 1"),
        format!("{AT} (number \"ratio\"): default 0.5 is outside min 1 and max none")
    );
}

#[test]
fn a_number_default_above_its_max() {
    assert_eq!(
        number("ratio", "max = 0.25"),
        format!("{AT} (number \"ratio\"): default 0.5 is outside min none and max 0.25")
    );
}

#[test]
fn a_format_unit_that_is_blank() {
    assert_eq!(
        slider("format = { unit = \" \" }"),
        format!("{AT} (slider \"days\"): format.unit must not be empty")
    );
}

#[test]
fn a_format_plural_that_is_blank() {
    assert_eq!(
        slider("format = { plural = \"\" }"),
        format!("{AT} (slider \"days\"): format.plural must not be empty")
    );
}

#[test]
fn a_format_label_key_that_is_not_a_number() {
    assert_eq!(
        slider("format = { labels = { year = \"1 year\" } }"),
        format!("{AT} (slider \"days\"): format.labels key \"year\" is not a number")
    );
}

#[test]
fn a_format_label_key_outside_the_range() {
    assert_eq!(
        slider("format = { labels = { \"400\" = \"too long\" } }"),
        format!("{AT} (slider \"days\"): format.labels key \"400\" is outside min 1 and max 365")
    );
}

#[test]
fn a_format_label_text_that_is_blank() {
    assert_eq!(
        slider("format = { labels = { \"365\" = \" \" } }"),
        format!("{AT} (slider \"days\"): format.labels \"365\" must not be empty")
    );
}

// =========================================================
// Choices
// =========================================================

fn choice(options: &str) -> String {
    rejects_item(&format!(
        "type = \"choice\"\nkey = \"mode\"\nlabel = \"L\"\noptions = [{options}]"
    ))
}

#[test]
fn a_choice_with_one_option() {
    assert_eq!(
        choice("{ value = \"full\", label = \"Full\" }"),
        format!("{AT} (choice \"mode\"): a choice needs at least two options, found 1")
    );
}

#[test]
fn a_choice_option_with_an_empty_value() {
    assert_eq!(
        choice("{ value = \"full\", label = \"Full\" }, { value = \"\", label = \"None\" }"),
        format!("{AT} (choice \"mode\"): option value must not be empty")
    );
}

#[test]
fn a_choice_option_with_a_blank_label() {
    assert_eq!(
        choice("{ value = \"full\", label = \"Full\" }, { value = \"off\", label = \" \" }"),
        format!("{AT} (choice \"mode\"): option label must not be empty")
    );
}

#[test]
fn a_choice_with_a_repeated_option_value() {
    assert_eq!(
        choice(
            "{ value = \"full\", label = \"A\" }, { value = \"off\", label = \"B\" }, \
             { value = \"full\", label = \"C\" }"
        ),
        format!("{AT} (choice \"mode\"): option value \"full\" appears twice")
    );
}

#[test]
fn a_choice_default_that_is_not_an_option() {
    assert_eq!(
        choice("{ value = \"off\", label = \"A\" }, { value = \"on\", label = \"B\" }"),
        format!(
            "{AT} (choice \"mode\"): default \"full\" of key \"mode\" is not one of the option \
             values"
        )
    );
}

#[test]
fn a_choice_on_a_key_that_is_not_a_string() {
    assert_eq!(
        rejects_item(
            "type = \"choice\"\nkey = \"days\"\nlabel = \"L\"\noptions = \
             [{ value = \"a\", label = \"A\" }, { value = \"b\", label = \"B\" }]"
        ),
        format!("{AT} (choice \"days\"): default 30 of key \"days\" must be a string")
    );
}

// =========================================================
// Shortcuts, ids and links
// =========================================================

#[test]
fn a_blank_shortcut_label() {
    assert_eq!(
        rejected(&format!(
            "{SETTINGS}\n[[settings-page.section]]\n{}",
            item("type = \"shortcut\"\nshortcut = \"open\"\nlabel = \"\"")
        )),
        "invalid settings page: section 1, item 1 (shortcut \"open\"): label must not be empty"
    );
}

#[test]
fn a_stats_id_outside_the_id_rule() {
    assert_eq!(
        rejects_item("type = \"stats\"\nid = \"History\""),
        format!(
            "{AT} (stats \"History\"): settings item id `History` is not valid: use lowercase \
             letters, digits and hyphens between them"
        )
    );
}

#[test]
fn a_stats_id_with_an_underscore() {
    assert_eq!(
        rejects_item("type = \"stats\"\nid = \"settings_stats\""),
        format!(
            "{AT} (stats \"settings_stats\"): settings item id `settings_stats` is not valid: \
             use lowercase letters, digits and hyphens between them"
        )
    );
}

#[test]
fn a_blank_stats_id() {
    assert_eq!(
        rejects_item("type = \"stats\"\nid = \" \""),
        format!("{AT} (stats \" \"): id must not be empty")
    );
}

#[test]
fn a_blank_stats_label() {
    assert_eq!(
        rejects_item("type = \"stats\"\nlabel = \" \"\nid = \"x\""),
        format!("{AT} (stats \"x\"): label must not be empty")
    );
}

#[test]
fn a_blank_action_button() {
    assert_eq!(
        rejects_item("type = \"action\"\nlabel = \"L\"\nid = \"x\"\nbutton = \"\""),
        format!("{AT} (action \"x\"): button must not be empty")
    );
}

#[test]
fn a_blank_action_confirmation() {
    assert_eq!(
        rejects_item("type = \"action\"\nlabel = \"L\"\nid = \"x\"\nconfirm = \" \""),
        format!("{AT} (action \"x\"): confirm must not be empty")
    );
}

#[test]
fn a_blank_note_text() {
    assert_eq!(
        rejects_item("type = \"note\"\ntext = \" \""),
        format!("{AT} (note): text must not be empty")
    );
}

#[test]
fn a_blank_note_link_label() {
    assert_eq!(
        rejects_item(
            "type = \"note\"\ntext = \"t\"\nlink = { label = \"\", url = \"https://x.dev\" }"
        ),
        format!("{AT} (note): link label must not be empty")
    );
}

#[test]
fn a_note_link_that_is_not_a_web_url() {
    assert_eq!(
        rejects_item(
            "type = \"note\"\ntext = \"t\"\nlink = { label = \"L\", url = \"file:///x\" }"
        ),
        format!("{AT} (note): link url \"file:///x\" must be an http or https URL")
    );
}

#[test]
fn a_note_link_that_could_pass_for_another_address() {
    assert_eq!(
        rejects_item(
            "type = \"note\"\ntext = \"t\"\nlink = { label = \"L\", url = \"https://a.dev@b.dev\" }"
        ),
        format!(
            "{AT} (note): link url \"https://a.dev@b.dev\" could pass for another address or is \
             malformed: leave out a user name, write an IP address as four decimal numbers and a \
             host outside ASCII as punycode"
        )
    );
}

// =========================================================
// What the Gadgets page shows
// =========================================================

#[test]
fn the_gadgets_page_shows_the_located_problem() {
    assert_eq!(
        reason(&page(&item("type = \"chart\""))),
        format!("{AT}: unknown item type \"chart\"")
    );
}

// =========================================================
// What the error carries
// =========================================================

mod typed {
    use super::*;
    use torchsnap_base::error::find_source;
    use torchsnap_base::settings::page::{
        CallProblem, Field, PageLocation, PageProblem, SettingsPageError,
    };
    use torchsnap_gadget_manifest::ManifestError;

    fn page_error(manifest: &str) -> SettingsPageError {
        let error: anyhow::Error = Manifest::parse(&minimal(manifest))
            .expect_err(manifest)
            .into();
        match find_source::<ManifestError>(&*error) {
            Some(ManifestError::InvalidSettingsPage { source }) => source.clone(),
            other => panic!("expected a settings page error, found {other:?}"),
        }
    }

    #[test]
    fn a_problem_carries_its_place_and_its_values() {
        let error = page_error(&page(&item(
            "type = \"slider\"\nkey = \"days\"\nlabel = \"L\"\nmin = 31\nmax = 365",
        )));

        assert_eq!(
            *error.at(),
            PageLocation::item(0, Some("Main"), 0, Some("slider"), Some("days"))
        );
        assert_eq!(
            *error.problem(),
            PageProblem::DefaultOutsideBounds {
                default: 30.0,
                min: Some(31.0),
                max: Some(365.0)
            }
        );
    }

    #[test]
    fn a_blank_field_names_the_field() {
        let error = page_error(&page(&item("type = \"note\"\ntext = \" \"")));

        assert_eq!(*error.problem(), PageProblem::Empty { field: Field::Text });
    }

    #[test]
    fn a_duplicate_key_points_at_the_first_use() {
        let error = page_error(&page(&format!(
            "{}{}",
            item("type = \"toggle\"\nkey = \"flag\"\nlabel = \"L\""),
            item("type = \"toggle\"\nkey = \"flag\"\nlabel = \"M\"")
        )));

        let PageProblem::DuplicateKey { first, .. } = error.problem() else {
            panic!("expected a duplicate key, found {:?}", error.problem());
        };
        assert!(matches!(**first, PageLocation::Item { item: 0, .. }));
    }

    #[test]
    fn a_rejected_message_name_is_a_call_problem() {
        let error = page_error(&page(&item("type = \"stats\"\nid = \"History\"")));

        assert_eq!(
            *error.problem(),
            PageProblem::Call(CallProblem::InvalidId {
                name: "History".into()
            })
        );
    }

    #[test]
    fn the_page_error_sits_under_the_wrapper_that_words_the_manifest() {
        let error = Manifest::parse(&minimal(&page(&item("type = \"chart\"")))).unwrap_err();

        assert!(matches!(error, ManifestError::InvalidSettingsPage { .. }));
        assert_eq!(error.to_string(), "invalid settings page");
    }
}
