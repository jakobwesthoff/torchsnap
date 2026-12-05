// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Settings pages as data (ADR 77).
//!
//! A [`SettingsPage`] describes what a settings page shows; one
//! renderer draws every page from it. Host pages are built in Rust,
//! native gadgets return theirs from `Gadget::settings_page`, and WASM
//! gadgets declare theirs in `[settings-page]` of their manifest.
//!
//! [`SettingsPage::validate`] checks a page against the keys,
//! shortcuts and call names a [`PageNamespace`] declares. Its messages
//! use the manifest's field names (`enabled-when`, `id`), since
//! gadget authors are the ones who read them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

pub use super::page_error::{
    CallProblem, Field, KindMismatch, PageLocation, PageProblem, SettingsPageError,
};

// =========================================================
// Model
// =========================================================

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsPage {
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: Option<String>,
    pub items: Vec<Item>,
}

/// One row of a settings page.
///
/// `key` is relative to the page's namespace: for a gadget page the
/// value lives under `gadgets.<gadget id>.<key>`.
///
/// When values are written is the renderer's job: toggles and choices
/// on every change, a slider on release or on a keyboard step, text
/// and number fields from a draft on Enter, on blur and when the page
/// is left. An invalid draft shows a note under the field and Escape
/// restores the stored value. A stored value of the wrong type reads
/// as the default.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Toggle {
        key: String,
        label: String,
        description: Option<String>,
        enabled_when: Vec<Condition>,
    },
    Slider {
        key: String,
        label: String,
        description: Option<String>,
        min: f64,
        max: f64,
        step: f64,
        /// Values are whole numbers stored as JSON integers. Set when
        /// the key's default is an integer, so a gadget that reads the
        /// key as an integer type never finds a float there.
        integer: bool,
        format: ValueFormat,
        enabled_when: Vec<Condition>,
    },
    Number {
        key: String,
        label: String,
        description: Option<String>,
        min: Option<f64>,
        max: Option<f64>,
        /// As for [`Item::Slider`].
        integer: bool,
        enabled_when: Vec<Condition>,
    },
    Text {
        key: String,
        label: String,
        description: Option<String>,
        placeholder: Option<String>,
        /// The field masks its value.
        secret: bool,
        enabled_when: Vec<Condition>,
    },
    Choice {
        key: String,
        label: String,
        description: Option<String>,
        options: Vec<ChoiceOption>,
        enabled_when: Vec<Condition>,
    },
    /// A global shortcut. `key` is `shortcut.<shortcut id>`, the key
    /// the host registers the shortcut from; the stored value is an
    /// accelerator string.
    Shortcut {
        key: String,
        label: String,
        description: Option<String>,
    },
    /// Rows the page asks for by name: the item's id for gadget pages, a
    /// core call for host pages.
    Stats {
        label: Option<String>,
        source: String,
        /// Show a button that loads the rows again.
        refresh: bool,
    },
    /// A button that runs `action`: the item's id for gadget pages, a
    /// core call for host pages.
    Action {
        label: String,
        description: Option<String>,
        action: String,
        style: ActionStyle,
        /// The caption of the button. The host shows "Run" without one.
        button: Option<String>,
        /// Ask this question before running the action.
        confirm: Option<String>,
        enabled_when: Vec<Condition>,
    },
    Note {
        text: String,
        link: Option<Link>,
    },
}

/// A test on the current value of a settings key. An item with
/// several conditions is enabled only while all of them hold.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    pub key: String,
    pub test: Test,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Test {
    Is(Value),
    IsNot(Value),
}

/// How a slider shows its value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ValueFormat {
    pub unit: Option<String>,
    /// The unit for every value but 1. Without it `unit` is used for
    /// all values.
    pub plural: Option<String>,
    /// Fixed text per value, keyed by the value written as a number
    /// (`"365"` = `"1 year"`).
    pub labels: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ActionStyle {
    #[default]
    Normal,
    Destructive,
}

/// A link under a note. The URL is `http` or `https`.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub label: String,
    pub url: String,
}

// =========================================================
// Reading the model
// =========================================================

