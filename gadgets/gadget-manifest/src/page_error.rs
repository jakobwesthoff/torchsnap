// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What reading or checking a settings page reports: the problem and
//! where on the page it sits.
//!
//! The messages use the manifest's field names (`enabled-when`,
//! `id`), since gadget authors are the ones who read them, and
//! each variant keeps the exact wording the page validator always had.

use std::fmt;

use serde_json::Value;

use super::page::format_number;

/// A problem on a settings page and its place. Boxed, because the
/// problem and the place together are larger than a result should
/// carry on every validation step.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsPageError(Box<Located>);

#[derive(Debug, Clone, PartialEq)]
struct Located {
    at: PageLocation,
    problem: PageProblem,
}

impl SettingsPageError {
    pub fn new(at: PageLocation, problem: PageProblem) -> Self {
        Self(Box::new(Located { at, problem }))
    }

    /// The page's tables do not have its shape. `message` is the TOML
    /// parser's own.
    pub fn unreadable(message: &str) -> Self {
        Self::new(
            PageLocation::Page,
            PageProblem::Unreadable {
                message: message.to_owned(),
            },
        )
    }

    pub fn at(&self) -> &PageLocation {
        &self.0.at
    }

    pub fn problem(&self) -> &PageProblem {
        &self.0.problem
    }
}

impl fmt::Display for SettingsPageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.at() {
            PageLocation::Page => write!(f, "{}", self.problem()),
            at => write!(f, "{at}: {}", self.problem()),
        }
    }
}

impl std::error::Error for SettingsPageError {}

/// Where a problem sits, as validation messages name it:
/// `section 2 "History", item 1 (slider "retention_days")`. Sections and
/// items count from 1 in the messages, in the order the page lists
/// them; the fields count from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageLocation {
    /// The page as a whole.
    Page,
    Section {
        section: usize,
        title: Option<String>,
    },
    Item {
        section: usize,
        title: Option<String>,
        item: usize,
        /// The item's type, once known. A shortcut item that names an
        /// undeclared shortcut carries the shortcut in its handle.
        type_name: Option<String>,
        handle: Option<String>,
    },
}

impl PageLocation {
    pub fn section(section: usize, title: Option<&str>) -> Self {
        Self::Section {
            section,
            title: title.map(str::to_owned),
        }
    }

    pub fn item(
        section: usize,
        title: Option<&str>,
        item: usize,
        type_name: Option<&str>,
        handle: Option<&str>,
    ) -> Self {
        Self::Item {
            section,
            title: title.map(str::to_owned),
            item,
            type_name: type_name.map(str::to_owned),
            handle: handle.map(str::to_owned),
        }
    }
}

impl fmt::Display for PageLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn section(
            f: &mut fmt::Formatter<'_>,
            section: usize,
            title: Option<&String>,
        ) -> fmt::Result {
            match title {
                Some(title) => write!(f, "section {} \"{title}\"", section + 1),
                None => write!(f, "section {}", section + 1),
            }
        }
        match self {
            Self::Page => Ok(()),
            Self::Section {
                section: index,
                title,
            } => section(f, *index, title.as_ref()),
            Self::Item {
                section: index,
                title,
                item,
                type_name,
                handle,
            } => {
                section(f, *index, title.as_ref())?;
                write!(f, ", item {}", item + 1)?;
                match (type_name, handle) {
                    (Some(type_name), Some(handle)) => write!(f, " ({type_name} \"{handle}\")"),
                    (Some(type_name), None) => write!(f, " ({type_name})"),
                    (None, _) => Ok(()),
                }
            }
        }
    }
}

