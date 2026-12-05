// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `[settings-page]` in the manifest (ADR 77).
//!
//! Items are read one by one from raw TOML tables rather than through
//! a serde enum. That way an unknown `type` and a field its type does
//! not have can be reported with the section and item they sit in.
//! The page is then checked by [`SettingsPage::validate`] against the
//! gadget's `[settings]` and `[shortcuts]`.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::ShortcutDef;
use super::error::ManifestError;
use crate::page::{
    ActionStyle, ChoiceOption, Condition, GadgetNamespace, Item, Link, PageLocation, PageProblem,
    SHORTCUT_KEY_PREFIX, Section, SettingsPage, SettingsPageError, Test, ValueFormat,
};

// =========================================================
// TOML shape
//
// Every table of the page is strict: a field the format does not
// define is an error, so a typo does not silently drop a setting.
// =========================================================

/// The part of the manifest this module reads. Other top-level tables
/// are ignored here; `Manifest` reads them.
#[derive(Deserialize)]
struct PageDocument {
    #[serde(rename = "settings-page")]
    settings_page: Option<RawPage>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPage {
    section: Vec<RawSection>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSection {
    title: Option<String>,
    #[serde(default)]
    item: Vec<toml::Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawToggle {
    key: String,
    label: String,
    description: Option<String>,
    #[serde(rename = "enabled-when")]
    enabled_when: Option<toml::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSlider {
    key: String,
    label: String,
    description: Option<String>,
    min: f64,
    max: f64,
    #[serde(default = "one")]
    step: f64,
    #[serde(default)]
    format: RawFormat,
    #[serde(rename = "enabled-when")]
    enabled_when: Option<toml::Value>,
}

fn one() -> f64 {
    1.0
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawFormat {
    unit: Option<String>,
    plural: Option<String>,
    #[serde(default)]
    labels: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNumber {
    key: String,
    label: String,
    description: Option<String>,
    min: Option<f64>,
    max: Option<f64>,
    #[serde(rename = "enabled-when")]
    enabled_when: Option<toml::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawText {
    key: String,
    label: String,
    description: Option<String>,
    placeholder: Option<String>,
    #[serde(default)]
    secret: bool,
    #[serde(rename = "enabled-when")]
    enabled_when: Option<toml::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChoice {
    key: String,
    label: String,
    description: Option<String>,
    options: Vec<RawOption>,
    #[serde(rename = "enabled-when")]
    enabled_when: Option<toml::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOption {
    value: String,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShortcut {
    shortcut: String,
    label: Option<String>,
    description: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStats {
    label: Option<String>,
    id: String,
    #[serde(default)]
    refresh: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAction {
    label: String,
    description: Option<String>,
    id: String,
    #[serde(default)]
    style: RawStyle,
    button: Option<String>,
    confirm: Option<String>,
    #[serde(rename = "enabled-when")]
    enabled_when: Option<toml::Value>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum RawStyle {
    #[default]
    Normal,
    Destructive,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNote {
    text: String,
    link: Option<RawLink>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLink {
    label: String,
    url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCondition {
    key: String,
    is: Option<toml::Value>,
    #[serde(rename = "is-not")]
    is_not: Option<toml::Value>,
}

// =========================================================
// Parsing
// =========================================================

/// Read `[settings-page]` from the manifest source and check it
/// against the manifest's `[settings]` and `[shortcuts]`. `None` when
/// the manifest declares no page.
pub(crate) fn parse_settings_page(
    toml_source: &str,
    settings: &HashMap<String, toml::Value>,
    shortcuts: &HashMap<String, ShortcutDef>,
) -> Result<Option<SettingsPage>, ManifestError> {
    let document: PageDocument = toml::from_str(toml_source)
        .map_err(|error| SettingsPageError::unreadable(error.message()))?;
    let Some(raw) = document.settings_page else {
        return Ok(None);
    };

    let page = build_page(raw, settings, shortcuts)?;

    // A `[settings]` value that has no JSON form (a TOML datetime) is
    // left out, so an item on that key reports it as undeclared.
    let defaults = settings
        .iter()
        .filter_map(|(key, value)| Some((key.clone(), toml_to_json(value)?)))
        .collect();
    let namespace = GadgetNamespace::new(defaults, shortcuts.keys().cloned());
    page.validate(&namespace)?;

    Ok(Some(page))
}

fn build_page(
    raw: RawPage,
    settings: &HashMap<String, toml::Value>,
    shortcuts: &HashMap<String, ShortcutDef>,
) -> Result<SettingsPage, SettingsPageError> {
    let mut sections = Vec::with_capacity(raw.section.len());
    for (section_index, raw_section) in raw.section.into_iter().enumerate() {
        let title = raw_section.title;
        let mut items = Vec::with_capacity(raw_section.item.len());
        for (item_index, table) in raw_section.item.into_iter().enumerate() {
            let at = PageLocation::item(section_index, title.as_deref(), item_index, None, None);
            let item = build_item(table, settings, shortcuts, at)?;
            items.push(item);
        }
        if items.is_empty() {
            return Err(SettingsPageError::new(
                PageLocation::section(section_index, title.as_deref()),
                PageProblem::NoItems,
            ));
        }
        sections.push(Section { title, items });
    }
    Ok(SettingsPage { sections })
}

/// Turn one `[[settings-page.section.item]]` table into an [`Item`].
/// `at` names the item for messages; its type is filled in once known.
fn build_item(
    mut table: toml::Table,
    settings: &HashMap<String, toml::Value>,
    shortcuts: &HashMap<String, ShortcutDef>,
    at: PageLocation,
) -> Result<Item, SettingsPageError> {
    let type_name = match table.remove("type") {
        Some(toml::Value::String(type_name)) => type_name,
        Some(other) => {
            return Err(SettingsPageError::new(
                at,
                PageProblem::TypeNotAString {
                    found: other.type_str(),
                },
            ));
        }
        None => return Err(SettingsPageError::new(at, PageProblem::MissingType)),
    };
    let here = typed(&at, Some(&type_name), None);
    let fail = |problem: PageProblem| SettingsPageError::new(here.clone(), problem);

    // A slider or number stores integers when its default is a TOML
    // integer; a missing key is reported by the validation later.
    let integer_default = |key: &str| settings.get(key).is_some_and(toml::Value::is_integer);

    let item = match type_name.as_str() {
        "toggle" => {
            let raw: RawToggle = fields(table).map_err(fail)?;
            Item::Toggle {
                enabled_when: conditions(raw.enabled_when).map_err(fail)?,
                key: raw.key,
                label: raw.label,
                description: raw.description,
            }
        }
        "slider" => {
            let raw: RawSlider = fields(table).map_err(fail)?;
            Item::Slider {
                enabled_when: conditions(raw.enabled_when).map_err(fail)?,
                integer: integer_default(&raw.key),
                key: raw.key,
                label: raw.label,
                description: raw.description,
                min: raw.min,
                max: raw.max,
                step: raw.step,
                format: ValueFormat {
                    unit: raw.format.unit,
                    plural: raw.format.plural,
                    labels: raw.format.labels,
                },
            }
        }
        "number" => {
            let raw: RawNumber = fields(table).map_err(fail)?;
            Item::Number {
                enabled_when: conditions(raw.enabled_when).map_err(fail)?,
                integer: integer_default(&raw.key),
                key: raw.key,
                label: raw.label,
                description: raw.description,
                min: raw.min,
                max: raw.max,
            }
        }
        "text" => {
            let raw: RawText = fields(table).map_err(fail)?;
            Item::Text {
                enabled_when: conditions(raw.enabled_when).map_err(fail)?,
                key: raw.key,
                label: raw.label,
                description: raw.description,
                placeholder: raw.placeholder,
                secret: raw.secret,
            }
        }
        "choice" => {
            let raw: RawChoice = fields(table).map_err(fail)?;
            Item::Choice {
                enabled_when: conditions(raw.enabled_when).map_err(fail)?,
                key: raw.key,
                label: raw.label,
                description: raw.description,
                options: raw
                    .options
                    .into_iter()
                    .map(|option| ChoiceOption {
                        value: option.value,
                        label: option.label,
                    })
                    .collect(),
            }
        }
        "shortcut" => {
            let raw: RawShortcut = fields(table).map_err(fail)?;
            let Some(declared) = shortcuts.get(&raw.shortcut) else {
                return Err(SettingsPageError::new(
                    typed(&at, Some("shortcut"), Some(&raw.shortcut)),
                    PageProblem::UndeclaredShortcut {
                        shortcut: raw.shortcut,
                    },
                ));
            };
            Item::Shortcut {
                key: format!("{SHORTCUT_KEY_PREFIX}{}", raw.shortcut),
                label: raw.label.unwrap_or_else(|| declared.label.clone()),
                description: raw.description,
            }
        }
        "stats" => {
            let raw: RawStats = fields(table).map_err(fail)?;
            Item::Stats {
                label: raw.label,
                source: raw.id,
                refresh: raw.refresh,
            }
        }
        "action" => {
            let raw: RawAction = fields(table).map_err(fail)?;
            Item::Action {
                enabled_when: conditions(raw.enabled_when).map_err(fail)?,
                label: raw.label,
                description: raw.description,
                action: raw.id,
                style: match raw.style {
                    RawStyle::Normal => ActionStyle::Normal,
                    RawStyle::Destructive => ActionStyle::Destructive,
                },
                button: raw.button,
                confirm: raw.confirm,
            }
        }
        "note" => {
            let raw: RawNote = fields(table).map_err(fail)?;
            Item::Note {
                text: raw.text,
                link: raw.link.map(|link| Link {
                    label: link.label,
                    url: link.url,
                }),
            }
        }
        // An unknown type rejects the whole manifest instead of
        // dropping the item (ADR 77): a host refuses a gadget that uses
        // an item type added in a later version.
        unknown => {
            return Err(SettingsPageError::new(
                at,
                PageProblem::UnknownItemType {
                    name: unknown.to_string(),
                },
            ));
        }
    };
    Ok(item)
}

/// `at` with its type, and the handle a message may name.
fn typed(at: &PageLocation, type_name: Option<&str>, handle: Option<&str>) -> PageLocation {
    match at {
        PageLocation::Item {
            section,
            title,
            item,
            ..
        } => PageLocation::item(*section, title.as_deref(), *item, type_name, handle),
        other => other.clone(),
    }
}

/// Deserialize the fields of an item, its `type` already removed.
fn fields<T: DeserializeOwned>(table: toml::Table) -> Result<T, PageProblem> {
    toml::Value::Table(table)
        .try_into()
        .map_err(|e: toml::de::Error| PageProblem::InvalidFields {
            message: e.message().trim().to_string(),
        })
}

/// `enabled-when` is one condition table or an array of them.
fn conditions(raw: Option<toml::Value>) -> Result<Vec<Condition>, PageProblem> {
    let tables = match raw {
        None => return Ok(vec![]),
        Some(toml::Value::Table(table)) => vec![table],
        Some(toml::Value::Array(entries)) => {
            if entries.is_empty() {
                return Err(PageProblem::NoConditions);
            }
            entries
                .into_iter()
                .map(|entry| match entry {
                    toml::Value::Table(table) => Ok(table),
                    other => Err(PageProblem::ConditionNotATable {
                        found: other.type_str(),
                    }),
                })
                .collect::<Result<_, _>>()?
        }
        Some(other) => {
            return Err(PageProblem::ConditionsNotTables {
                found: other.type_str(),
            });
        }
    };

    tables
        .into_iter()
        .map(|table| {
            let raw: RawCondition = fields(table).map_err(|problem| match problem {
                PageProblem::InvalidFields { message } => {
                    PageProblem::InvalidConditionFields { message }
                }
                other => other,
            })?;
            let (test_name, value, test): (_, _, fn(Value) -> Test) = match (raw.is, raw.is_not) {
                (Some(value), None) => ("is", value, Test::Is),
                (None, Some(value)) => ("is-not", value, Test::IsNot),
                _ => {
                    return Err(PageProblem::ConditionTestCount { key: raw.key });
                }
            };
            let value = match &value {
                toml::Value::Boolean(_)
                | toml::Value::Integer(_)
                | toml::Value::Float(_)
                | toml::Value::String(_) => toml_to_json(&value),
                _ => None,
            }
            .ok_or_else(|| PageProblem::ConditionValueType {
                test: test_name,
                key: raw.key.clone(),
                found: value.type_str(),
            })?;
            Ok(Condition {
                key: raw.key,
                test: test(value),
            })
        })
        .collect()
}

fn toml_to_json(value: &toml::Value) -> Option<Value> {
    match value {
        toml::Value::Datetime(_) => None,
        other => serde_json::to_value(other).ok(),
    }
}

// =========================================================
// Tests
// =========================================================

// =========================================================
// What the schema test reads
// =========================================================

/// Receives each type of the settings page with the path the schema lists
/// it under.
#[cfg(test)]
pub(crate) trait Probe {
    fn probe<T: serde::de::DeserializeOwned>(&mut self, path: &'static str);
}

/// Hands every type the page parser reads to `probe`: the page, its
/// sections, each kind of item and the tables inside them.
#[cfg(test)]
pub(crate) fn probe_raw_types(probe: &mut impl Probe) {
    probe.probe::<RawPage>("settings-page");
    probe.probe::<RawSection>("settings-page.section[]");
    probe.probe::<RawToggle>("settings-items.toggle");
    probe.probe::<RawSlider>("settings-items.slider");
    probe.probe::<RawNumber>("settings-items.number");
    probe.probe::<RawText>("settings-items.text");
    probe.probe::<RawChoice>("settings-items.choice");
    probe.probe::<RawShortcut>("settings-items.shortcut");
    probe.probe::<RawStats>("settings-items.stats");
    probe.probe::<RawAction>("settings-items.action");
    probe.probe::<RawNote>("settings-items.note");
    probe.probe::<RawFormat>("settings-items.slider.format");
    probe.probe::<RawOption>("settings-items.choice.options[]");
    probe.probe::<RawLink>("settings-items.note.link");
    probe.probe::<RawCondition>("settings-items.condition");
}

/// The root keys the page parser reads.
#[cfg(test)]
pub(crate) fn root_fields() -> std::collections::BTreeSet<String> {
    crate::schema_tests::fields_of::<PageDocument>()
}

#[cfg(test)]
mod tests {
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
        heuristicEnabled = true
        historyEnabled = true
        retentionDays = 30

        [[settings-page.section]]
        title = "Evaluation"

          [[settings-page.section.item]]
          type = "toggle"
          key = "heuristicEnabled"
          label = "Evaluate without the = prefix"
          description = "Shows a result for text that looks like maths."

        [[settings-page.section]]
        title = "History"

          [[settings-page.section.item]]
          type = "toggle"
          key = "historyEnabled"
          label = "Keep a history"

          [[settings-page.section.item]]
          type = "slider"
          key = "retentionDays"
          label = "Keep entries for"
          min = 1
          max = 365
          step = 1
          format = { unit = "day", plural = "days", labels = { "365" = "1 year" } }
          enabled-when = { key = "historyEnabled", is = true }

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
        assert_eq!(key, "retentionDays");
        assert_eq!((*min, *max, *step, *integer), (1.0, 365.0, 1.0, true));
        assert_eq!(format.display(365.0), "1 year");
        assert_eq!(format.display(30.0), "30 days");
        assert_eq!(enabled_when.len(), 1);
        assert_eq!(enabled_when[0].key, "historyEnabled");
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
            "mascotMode = \"full\"",
            r#"type = "choice"
               key = "mascotMode"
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
        let error = rejection(&CALCULATOR.replace("retentionDays = 30", "retentionDays = 400"));
        assert_eq!(
            error,
            "invalid settings page: section 2 \"History\", item 2 (slider \"retentionDays\"): \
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

        let two =
            conditions_of("[{ key = \"a\", is = true }, { key = \"mode\", is-not = \"off\" }]");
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
        assert!(
            condition_rejection("[]").ends_with("enabled-when must list at least one condition")
        );
        assert!(
            condition_rejection("\"a\"")
                .ends_with("enabled-when must be a table or an array of tables, found string")
        );
        assert!(
            condition_rejection("[\"a\"]")
                .ends_with("enabled-when entries must be tables, found string")
        );
        assert!(
            condition_rejection("{ key = \"a\", is = [true] }").ends_with(
                "enabled-when is on \"a\" must be a boolean, number or string, found array"
            )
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
            condition_rejection("{ key = \"mode\", is = 1 }").ends_with(
                "enabled-when is 1 is a number, but the default of \"mode\" is \"full\""
            )
        );
    }
}