impl Item {
    /// The item's `type` in the manifest.
    pub fn type_name(&self) -> &'static str {
        match self {
            Item::Toggle { .. } => "toggle",
            Item::Slider { .. } => "slider",
            Item::Number { .. } => "number",
            Item::Text { .. } => "text",
            Item::Choice { .. } => "choice",
            Item::Shortcut { .. } => "shortcut",
            Item::Stats { .. } => "stats",
            Item::Action { .. } => "action",
            Item::Note { .. } => "note",
        }
    }

    /// The settings key the item stores its value under.
    pub fn key(&self) -> Option<&str> {
        match self {
            Item::Toggle { key, .. }
            | Item::Slider { key, .. }
            | Item::Number { key, .. }
            | Item::Text { key, .. }
            | Item::Choice { key, .. }
            | Item::Shortcut { key, .. } => Some(key),
            Item::Stats { .. } | Item::Action { .. } | Item::Note { .. } => None,
        }
    }

    pub fn enabled_when(&self) -> &[Condition] {
        match self {
            Item::Toggle { enabled_when, .. }
            | Item::Slider { enabled_when, .. }
            | Item::Number { enabled_when, .. }
            | Item::Text { enabled_when, .. }
            | Item::Choice { enabled_when, .. }
            | Item::Action { enabled_when, .. } => enabled_when,
            Item::Shortcut { .. } | Item::Stats { .. } | Item::Note { .. } => &[],
        }
    }

    /// What names the item in a validation message: the key, the
    /// shortcut id as the manifest writes it, or the call name.
    fn handle(&self) -> Option<&str> {
        match self {
            Item::Shortcut { key, .. } => {
                Some(key.strip_prefix(SHORTCUT_KEY_PREFIX).unwrap_or(key))
            }
            Item::Stats { source, .. } => Some(source),
            Item::Action { action, .. } => Some(action),
            other => other.key(),
        }
    }
}

impl Condition {
    /// Whether the condition holds for the key's current value.
    /// Numbers compare by value, so `1` equals `1.0`. A missing value
    /// equals nothing.
    pub fn holds(&self, current: Option<&Value>) -> bool {
        let equal = |expected: &Value| current.is_some_and(|value| same_value(value, expected));
        match &self.test {
            Test::Is(expected) => equal(expected),
            Test::IsNot(expected) => !equal(expected),
        }
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

impl ValueFormat {
    /// The text a slider shows for `value`.
    pub fn display(&self, value: f64) -> String {
        let fixed = self
            .labels
            .iter()
            .find(|(number, _)| number.trim().parse::<f64>() == Ok(value));
        if let Some((_, text)) = fixed {
            return text.clone();
        }

        let number = format_number(value);
        let unit = if value == 1.0 {
            self.unit.as_deref()
        } else {
            self.plural.as_deref().or(self.unit.as_deref())
        };
        match unit {
            Some(unit) => format!("{number} {unit}"),
            None => number,
        }
    }
}

/// Whole numbers without a fraction (`30`, not `30.0`).
pub(crate) fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

// =========================================================
// Namespace
//
// Validation needs to know which keys exist, what their defaults
// are, which shortcuts there are and which call names a page may
// use. Gadget pages answer that from the manifest (or the native
// gadget's declarations) through `GadgetNamespace`; host pages bring
// their own implementation over the host's key table.
// =========================================================

/// Shortcut items store their value under this prefix plus the
/// shortcut id.
pub const SHORTCUT_KEY_PREFIX: &str = "shortcut.";

pub trait PageNamespace {
    /// The default of `key`, or `None` when the key is not declared.
    fn default_value(&self, key: &str) -> Option<&Value>;

    /// Whether `key` is the settings key of a declared shortcut.
    fn is_shortcut_key(&self, key: &str) -> bool;

    /// Check a stats source or action name.
    fn check_call(&self, name: &str) -> Result<(), CallProblem>;
}

/// The namespace of one gadget: its `[settings]` defaults and its
/// `[shortcuts]` ids, or a native gadget's equivalents.
#[derive(Debug, Clone, Default)]
pub struct GadgetNamespace {
    defaults: HashMap<String, Value>,
    shortcut_ids: BTreeSet<String>,
}

impl GadgetNamespace {
    pub fn new(
        defaults: HashMap<String, Value>,
        shortcut_ids: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            defaults,
            shortcut_ids: shortcut_ids.into_iter().collect(),
        }
    }
}

impl PageNamespace for GadgetNamespace {
    fn default_value(&self, key: &str) -> Option<&Value> {
        self.defaults.get(key)
    }