/// What is wrong at a [`PageLocation`].
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PageProblem {
    // ----- reading the manifest's tables ------------------------------
    /// The `[settings-page]` tables do not have the page's shape. The
    /// text is the TOML parser's own message.
    #[error("{message}")]
    Unreadable { message: String },
    #[error("type must be a string, found {found}")]
    TypeNotAString { found: &'static str },
    #[error("the item has no type")]
    MissingType,
    #[error("unknown item type \"{name}\"")]
    UnknownItemType { name: String },
    /// The fields of an item do not fit its type. The text is the TOML
    /// parser's own message.
    #[error("{message}")]
    InvalidFields { message: String },
    #[error("shortcut \"{shortcut}\" is not declared in [shortcuts]")]
    UndeclaredShortcut { shortcut: String },
    #[error("enabled-when must list at least one condition")]
    NoConditions,
    #[error("enabled-when entries must be tables, found {found}")]
    ConditionNotATable { found: &'static str },
    #[error("enabled-when must be a table or an array of tables, found {found}")]
    ConditionsNotTables { found: &'static str },
    #[error("enabled-when: {message}")]
    InvalidConditionFields { message: String },
    #[error("enabled-when on \"{key}\" needs exactly one of is and is-not")]
    ConditionTestCount { key: String },
    #[error("enabled-when {test} on \"{key}\" must be a boolean, number or string, found {found}")]
    ConditionValueType {
        test: &'static str,
        key: String,
        found: &'static str,
    },

    // ----- structure ---------------------------------------------------
    #[error("the page has no sections")]
    NoSections,
    #[error("the section has no items")]
    NoItems,
    #[error("{field} must not be empty")]
    Empty { field: Field },
    #[error("key \"{key}\" is already used by {first}")]
    DuplicateKey {
        key: String,
        first: Box<PageLocation>,
    },
    #[error("settings item id `{id}` is used twice on the page, first by {first}")]
    DuplicateItemId {
        id: String,
        first: Box<PageLocation>,
    },

    #[error("view `{view}` is shown twice on the page, first by {first}")]
    DuplicateView {
        view: String,
        first: Box<PageLocation>,
    },
    #[error(
        "view name `{name}` is not valid: use lowercase letters, digits and hyphens between them"
    )]
    InvalidViewName { name: String },

    // ----- keys and defaults -------------------------------------------
    #[error("key \"{key}\" is not declared in [settings]")]
    UndeclaredKey { key: String },
    #[error("default {default} of key \"{key}\" must be {expected}")]
    WrongDefaultType {
        key: String,
        default: Value,
        expected: &'static str,
    },
    #[error(
        "default {default} of key \"{key}\" must be an integer, since the item stores integers"
    )]
    IntegerDefaultRequired { key: String, default: Value },
    #[error("default {default} of key \"{key}\" is an integer, but the item stores floats")]
    FloatDefaultRequired { key: String, default: Value },
    #[error("key \"{key}\" does not name a shortcut declared in [shortcuts]")]
    NotAShortcut { key: String },

    // ----- files ---------------------------------------------------------
    #[error(
        "key \"{key}\" of a file item must be letters, digits, hyphens and underscores, not \
         starting with a dot, since the copy of the file is named after it"
    )]
    BadFileKey { key: String },
    #[error("extensions must list at least one extension")]
    NoExtensions,
    #[error("extension \"{extension}\" must be lowercase letters and digits without a dot")]
    BadExtension { extension: String },
    #[error("extension \"{extension}\" appears twice")]
    DuplicateExtension { extension: String },

    // ----- numbers -------------------------------------------------------
    #[error("{name} must be a finite number")]
    NotFinite { name: &'static str },
    #[error("{name} {value} must be a whole number, since the default is an integer")]
    NotWhole { name: &'static str, value: f64 },
    #[error("min {} must be less than max {}", format_number(*.min), format_number(*.max))]
    MinNotBelowMax { min: f64, max: f64 },
    #[error("step {} must be greater than 0", format_number(*.step))]
    StepNotPositive { step: f64 },
    #[error("min {} must not be greater than max {}", format_number(*.min), format_number(*.max))]
    MinAboveMax { min: f64, max: f64 },
    #[error(
        "default {} is outside min {} and max {}",
        format_number(*.default),
        bound(*.min),
        bound(*.max)
    )]
    DefaultOutsideBounds {
        default: f64,
        min: Option<f64>,
        max: Option<f64>,
    },
    #[error("format.labels key \"{number}\" is not a number")]
    LabelKeyNotANumber { number: String },
    #[error(
        "format.labels key \"{number}\" is outside min {} and max {}",
        format_number(*.min),
        format_number(*.max)
    )]
    LabelKeyOutsideBounds { number: String, min: f64, max: f64 },

    // ----- choices -------------------------------------------------------
    #[error("a choice needs at least two options, found {found}")]
    TooFewOptions { found: usize },
    #[error("option value \"{value}\" appears twice")]
    DuplicateOption { value: String },
    #[error("default {default} of key \"{key}\" is not one of the option values")]
    DefaultNotAnOption { key: String, default: Value },

    // ----- conditions ----------------------------------------------------
    #[error("enabled-when key \"{key}\" is not declared in [settings]")]
    UndeclaredConditionKey { key: String },
    #[error("enabled-when {test} {expected} must be a boolean, number or string")]
    ConditionNotScalar { test: &'static str, expected: Value },
    #[error(
        "enabled-when {} {} is a {}, but the default of \"{}\" is {}",
        .0.test, .0.expected, .0.kind, .0.key, .0.default
    )]
    ConditionKindMismatch(Box<KindMismatch>),

    // ----- calls and links -------------------------------------------------
    #[error(transparent)]
    Call(#[from] CallProblem),
    #[error("link url \"{url}\" must be an http or https URL")]
    NotAWebUrl { url: String },
}

/// A condition whose value has another type than the key's default.
#[derive(Debug, Clone, PartialEq)]
pub struct KindMismatch {
    pub test: &'static str,
    pub expected: Value,
    pub kind: &'static str,
    pub key: String,
    pub default: Value,
}

/// The bound of a range as the messages word it.
fn bound(bound: Option<f64>) -> String {
    bound.map_or_else(|| "none".to_string(), format_number)
}

/// A stats source or action name the namespace does not accept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CallProblem {
    /// A gadget's stats and action items are named by an id that follows
    /// the id rule of shortcuts.
    #[error(
        "settings item id `{name}` is not valid: use lowercase letters, digits and hyphens \
         between them"
    )]
    InvalidId { name: String },
    /// The host's pages may call only the calls the host serves.
    #[error("no host call \"{name}\"")]
    UnknownHostCall { name: String },
}

/// The field of an item or a section a message names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    Title,
    Label,
    Description,
    Placeholder,
    OptionValue,
    OptionLabel,
    FormatUnit,
    FormatPlural,
    /// The text of the label for this key of `format.labels`.
    FormatLabel(String),
    Id,
    Text,
    LinkLabel,
    Button,
    Confirm,
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Title => f.write_str("title"),
            Self::Label => f.write_str("label"),
            Self::Description => f.write_str("description"),
            Self::Placeholder => f.write_str("placeholder"),
            Self::OptionValue => f.write_str("option value"),
            Self::OptionLabel => f.write_str("option label"),
            Self::FormatUnit => f.write_str("format.unit"),
            Self::FormatPlural => f.write_str("format.plural"),
            Self::FormatLabel(number) => write!(f, "format.labels \"{number}\""),
            Self::Id => f.write_str("id"),
            Self::Text => f.write_str("text"),
            Self::LinkLabel => f.write_str("link label"),
            Self::Button => f.write_str("button"),
            Self::Confirm => f.write_str("confirm"),
        }
    }
}
