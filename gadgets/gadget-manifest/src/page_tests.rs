// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use serde_json::json;

/// A gadget with one key of each default type and one shortcut.
fn namespace() -> GadgetNamespace {
    let defaults = [
        ("history_enabled", json!(true)),
        ("retention_days", json!(30)),
        ("ratio", json!(0.5)),
        ("apiKey", json!("")),
        ("mode", json!("full")),
        ("tags", json!(["a"])),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
    .collect();
    GadgetNamespace::new(defaults, ["open-history".to_string()])
}

fn page_of(items: Vec<Item>) -> SettingsPage {
    SettingsPage {
        sections: vec![Section {
            title: Some("Main".into()),
            items,
        }],
    }
}

/// The validation message for a page whose only item is `item`.
fn problem(item: Item) -> String {
    page_of(vec![item])
        .validate(&namespace())
        .expect_err("the item breaks a rule")
        .to_string()
}

/// Change one item before validating it; item variants have no
/// struct of their own for struct update syntax.
fn edited(mut item: Item, edit: impl FnOnce(&mut Item)) -> Item {
    edit(&mut item);
    item
}

fn toggle(key: &str) -> Item {
    Item::Toggle {
        key: key.into(),
        label: "Keep a history".into(),
        description: None,
        enabled_when: vec![],
    }
}

fn slider() -> Item {
    Item::Slider {
        key: "retention_days".into(),
        label: "Keep entries for".into(),
        description: None,
        min: 1.0,
        max: 365.0,
        step: 1.0,
        integer: true,
        format: ValueFormat::default(),
        enabled_when: vec![],
    }
}

fn number(min: Option<f64>, max: Option<f64>) -> Item {
    Item::Number {
        key: "ratio".into(),
        label: "Ratio".into(),
        description: None,
        min,
        max,
        integer: false,
        enabled_when: vec![],
    }
}

fn text() -> Item {
    Item::Text {
        key: "apiKey".into(),
        label: "API key".into(),
        description: Some("Stored in the settings file.".into()),
        placeholder: Some("sk-...".into()),
        secret: true,
        enabled_when: vec![],
    }
}

fn choice(options: &[&str]) -> Item {
    Item::Choice {
        key: "mode".into(),
        label: "Mascot".into(),
        description: None,
        options: options
            .iter()
            .map(|value| ChoiceOption {
                value: value.to_string(),
                label: value.to_uppercase(),
            })
            .collect(),
        enabled_when: vec![],
    }
}

fn shortcut(key: &str) -> Item {
    Item::Shortcut {
        key: key.into(),
        label: "Open History".into(),
        description: None,
    }
}

fn stats(source: &str) -> Item {
    Item::Stats {
        label: None,
        source: source.into(),
        refresh: false,
    }
}

fn action(name: &str) -> Item {
    Item::Action {
        label: "Clear history".into(),
        description: None,
        action: name.into(),
        style: ActionStyle::Destructive,
        button: None,
        confirm: Some("Clear the whole history?".into()),
        enabled_when: vec![],
    }
}

fn note(url: &str) -> Item {
    Item::Note {
        text: "Bang data from DuckDuckGo.".into(),
        link: Some(Link {
            label: "DuckDuckGo".into(),
            url: url.into(),
        }),
    }
}

fn is(key: &str, value: Value) -> Condition {
    Condition {
        key: key.into(),
        test: Test::Is(value),
    }
}

fn toggle_when(conditions: Vec<Condition>) -> Item {
    edited(toggle("history_enabled"), |item| {
        if let Item::Toggle { enabled_when, .. } = item {
            *enabled_when = conditions;
        }
    })
}

// =====================================================
// A page that uses every item type passes
// =====================================================

#[test]
fn page_with_every_item_type_passes() {
    let page = SettingsPage {
        sections: vec![
            Section {
                title: Some("History".into()),
                items: vec![
                    toggle("history_enabled"),
                    slider(),
                    number(Some(0.0), Some(1.0)),
                    edited(text(), |item| {
                        if let Item::Text { enabled_when, .. } = item {
                            *enabled_when = vec![is("history_enabled", json!(true))];
                        }
                    }),
                    choice(&["off", "full", "sidekick"]),
                ],
            },
            Section {
                title: None,
                items: vec![
                    shortcut("shortcut.open-history"),
                    stats("stats"),
                    action("clear-history"),
                    note("https://duckduckgo.com/bangs"),
                ],
            },
        ],
    };
    page.validate(&namespace()).expect("page is valid");
}

// =====================================================
// Page and section structure
// =====================================================

#[test]
fn page_without_sections_is_rejected() {
    let error = SettingsPage { sections: vec![] }
        .validate(&namespace())
        .expect_err("no sections")
        .to_string();
    assert_eq!(error, "the page has no sections");
}

#[test]
fn section_without_items_is_rejected() {
    let page = SettingsPage {
        sections: vec![
            Section {
                title: None,
                items: vec![toggle("history_enabled")],
            },
            Section {
                title: None,
                items: vec![],
            },
        ],
    };
    let error = page
        .validate(&namespace())
        .expect_err("empty section")
        .to_string();
    assert_eq!(error, "section 2: the section has no items");
}

#[test]
fn blank_section_title_is_rejected() {
    let page = SettingsPage {
        sections: vec![Section {
            title: Some("  ".into()),
            items: vec![toggle("history_enabled")],
        }],
    };
    let error = page
        .validate(&namespace())
        .expect_err("blank title")
        .to_string();
    assert_eq!(error, "section 1 \"  \": title must not be empty");
}

// =====================================================
// Keys
// =====================================================

#[test]
fn undeclared_key_is_rejected_with_section_and_item() {
    assert_eq!(
        problem(toggle("missing")),
        "section 1 \"Main\", item 1 (toggle \"missing\"): \
             key \"missing\" is not declared in [settings]"
    );
}

#[test]
fn key_used_by_two_items_names_both() {
    let page = SettingsPage {
        sections: vec![
            Section {
                title: Some("A".into()),
                items: vec![toggle("history_enabled")],
            },
            Section {
                title: Some("B".into()),
                items: vec![stats("stats"), toggle("history_enabled")],
            },
        ],
    };
    let error = page
        .validate(&namespace())
        .expect_err("duplicate key")
        .to_string();
    assert_eq!(
        error,
        "section 2 \"B\", item 2 (toggle \"history_enabled\"): key \"history_enabled\" \
             is already used by section 1 \"A\", item 1 (toggle \"history_enabled\")"
    );
}

#[test]
fn shortcut_used_twice_is_rejected() {
    let item = shortcut("shortcut.open-history");
    let error = page_of(vec![item.clone(), item])
        .validate(&namespace())
        .expect_err("duplicate shortcut")
        .to_string();
    assert!(
        error.starts_with("section 1 \"Main\", item 2 (shortcut \"open-history\")"),
        "{error}"
    );
    assert!(error.contains("already used by"), "{error}");
}

// =====================================================
// Defaults fit the item type
// =====================================================

#[test]
fn toggle_needs_a_boolean_default() {
    assert_eq!(
        problem(toggle("retention_days")),
        "section 1 \"Main\", item 1 (toggle \"retention_days\"): \
             default 30 of key \"retention_days\" must be a boolean"
    );
}

#[test]
fn slider_and_number_need_a_number_default() {
    let item = edited(slider(), |item| {
        if let Item::Slider { key, .. } = item {
            *key = "apiKey".into();
        }
    });
    assert!(
        problem(item).ends_with("default \"\" of key \"apiKey\" must be a number"),
        "slider"
    );
    let item = edited(number(None, None), |item| {
        if let Item::Number { key, .. } = item {
            *key = "tags".into();
        }
    });
    assert!(
        problem(item).ends_with("default [\"a\"] of key \"tags\" must be a number"),
        "number"
    );
}

#[test]
fn integer_flag_must_match_the_default() {
    let float_default = edited(slider(), |item| {
        if let Item::Slider { key, min, max, .. } = item {
            *key = "ratio".into();
            *min = 0.0;
            *max = 1.0;
        }
    });
    let error = problem(float_default);
    assert!(
        error.ends_with("must be an integer, since the item stores integers"),
        "{error}"
    );

    let integer_default = edited(number(None, None), |item| {
        if let Item::Number { key, .. } = item {
            *key = "retention_days".into();
        }
    });
    let error = problem(integer_default);
    assert!(
        error.ends_with("is an integer, but the item stores floats"),
        "{error}"
    );
}

#[test]
fn the_integer_flag_messages_in_full() {
    let float_default = edited(slider(), |item| {
        if let Item::Slider { key, min, max, .. } = item {
            *key = "ratio".into();
            *min = 0.0;
            *max = 1.0;
        }
    });
    assert_eq!(
        problem(float_default),
        "section 1 \"Main\", item 1 (slider \"ratio\"): default 0.5 of key \"ratio\" must \
             be an integer, since the item stores integers"
    );

    let integer_default = edited(number(None, None), |item| {
        if let Item::Number { key, .. } = item {
            *key = "retention_days".into();
        }
    });
    assert_eq!(
        problem(integer_default),
        "section 1 \"Main\", item 1 (number \"retention_days\"): default 30 of key \
             \"retention_days\" is an integer, but the item stores floats"
    );
}

#[test]
fn text_needs_a_string_default() {
    let item = edited(text(), |item| {
        if let Item::Text { key, .. } = item {
            *key = "history_enabled".into();
        }
    });
    assert!(problem(item).ends_with("default true of key \"history_enabled\" must be a string"));
}

#[test]
fn choice_needs_a_string_default_among_the_options() {
    let error = problem(choice(&["off", "sidekick"]));
    assert!(
        error.ends_with("default \"full\" of key \"mode\" is not one of the option values"),
        "{error}"
    );

    let item = edited(choice(&["off", "full"]), |item| {
        if let Item::Choice { key, .. } = item {
            *key = "retention_days".into();
        }
    });
    assert!(problem(item).ends_with("default 30 of key \"retention_days\" must be a string"));
}

// =====================================================
// Slider and number bounds
// =====================================================

#[test]
fn slider_min_must_be_below_max() {
    let item = edited(slider(), |item| {
        if let Item::Slider { min, max, .. } = item {
            *min = 30.0;
            *max = 30.0;
        }
    });
    assert_eq!(
        problem(item),
        "section 1 \"Main\", item 1 (slider \"retention_days\"): \
             min 30 must be less than max 30"
    );
}

#[test]
fn slider_step_must_be_positive() {
    for bad in [0.0, -1.0] {
        let item = edited(slider(), |item| {
            if let Item::Slider { step, .. } = item {
                *step = bad;
            }
        });
        assert!(
            problem(item).contains("must be greater than 0"),
            "step {bad}"
        );
    }
}

#[test]
fn slider_default_must_lie_in_range() {
    let item = edited(slider(), |item| {
        if let Item::Slider { min, .. } = item {
            *min = 31.0;
        }
    });
    assert!(problem(item).ends_with("default 30 is outside min 31 and max 365"));
}

#[test]
fn slider_bounds_must_be_finite() {
    let item = edited(slider(), |item| {
        if let Item::Slider { max, integer, .. } = item {
            *max = f64::INFINITY;
            *integer = true;
        }
    });
    assert!(problem(item).ends_with("max must be a finite number"));
}

#[test]
fn integer_slider_needs_whole_bounds_and_step() {
    let item = edited(slider(), |item| {
        if let Item::Slider { step, .. } = item {
            *step = 0.5;
        }
    });
    assert!(
        problem(item).ends_with("step 0.5 must be a whole number, since the default is an integer")
    );
}

#[test]
fn float_slider_accepts_fractional_bounds() {
    let item = Item::Slider {
        key: "ratio".into(),
        label: "Ratio".into(),
        description: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        integer: false,
        format: ValueFormat::default(),
        enabled_when: vec![],
    };
    page_of(vec![item])
        .validate(&namespace())
        .expect("fractional step is fine for a float key");
}

#[test]
fn format_label_keys_must_be_numbers_in_range() {
    let with_labels = |labels: &[(&str, &str)]| {
        edited(slider(), |item| {
            if let Item::Slider { format, .. } = item {
                format.labels = labels
                    .iter()
                    .map(|(number, text)| (number.to_string(), text.to_string()))
                    .collect();
            }
        })
    };

    page_of(vec![with_labels(&[("365", "1 year")])])
        .validate(&namespace())
        .expect("label inside the range");
    assert!(
        problem(with_labels(&[("year", "1 year")]))
            .ends_with("format.labels key \"year\" is not a number")
    );
    assert!(
        problem(with_labels(&[("400", "too long")]))
            .ends_with("format.labels key \"400\" is outside min 1 and max 365")
    );
    assert!(
        problem(with_labels(&[("365", " ")])).ends_with("format.labels \"365\" must not be empty")
    );
}

#[test]
fn number_min_must_not_exceed_max() {
    assert!(
        problem(number(Some(2.0), Some(1.0))).ends_with("min 2 must not be greater than max 1")
    );
}

#[test]
fn number_default_must_respect_its_bounds() {
    assert!(
        problem(number(Some(1.0), None)).ends_with("default 0.5 is outside min 1 and max none")
    );
    assert!(
        problem(number(None, Some(0.25))).ends_with("default 0.5 is outside min none and max 0.25")
    );
    page_of(vec![number(None, None)])
        .validate(&namespace())
        .expect("a number item needs no bounds");
}

#[test]
fn integer_number_needs_whole_bounds() {
    let item = Item::Number {
        key: "retention_days".into(),
        label: "Days".into(),
        description: None,
        min: Some(0.5),
        max: None,
        integer: true,
        enabled_when: vec![],
    };
    assert!(
        problem(item).ends_with("min 0.5 must be a whole number, since the default is an integer")
    );
}

// =====================================================
// Choice options
// =====================================================

#[test]
fn choice_needs_two_options() {
    assert!(problem(choice(&["full"])).ends_with("a choice needs at least two options, found 1"));
}

#[test]
fn choice_option_values_are_unique() {
    assert!(
        problem(choice(&["full", "off", "full"])).ends_with("option value \"full\" appears twice")
    );
}

#[test]
fn choice_option_texts_are_not_empty() {
    assert!(problem(choice(&["full", ""])).ends_with("option value must not be empty"));
    let item = edited(choice(&["full", "off"]), |item| {
        if let Item::Choice { options, .. } = item {
            options[1].label = String::new();
        }
    });
    assert!(problem(item).ends_with("option label must not be empty"));
}

// =====================================================
// Shortcuts
// =====================================================

#[test]
fn shortcut_must_be_declared() {
    assert_eq!(
        problem(shortcut("shortcut.toggle-mode")),
        "section 1 \"Main\", item 1 (shortcut \"toggle-mode\"): \
             key \"shortcut.toggle-mode\" does not name a shortcut declared in [shortcuts]"
    );
}

#[test]
fn shortcut_key_needs_the_shortcut_prefix() {
    assert!(problem(shortcut("open-history")).contains("does not name a shortcut"));
}

// =====================================================
// Stats and actions
// =====================================================

#[test]
fn gadget_item_ids_follow_the_id_rule() {
    for name in ["Stats", "settings_stats", "-x", "a b"] {
        let text = format!(
            "settings item id `{name}` is not valid: use lowercase letters, digits and \
                 hyphens between them"
        );
        assert!(problem(stats(name)).ends_with(&text), "stats {name}");
        assert!(problem(action(name)).ends_with(&text), "action {name}");
    }
}

#[test]
fn empty_id_is_rejected() {
    assert_eq!(
        problem(stats(" ")),
        "section 1 \"Main\", item 1 (stats \" \"): id must not be empty"
    );
}

#[test]
fn host_namespace_decides_its_own_call_names() {
    struct Host;
    impl PageNamespace for Host {
        fn default_value(&self, _: &str) -> Option<&Value> {
            None
        }
        fn is_shortcut_key(&self, _: &str) -> bool {
            false
        }
        fn check_call(&self, _: &str) -> Result<(), CallProblem> {
            Ok(())
        }
    }
    page_of(vec![stats("frecency.stats"), action("frecency.clear")])
        .validate(&Host)
        .expect("host pages name core calls without the gadget prefix");
}

#[test]
fn action_texts_are_not_empty() {
    let item = edited(action("clear"), |item| {
        if let Item::Action { confirm, .. } = item {
            *confirm = Some(String::new());
        }
    });
    assert!(problem(item).ends_with("confirm must not be empty"));
    let item = edited(action("clear"), |item| {
        if let Item::Action { label, .. } = item {
            *label = String::new();
        }
    });
    assert!(problem(item).ends_with("label must not be empty"));
}

#[test]
fn action_button_is_optional_but_not_empty() {
    let item = edited(action("clear"), |item| {
        if let Item::Action { button, .. } = item {
            *button = Some("  ".into());
        }
    });
    assert!(problem(item).ends_with("button must not be empty"));
    let item = edited(action("clear"), |item| {
        if let Item::Action { button, .. } = item {
            *button = Some("Clear".into());
        }
    });
    assert_eq!(page_of(vec![item]).validate(&namespace()), Ok(()));
}

#[test]
fn stats_label_is_optional_but_not_empty() {
    let item = Item::Stats {
        label: Some(String::new()),
        source: "stats".into(),
        refresh: true,
    };
    assert!(problem(item).ends_with("label must not be empty"));
}

// =====================================================
// Texts and notes
// =====================================================

#[test]
fn empty_description_and_placeholder_are_rejected() {
    let item = edited(text(), |item| {
        if let Item::Text { description, .. } = item {
            *description = Some(String::new());
        }
    });
    assert!(problem(item).ends_with("description must not be empty"));
    let item = edited(text(), |item| {
        if let Item::Text { placeholder, .. } = item {
            *placeholder = Some(String::new());
        }
    });
    assert!(problem(item).ends_with("placeholder must not be empty"));
}

#[test]
fn note_link_must_be_http_or_https() {
    page_of(vec![note("http://example.com")])
        .validate(&namespace())
        .expect("http is allowed");
    for bad in [
        "ftp://example.com",
        "file:///etc/hosts",
        "javascript:alert(1)",
        "https://",
        "example.com",
    ] {
        assert_eq!(
            problem(note(bad)),
            format!(
                "section 1 \"Main\", item 1 (note): link url \"{bad}\" must be an http or https URL"
            ),
        );
    }
}

#[test]
fn note_texts_are_not_empty() {
    let item = Item::Note {
        text: String::new(),
        link: None,
    };
    assert!(problem(item).ends_with("text must not be empty"));
    let item = edited(note("https://example.com"), |item| {
        if let Item::Note {
            link: Some(link), ..
        } = item
        {
            link.label = String::new();
        }
    });
    assert!(problem(item).ends_with("link label must not be empty"));
}

// =====================================================
// Conditions
// =====================================================

#[test]
fn condition_key_must_be_declared() {
    assert!(
        problem(toggle_when(vec![is("missing", json!(true))]))
            .ends_with("enabled-when key \"missing\" is not declared in [settings]")
    );
}

#[test]
fn condition_value_must_have_the_default_type() {
    let error = problem(toggle_when(vec![
        is("mode", json!("full")),
        is("retention_days", json!("30")),
    ]));
    assert!(
        error.ends_with(
            "enabled-when is \"30\" is a string, but the default of \"retention_days\" is 30"
        ),
        "{error}"
    );
}

#[test]
fn condition_value_must_be_a_scalar() {
    let condition = Condition {
        key: "tags".into(),
        test: Test::IsNot(json!(["a"])),
    };
    assert!(
        problem(toggle_when(vec![condition]))
            .ends_with("enabled-when is-not [\"a\"] must be a boolean, number or string")
    );
}

#[test]
fn action_conditions_are_checked() {
    let item = edited(action("clear"), |item| {
        if let Item::Action { enabled_when, .. } = item {
            *enabled_when = vec![is("missing", json!(true))];
        }
    });
    assert!(problem(item).contains("enabled-when key \"missing\""));
}

#[test]
fn condition_holds_compares_values() {
    let on = is("history_enabled", json!(true));
    assert!(on.holds(Some(&json!(true))));
    assert!(!on.holds(Some(&json!(false))));
    assert!(!on.holds(None), "a missing value equals nothing");

    let not_off = Condition {
        key: "mode".into(),
        test: Test::IsNot(json!("off")),
    };
    assert!(not_off.holds(Some(&json!("full"))));
    assert!(!not_off.holds(Some(&json!("off"))));
    assert!(not_off.holds(None));

    let one = is("retention_days", json!(1));
    assert!(one.holds(Some(&json!(1.0))), "numbers compare by value");
    assert!(!one.holds(Some(&json!("1"))), "a string is not a number");
}

// =====================================================
// Value format
// =====================================================

#[test]
fn value_format_display() {
    let days = ValueFormat {
        unit: Some("day".into()),
        plural: Some("days".into()),
        labels: [("365".to_string(), "1 year".to_string())].into(),
    };
    assert_eq!(days.display(1.0), "1 day");
    assert_eq!(days.display(30.0), "30 days");
    assert_eq!(days.display(0.0), "0 days");
    assert_eq!(days.display(365.0), "1 year");
    assert_eq!(days.display(2.5), "2.5 days");

    let unit_only = ValueFormat {
        unit: Some("ms".into()),
        ..ValueFormat::default()
    };
    assert_eq!(unit_only.display(1.0), "1 ms");
    assert_eq!(unit_only.display(250.0), "250 ms");

    assert_eq!(ValueFormat::default().display(0.25), "0.25");
}

// =====================================================
// Accessors
// =====================================================

#[test]
fn items_report_type_key_and_conditions() {
    let condition = is("history_enabled", json!(true));
    let cases = [
        (
            toggle_when(vec![condition.clone()]),
            "toggle",
            Some("history_enabled"),
            1,
        ),
        (slider(), "slider", Some("retention_days"), 0),
        (number(None, None), "number", Some("ratio"), 0),
        (text(), "text", Some("apiKey"), 0),
        (choice(&["a", "b"]), "choice", Some("mode"), 0),
        (
            shortcut("shortcut.open-history"),
            "shortcut",
            Some("shortcut.open-history"),
            0,
        ),
        (stats("stats"), "stats", None, 0),
        (action("clear"), "action", None, 0),
        (note("https://example.com"), "note", None, 0),
    ];
    for (item, type_name, key, conditions) in cases {
        assert_eq!(item.type_name(), type_name);
        assert_eq!(item.key(), key, "{type_name}");
        assert_eq!(item.enabled_when().len(), conditions, "{type_name}");
    }
}

// =====================================================
// View items
// =====================================================

fn view(name: &str) -> Item {
    Item::View {
        label: None,
        view: name.into(),
    }
}

#[test]
fn a_view_item_names_its_view_in_messages_and_stores_nothing() {
    let item = view("history");
    assert_eq!(item.type_name(), "view");
    assert_eq!(item.key(), None);
    assert!(item.enabled_when().is_empty());
    assert_eq!(page_of(vec![item]).validate(&namespace()), Ok(()));
}

#[test]
fn a_view_name_follows_the_view_name_rule() {
    for name in ["History", "recent_entries", "-x", "a b"] {
        assert!(
            problem(view(name)).contains(&format!("view name `{name}` is not valid")),
            "{name}"
        );
    }
    assert_eq!(
        problem(view("Bad")),
        "section 1 \"Main\", item 1 (view \"Bad\"): view name `Bad` is not valid: use lowercase \
         letters, digits and hyphens between them"
    );
}

#[test]
fn a_view_label_is_optional_but_not_empty() {
    let labelled = |label: &str| Item::View {
        label: Some(label.into()),
        view: "history".into(),
    };
    assert!(problem(labelled(" ")).ends_with("label must not be empty"));
    assert_eq!(
        page_of(vec![labelled("Recent entries")]).validate(&namespace()),
        Ok(())
    );
}

#[test]
fn a_view_shown_by_two_items_is_rejected_and_names_the_first() {
    let error = page_of(vec![view("history"), view("history")])
        .validate(&namespace())
        .expect_err("a view has one session on a page");
    assert_eq!(
        error.to_string(),
        "section 1 \"Main\", item 2 (view \"history\"): view `history` is shown twice on the \
         page, first by section 1 \"Main\", item 1 (view \"history\")"
    );
}

#[test]
fn a_view_and_an_action_of_one_name_do_not_clash() {
    page_of(vec![view("history"), action("history")])
        .validate(&namespace())
        .expect("views and actions are named apart");
}

// =====================================================
// File items
// =====================================================

fn file() -> Item {
    Item::File {
        key: "data_file".into(),
        label: "Dictionary file".into(),
        description: Some("The word list.".into()),
        button: Some("Choose File…".into()),
        extensions: vec!["txt".into(), "gz".into()],
    }
}

/// The namespace of the other tests, with the key of a file item whose
/// default is the empty string.
fn file_namespace() -> GadgetNamespace {
    let mut defaults: HashMap<String, Value> = HashMap::new();
    defaults.insert("data_file".into(), json!(""));
    defaults.insert("apiKey".into(), json!(""));
    defaults.insert("retention_days".into(), json!(30));
    GadgetNamespace::new(defaults, [])
}

fn file_problem(item: Item) -> String {
    page_of(vec![item])
        .validate(&file_namespace())
        .expect_err("the item breaks a rule")
        .to_string()
}

#[test]
fn a_file_item_reports_its_type_and_key_and_has_no_conditions() {
    let item = file();

    assert_eq!(item.type_name(), "file");
    assert_eq!(item.key(), Some("data_file"));
    assert!(item.enabled_when().is_empty());
}

#[test]
fn a_file_item_whose_key_defaults_to_the_empty_string_is_valid() {
    page_of(vec![file()])
        .validate(&file_namespace())
        .expect("a valid file item");
    let bare = edited(file(), |item| {
        if let Item::File {
            description,
            button,
            ..
        } = item
        {
            *description = None;
            *button = None;
        }
    });
    page_of(vec![bare])
        .validate(&file_namespace())
        .expect("the description and the button are optional");
}

#[test]
fn a_file_item_needs_its_key_declared_with_the_empty_string_as_default() {
    let mut defaults: HashMap<String, Value> = HashMap::new();
    defaults.insert("named".into(), json!("words.txt"));
    defaults.insert("flag".into(), json!(true));
    let namespace = GadgetNamespace::new(defaults, []);
    let on = |key: &str| {
        page_of(vec![edited(file(), |item| {
            if let Item::File { key: own, .. } = item {
                *own = key.into();
            }
        })])
        .validate(&namespace)
        .expect_err("the key does not fit")
        .to_string()
    };

    assert_eq!(
        on("missing"),
        "section 1 \"Main\", item 1 (file \"missing\"): key \"missing\" is not declared in [settings]"
    );
    assert_eq!(
        on("named"),
        "section 1 \"Main\", item 1 (file \"named\"): default \"words.txt\" of key \"named\" must be an empty string, which stands for no file"
    );
    assert_eq!(
        on("flag"),
        "section 1 \"Main\", item 1 (file \"flag\"): default true of key \"flag\" must be an empty string, which stands for no file"
    );
}

#[test]
fn a_file_item_needs_a_label_and_a_non_empty_description_and_button() {
    let with = |edit: fn(&mut Item)| file_problem(edited(file(), edit));
    let set_label = |item: &mut Item| {
        if let Item::File { label, .. } = item {
            *label = " ".into();
        }
    };
    let set_description = |item: &mut Item| {
        if let Item::File { description, .. } = item {
            *description = Some(String::new());
        }
    };
    let set_button = |item: &mut Item| {
        if let Item::File { button, .. } = item {
            *button = Some(" ".into());
        }
    };

    assert!(with(set_label).ends_with("label must not be empty"));
    assert!(with(set_description).ends_with("description must not be empty"));
    assert!(with(set_button).ends_with("button must not be empty"));
}

#[test]
fn a_file_item_needs_at_least_one_extension() {
    let none = edited(file(), |item| {
        if let Item::File { extensions, .. } = item {
            extensions.clear();
        }
    });

    assert_eq!(
        file_problem(none),
        "section 1 \"Main\", item 1 (file \"data_file\"): extensions must list at least one extension"
    );
}

#[test]
fn an_extension_is_letters_and_digits_without_a_dot() {
    for bad in ["", ".txt", "tar.gz", "t t", "tx/t", "tXt", "é", "*"] {
        let item = edited(file(), |item| {
            if let Item::File { extensions, .. } = item {
                extensions.push(bad.into());
            }
        });
        assert_eq!(
            file_problem(item),
            format!(
                "section 1 \"Main\", item 1 (file \"data_file\"): extension \"{bad}\" must be lowercase letters and digits without a dot"
            ),
            "{bad:?}"
        );
    }
}

#[test]
fn an_extension_listed_twice_is_rejected() {
    let item = edited(file(), |item| {
        if let Item::File { extensions, .. } = item {
            extensions.push("txt".into());
        }
    });

    assert_eq!(
        file_problem(item),
        "section 1 \"Main\", item 1 (file \"data_file\"): extension \"txt\" appears twice"
    );
}

#[test]
fn no_other_item_may_use_the_key_of_a_file_item() {
    let text_on_the_key = Item::Text {
        key: "data_file".into(),
        label: "Other".into(),
        description: None,
        placeholder: None,
        secret: false,
        enabled_when: vec![],
    };

    let error = page_of(vec![file(), text_on_the_key])
        .validate(&file_namespace())
        .expect_err("a second item on the key")
        .to_string();

    assert_eq!(
        error,
        "section 1 \"Main\", item 2 (text \"data_file\"): key \"data_file\" is already used by section 1 \"Main\", item 1 (file \"data_file\")"
    );
    let second_file = page_of(vec![file(), file()])
        .validate(&file_namespace())
        .expect_err("two file items on a key");
    assert!(second_file.to_string().contains("is already used by"));
}

#[test]
fn the_key_of_a_file_item_is_a_plain_name_since_the_copy_is_named_after_it() {
    for (key, shown) in [
        ("a/b", "a/b"),
        ("..", ".."),
        (".hidden", ".hidden"),
        ("with space", "with space"),
        ("ünï", "ünï"),
    ] {
        let mut defaults: HashMap<String, Value> = HashMap::new();
        defaults.insert(key.into(), json!(""));
        let item = edited(file(), |item| {
            if let Item::File { key: own, .. } = item {
                *own = key.into();
            }
        });

        let error = page_of(vec![item])
            .validate(&GadgetNamespace::new(defaults, []))
            .expect_err("the key is no plain name")
            .to_string();

        assert_eq!(
            error,
            format!(
                "section 1 \"Main\", item 1 (file \"{shown}\"): key \"{shown}\" of a file item must be letters, digits, hyphens and underscores, not starting with a dot, since the copy of the file is named after it"
            )
        );
    }
    for good in ["data-file", "data_file", "File2", "x"] {
        let mut defaults: HashMap<String, Value> = HashMap::new();
        defaults.insert(good.into(), json!(""));
        let item = edited(file(), |item| {
            if let Item::File { key: own, .. } = item {
                *own = good.into();
            }
        });
        page_of(vec![item])
            .validate(&GadgetNamespace::new(defaults, []))
            .unwrap_or_else(|error| panic!("{good}: {error}"));
    }
}

#[test]
fn a_file_item_accepts_the_names_whose_last_extension_it_lists_ignoring_case() {
    let item = file();

    for name in [
        "de-en.txt",
        "de-en.txt.gz",
        "DE-EN.TXT",
        "list.Gz",
        "with space.txt",
        "ünï.gz",
    ] {
        assert!(item.accepts_file_name(name), "{name}");
    }
    for name in [
        "de-en",
        "de-en.gz.bak",
        "de-en.txt.zip",
        ".txt",
        "words.",
        "words.tx",
        "words.txt ",
        "",
    ] {
        assert!(!item.accepts_file_name(name), "{name:?}");
    }
}

#[test]
fn only_a_file_item_accepts_a_file_name() {
    assert!(!toggle("history_enabled").accepts_file_name("a.txt"));
}