    fn is_shortcut_key(&self, key: &str) -> bool {
        key.strip_prefix(SHORTCUT_KEY_PREFIX)
            .is_some_and(|id| self.shortcut_ids.contains(id))
    }

    fn check_call(&self, name: &str) -> Result<(), CallProblem> {
        match crate::validate_entry_id("settings item", name) {
            Ok(()) => Ok(()),
            Err(_) => Err(CallProblem::InvalidId {
                name: name.to_string(),
            }),
        }
    }
}

// =========================================================
// Validation
// =========================================================

impl SettingsPage {
    /// Check the page against `namespace`. The first problem found
    /// comes back with the section and the item it sits in.
    pub fn validate(&self, namespace: &dyn PageNamespace) -> Result<(), SettingsPageError> {
        if self.sections.is_empty() {
            return Err(SettingsPageError::new(
                PageLocation::Page,
                PageProblem::NoSections,
            ));
        }

        // Keys seen so far, with where they were first used, so a
        // second use can point at the first.
        let mut used_keys: HashMap<&str, PageLocation> = HashMap::new();
        // Ids of stats and action items, which a gadget answers by name.
        let mut used_ids: HashMap<&str, PageLocation> = HashMap::new();

        for (section_index, section) in self.sections.iter().enumerate() {
            let title = section.title.as_deref();
            let section_at = PageLocation::section(section_index, title);
            if let Some(title) = title {
                non_empty(Field::Title, title)
                    .map_err(|problem| SettingsPageError::new(section_at.clone(), problem))?;
            }
            if section.items.is_empty() {
                return Err(SettingsPageError::new(section_at, PageProblem::NoItems));
            }

            for (item_index, item) in section.items.iter().enumerate() {
                let at = PageLocation::item(
                    section_index,
                    title,
                    item_index,
                    Some(item.type_name()),
                    item.handle(),
                );
                validate_item(item, namespace)
                    .map_err(|problem| SettingsPageError::new(at.clone(), problem))?;

                if let Some(key) = item.key() {
                    if let Some(first) = used_keys.get(key) {
                        return Err(SettingsPageError::new(
                            at,
                            PageProblem::DuplicateKey {
                                key: key.to_string(),
                                first: Box::new(first.clone()),
                            },
                        ));
                    }
                    used_keys.insert(key, at.clone());
                }

                let id = match item {
                    Item::Stats { source, .. } => Some(source.as_str()),
                    Item::Action { action, .. } => Some(action.as_str()),
                    _ => None,
                };
                if let Some(id) = id {
                    if let Some(first) = used_ids.get(id) {
                        return Err(SettingsPageError::new(
                            at,
                            PageProblem::DuplicateItemId {
                                id: id.to_string(),
                                first: Box::new(first.clone()),
                            },
                        ));
                    }
                    used_ids.insert(id, at);
                }
            }
        }
        Ok(())
    }
}

fn validate_item(item: &Item, namespace: &dyn PageNamespace) -> Result<(), PageProblem> {
    match item {
        Item::Toggle {
            key,
            label,
            description,
            enabled_when,
        } => {
            texts(label, description.as_deref())?;
            let default = declared(namespace, key)?;
            if !default.is_boolean() {
                return Err(wrong_default(key, default, "a boolean"));
            }
            conditions(enabled_when, namespace)
        }

        Item::Slider {
            key,
            label,
            description,
            min,
            max,
            step,
            integer,
            format,
            enabled_when,
        } => {
            texts(label, description.as_deref())?;
            let default = number_default(namespace, key, *integer)?;
            for (name, value) in [("min", *min), ("max", *max), ("step", *step)] {
                finite(name, value)?;
                if *integer {
                    whole(name, value)?;
                }
            }
            if min >= max {
                return Err(PageProblem::MinNotBelowMax {
                    min: *min,
                    max: *max,
                });
            }
            if *step <= 0.0 {
                return Err(PageProblem::StepNotPositive { step: *step });
            }
            within(default, Some(*min), Some(*max))?;
            value_format(format, *min, *max)?;
            conditions(enabled_when, namespace)
        }

        Item::Number {
            key,
            label,
            description,
            min,
            max,
            integer,
            enabled_when,
        } => {
            texts(label, description.as_deref())?;
            let default = number_default(namespace, key, *integer)?;
            for (name, value) in [("min", *min), ("max", *max)] {
                if let Some(value) = value {
                    finite(name, value)?;
                    if *integer {
                        whole(name, value)?;
                    }
                }
            }
            if let (Some(min), Some(max)) = (min, max)
                && min > max
            {
                return Err(PageProblem::MinAboveMax {
                    min: *min,
                    max: *max,
                });
            }
            within(default, *min, *max)?;
            conditions(enabled_when, namespace)
        }

        Item::Text {
            key,
            label,
            description,
            placeholder,
            secret: _,
            enabled_when,
        } => {
            texts(label, description.as_deref())?;
            if let Some(placeholder) = placeholder {
                non_empty(Field::Placeholder, placeholder)?;
            }
            let default = declared(namespace, key)?;
            if !default.is_string() {
                return Err(wrong_default(key, default, "a string"));
            }
            conditions(enabled_when, namespace)
        }

        Item::Choice {
            key,
            label,
            description,
            options,
            enabled_when,
        } => {
            texts(label, description.as_deref())?;
            if options.len() < 2 {
                return Err(PageProblem::TooFewOptions {
                    found: options.len(),
                });
            }
            let mut values = BTreeSet::new();
            for option in options {
                non_empty(Field::OptionValue, &option.value)?;
                non_empty(Field::OptionLabel, &option.label)?;
                if !values.insert(option.value.as_str()) {
                    return Err(PageProblem::DuplicateOption {
                        value: option.value.clone(),
                    });
                }
            }
            let default = declared(namespace, key)?;
            match default.as_str() {
                Some(chosen) if values.contains(chosen) => {}
                Some(_) => {
                    return Err(PageProblem::DefaultNotAnOption {
                        key: key.clone(),
                        default: default.clone(),
                    });
                }
                None => return Err(wrong_default(key, default, "a string")),
            }
            conditions(enabled_when, namespace)
        }

        Item::Shortcut {
            key,
            label,
            description,
        } => {
            texts(label, description.as_deref())?;
            if !namespace.is_shortcut_key(key) {
                return Err(PageProblem::NotAShortcut { key: key.clone() });
            }
            Ok(())
        }

        Item::Stats {
            label,
            source,
            refresh: _,
        } => {
            if let Some(label) = label {
                non_empty(Field::Label, label)?;
            }
            call(source, namespace)
        }

        Item::Action {
            label,
            description,
            action,
            style: _,
            button,
            confirm,
            enabled_when,
        } => {
            texts(label, description.as_deref())?;
            if let Some(button) = button {
                non_empty(Field::Button, button)?;
            }
            if let Some(confirm) = confirm {
                non_empty(Field::Confirm, confirm)?;
            }
            call(action, namespace)?;
            conditions(enabled_when, namespace)
        }

        Item::Note { text, link } => {
            non_empty(Field::Text, text)?;
            if let Some(link) = link {
                non_empty(Field::LinkLabel, &link.label)?;
                web_url(&link.url)?;
            }
            Ok(())
        }
    }
}

// ---------------------------------------------------------
// Rules shared by several item types
// ---------------------------------------------------------

fn non_empty(field: Field, value: &str) -> Result<(), PageProblem> {
    if value.trim().is_empty() {
        return Err(PageProblem::Empty { field });
    }
    Ok(())
}

fn texts(label: &str, description: Option<&str>) -> Result<(), PageProblem> {
    non_empty(Field::Label, label)?;
    if let Some(description) = description {
        non_empty(Field::Description, description)?;
    }
    Ok(())
}

fn declared<'a>(namespace: &'a dyn PageNamespace, key: &str) -> Result<&'a Value, PageProblem> {
    namespace
        .default_value(key)
        .ok_or_else(|| PageProblem::UndeclaredKey {
            key: key.to_string(),
        })
}

