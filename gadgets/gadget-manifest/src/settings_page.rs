// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `[settings-page]` in the manifest (ADR 15).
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
struct RawView {
    label: Option<String>,
    view: String,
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
struct RawFile {
    key: String,
    label: String,
    description: Option<String>,
    button: Option<String>,
    extensions: Vec<String>,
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
        "view" => {
            let raw: RawView = fields(table).map_err(fail)?;
            Item::View {
                label: raw.label,
                view: raw.view,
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
        "file" => {
            let raw: RawFile = fields(table).map_err(fail)?;
            Item::File {
                key: raw.key,
                label: raw.label,
                description: raw.description,
                button: raw.button,
                extensions: raw.extensions,
            }
        }
        // An unknown type rejects the whole manifest instead of
        // dropping the item (ADR 15): a host refuses a gadget that uses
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
    probe.probe::<RawView>("settings-items.view");
    probe.probe::<RawAction>("settings-items.action");
    probe.probe::<RawNote>("settings-items.note");
    probe.probe::<RawFile>("settings-items.file");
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
#[path = "settings_page_tests.rs"]
mod tests;
