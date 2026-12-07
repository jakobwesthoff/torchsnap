// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Settings pages as data (ADR 15).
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
    /// A tree of primitives the gadget's view `view` draws and updates
    /// while the page is shown. Its actions reach the gadget as the
    /// commands of that view, not as settings actions.
    View {
        label: Option<String>,
        /// The view's name, as the gadget reports it.
        view: String,
    },
    Note {
        text: String,
        link: Option<Link>,
    },
    /// A file the user picks with the system's file panel. The host
    /// copies it into the gadget's data directory and writes the setting
    /// `key`: the empty string while no file is chosen (the key's default,
    /// which the manifest must declare so), then a record of the pick. No
    /// other item and no gadget writes that key.
    File {
        key: String,
        label: String,
        description: Option<String>,
        /// The caption of the button. The host shows "Choose File…" without
        /// one.
        button: Option<String>,
        /// The extensions a pick may have, lowercase and without a dot. The
        /// last extension of the file's name counts, so `words.txt.gz` has
        /// `gz`.
        extensions: Vec<String>,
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
            Item::View { .. } => "view",
            Item::Note { .. } => "note",
            Item::File { .. } => "file",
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
            | Item::Shortcut { key, .. }
            | Item::File { key, .. } => Some(key),
            Item::Stats { .. } | Item::Action { .. } | Item::View { .. } | Item::Note { .. } => {
                None
            }
        }
    }

    /// Whether a `file` item takes a file of this name: the last extension
    /// of the name is one the item lists, whatever its case. A name with no
    /// extension, and any other kind of item, take none.
    pub fn accepts_file_name(&self, name: &str) -> bool {
        let Item::File { extensions, .. } = self else {
            return false;
        };
        std::path::Path::new(name)
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(|extension| {
                extensions
                    .iter()
                    .any(|listed| listed.eq_ignore_ascii_case(extension))
            })
    }

    pub fn enabled_when(&self) -> &[Condition] {
        match self {
            Item::Toggle { enabled_when, .. }
            | Item::Slider { enabled_when, .. }
            | Item::Number { enabled_when, .. }
            | Item::Text { enabled_when, .. }
            | Item::Choice { enabled_when, .. }
            | Item::Action { enabled_when, .. } => enabled_when,
            Item::Shortcut { .. }
            | Item::Stats { .. }
            | Item::View { .. }
            | Item::Note { .. }
            | Item::File { .. } => &[],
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
            Item::View { view, .. } => Some(view),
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
        // Views the page shows. Each gets one session, so a view shows
        // once.
        let mut used_views: HashMap<&str, PageLocation> = HashMap::new();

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

                if let Item::View { view, .. } = item {
                    if let Some(first) = used_views.get(view.as_str()) {
                        return Err(SettingsPageError::new(
                            at,
                            PageProblem::DuplicateView {
                                view: view.clone(),
                                first: Box::new(first.clone()),
                            },
                        ));
                    }
                    used_views.insert(view, at.clone());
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

        Item::View { label, view } => {
            if let Some(label) = label {
                non_empty(Field::Label, label)?;
            }
            if crate::validate_entry_id("view name", view).is_err() {
                return Err(PageProblem::InvalidViewName { name: view.clone() });
            }
            Ok(())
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

        Item::File {
            key,
            label,
            description,
            button,
            extensions,
        } => {
            texts(label, description.as_deref())?;
            if let Some(button) = button {
                non_empty(Field::Button, button)?;
            }
            // The host names the copy of the file after the key.
            let plain = !key.starts_with('.')
                && !key.is_empty()
                && key
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
            if !plain {
                return Err(PageProblem::BadFileKey { key: key.clone() });
            }
            let default = declared(namespace, key)?;
            if default.as_str() != Some("") {
                return Err(wrong_default(
                    key,
                    default,
                    "an empty string, which stands for no file",
                ));
            }
            file_extensions(extensions)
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

/// The extensions of a file item: at least one, each lowercase letters
/// and digits, none twice.
fn file_extensions(extensions: &[String]) -> Result<(), PageProblem> {
    if extensions.is_empty() {
        return Err(PageProblem::NoExtensions);
    }
    let mut seen = BTreeSet::new();
    for extension in extensions {
        let fits = !extension.is_empty()
            && extension
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
        if !fits {
            return Err(PageProblem::BadExtension {
                extension: extension.clone(),
            });
        }
        if !seen.insert(extension.as_str()) {
            return Err(PageProblem::DuplicateExtension {
                extension: extension.clone(),
            });
        }
    }
    Ok(())
}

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
#[path = "page_tests.rs"]
mod tests;