fn wrong_default(key: &str, default: &Value, expected: &'static str) -> PageProblem {
    PageProblem::WrongDefaultType {
        key: key.to_string(),
        default: default.clone(),
        expected,
    }
}

/// The default of a slider or number key as a number. `integer` and
/// the default's JSON type must agree, or the item would write a type
/// the default did not have.
fn number_default(
    namespace: &dyn PageNamespace,
    key: &str,
    integer: bool,
) -> Result<f64, PageProblem> {
    let default = declared(namespace, key)?;
    let Some(number) = default.as_f64() else {
        return Err(wrong_default(key, default, "a number"));
    };
    let default_is_integer = default.is_i64() || default.is_u64();
    match (integer, default_is_integer) {
        (true, false) => Err(PageProblem::IntegerDefaultRequired {
            key: key.to_string(),
            default: default.clone(),
        }),
        (false, true) => Err(PageProblem::FloatDefaultRequired {
            key: key.to_string(),
            default: default.clone(),
        }),
        _ => Ok(number),
    }
}

fn finite(name: &'static str, value: f64) -> Result<(), PageProblem> {
    if !value.is_finite() {
        return Err(PageProblem::NotFinite { name });
    }
    Ok(())
}

fn whole(name: &'static str, value: f64) -> Result<(), PageProblem> {
    if value.fract() != 0.0 {
        return Err(PageProblem::NotWhole { name, value });
    }
    Ok(())
}

fn within(value: f64, min: Option<f64>, max: Option<f64>) -> Result<(), PageProblem> {
    let below = min.is_some_and(|min| value < min);
    let above = max.is_some_and(|max| value > max);
    if below || above {
        return Err(PageProblem::DefaultOutsideBounds {
            default: value,
            min,
            max,
        });
    }
    Ok(())
}

fn value_format(format: &ValueFormat, min: f64, max: f64) -> Result<(), PageProblem> {
    if let Some(unit) = &format.unit {
        non_empty(Field::FormatUnit, unit)?;
    }
    if let Some(plural) = &format.plural {
        non_empty(Field::FormatPlural, plural)?;
    }
    for (number, text) in &format.labels {
        let value = number
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(|| PageProblem::LabelKeyNotANumber {
                number: number.clone(),
            })?;
        if value < min || value > max {
            return Err(PageProblem::LabelKeyOutsideBounds {
                number: number.clone(),
                min,
                max,
            });
        }
        non_empty(Field::FormatLabel(number.clone()), text)?;
    }
    Ok(())
}

fn conditions(conditions: &[Condition], namespace: &dyn PageNamespace) -> Result<(), PageProblem> {
    for condition in conditions {
        let key = &condition.key;
        let default =
            namespace
                .default_value(key)
                .ok_or_else(|| PageProblem::UndeclaredConditionKey {
                    key: key.to_string(),
                })?;
        let (test, expected) = match &condition.test {
            Test::Is(value) => ("is", value),
            Test::IsNot(value) => ("is-not", value),
        };
        let Some(kind) = scalar_kind(expected) else {
            return Err(PageProblem::ConditionNotScalar {
                test,
                expected: expected.clone(),
            });
        };
        if scalar_kind(default) != Some(kind) {
            return Err(PageProblem::ConditionKindMismatch(Box::new(KindMismatch {
                test,
                expected: expected.clone(),
                kind,
                key: key.to_string(),
                default: default.clone(),
            })));
        }
    }
    Ok(())
}

fn scalar_kind(value: &Value) -> Option<&'static str> {
    match value {
        Value::Bool(_) => Some("boolean"),
        Value::Number(_) => Some("number"),
        Value::String(_) => Some("string"),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn call(name: &str, namespace: &dyn PageNamespace) -> Result<(), PageProblem> {
    non_empty(Field::Id, name)?;
    Ok(namespace.check_call(name)?)
}

fn web_url(raw: &str) -> Result<(), PageProblem> {
    let is_web = url::Url::parse(raw)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some());
    if !is_web {
        return Err(PageProblem::NotAWebUrl {
            url: raw.to_string(),
        });
    }
    Ok(())
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A gadget with one key of each default type and one shortcut.
    fn namespace() -> GadgetNamespace {
        let defaults = [
            ("historyEnabled", json!(true)),
            ("retentionDays", json!(30)),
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
            key: "retentionDays".into(),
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
        edited(toggle("historyEnabled"), |item| {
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
                        toggle("historyEnabled"),
                        slider(),
                        number(Some(0.0), Some(1.0)),
                        edited(text(), |item| {
                            if let Item::Text { enabled_when, .. } = item {
                                *enabled_when = vec![is("historyEnabled", json!(true))];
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
                    items: vec![toggle("historyEnabled")],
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
                items: vec![toggle("historyEnabled")],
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
                    items: vec![toggle("historyEnabled")],
                },
                Section {
                    title: Some("B".into()),
                    items: vec![stats("stats"), toggle("historyEnabled")],
                },
            ],
        };
        let error = page
            .validate(&namespace())
            .expect_err("duplicate key")
            .to_string();
        assert_eq!(
            error,
            "section 2 \"B\", item 2 (toggle \"historyEnabled\"): key \"historyEnabled\" \
             is already used by section 1 \"A\", item 1 (toggle \"historyEnabled\")"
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
            problem(toggle("retentionDays")),
            "section 1 \"Main\", item 1 (toggle \"retentionDays\"): \
             default 30 of key \"retentionDays\" must be a boolean"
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
                *key = "retentionDays".into();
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
                *key = "retentionDays".into();
            }
        });
        assert_eq!(
            problem(integer_default),
            "section 1 \"Main\", item 1 (number \"retentionDays\"): default 30 of key \
             \"retentionDays\" is an integer, but the item stores floats"
        );
    }

    #[test]
    fn text_needs_a_string_default() {
        let item = edited(text(), |item| {
            if let Item::Text { key, .. } = item {
                *key = "historyEnabled".into();
            }
        });
        assert!(problem(item).ends_with("default true of key \"historyEnabled\" must be a string"));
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
                *key = "retentionDays".into();
            }
        });
        assert!(problem(item).ends_with("default 30 of key \"retentionDays\" must be a string"));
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
            "section 1 \"Main\", item 1 (slider \"retentionDays\"): \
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
            problem(item)
                .ends_with("step 0.5 must be a whole number, since the default is an integer")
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
            problem(with_labels(&[("365", " ")]))
                .ends_with("format.labels \"365\" must not be empty")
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
            problem(number(None, Some(0.25)))
                .ends_with("default 0.5 is outside min none and max 0.25")
        );
        page_of(vec![number(None, None)])
            .validate(&namespace())
            .expect("a number item needs no bounds");
    }

    #[test]
    fn integer_number_needs_whole_bounds() {
        let item = Item::Number {
            key: "retentionDays".into(),
            label: "Days".into(),
            description: None,
            min: Some(0.5),
            max: None,
            integer: true,
            enabled_when: vec![],
        };
        assert!(
            problem(item)
                .ends_with("min 0.5 must be a whole number, since the default is an integer")
        );
    }

    // =====================================================
    // Choice options
    // =====================================================

    #[test]
    fn choice_needs_two_options() {
        assert!(
            problem(choice(&["full"])).ends_with("a choice needs at least two options, found 1")
        );
    }

    #[test]
    fn choice_option_values_are_unique() {
        assert!(
            problem(choice(&["full", "off", "full"]))
                .ends_with("option value \"full\" appears twice")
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
            is("retentionDays", json!("30")),
        ]));
        assert!(
            error.ends_with(
                "enabled-when is \"30\" is a string, but the default of \"retentionDays\" is 30"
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
        let on = is("historyEnabled", json!(true));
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

        let one = is("retentionDays", json!(1));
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
        let condition = is("historyEnabled", json!(true));
        let cases = [
            (
                toggle_when(vec![condition.clone()]),
                "toggle",
                Some("historyEnabled"),
                1,
            ),
            (slider(), "slider", Some("retentionDays"), 0),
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
}
