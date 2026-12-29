// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a manifest validator reports: the problem together with where
//! in the manifest it sits.
//!
//! The location is part of the error's own message, so the text of the
//! error that sits at the root of a gadget's load failure already tells
//! the author which rule or entry to fix. A foreign cause (a regex that
//! does not compile, a URL that does not parse) is the error's
//! `source`, never part of its message.

use std::fmt;

use super::api::ApiParseError;
use crate::chain::Cause;
use crate::page::SettingsPageError;
use crate::vars::{ResolveError, VariableError};

/// Why a manifest is rejected. Each variant words only its own part;
/// the problem a page or a permission carries is its source, and
/// `located` finds the whole of it for a reader.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("invalid manifest")]
    NotToml {
        #[source]
        source: toml::de::Error,
    },
    #[error(
        "`[gadget] api` is missing: it names the gadget API the component was built for, \
         `cargo torchsnap build` writes it into the manifest"
    )]
    MissingApi,
    #[error("invalid manifest")]
    InvalidApi {
        #[source]
        source: ApiParseError,
    },
    #[error("invalid `gadget.version`: `{found}` is not a semantic version such as `1.2.0`")]
    InvalidVersion {
        found: String,
        #[source]
        source: semver::Error,
    },
    #[error(
        "`[gadget] prefixes` is gone from the manifest: list the prefixes in the gadget's code \
         (`Gadget::PREFIXES`)"
    )]
    PrefixesMoved,
    #[error(transparent)]
    Permission(#[from] PermissionError),
    #[error(
        "`[schedules]` and `[[tasks]]` are gone from the manifest: a gadget does periodic work \
         with `Sub::every` in its `subscriptions`"
    )]
    PeriodicWorkMoved,
    #[error(transparent)]
    EntryId(#[from] EntryIdError),
    #[error("invalid {field}")]
    InvalidPath {
        field: ManifestPath,
        #[source]
        source: Cause,
    },
    #[error(transparent)]
    MaxSize(#[from] crate::storage::MaxSizeError),
    #[error("invalid settings page")]
    InvalidSettingsPage {
        #[from]
        source: SettingsPageError,
    },
}

impl ManifestError {
    /// A path field the path guard rejected, with the guard's reason.
    pub(super) fn invalid_path(field: ManifestPath, source: anyhow::Error) -> Self {
        Self::InvalidPath {
            field,
            source: source.into(),
        }
    }
}

/// A path field of the manifest that the path guard rejects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestPath {
    GadgetWasm,
    GadgetIcon,
    SqlMigration(String),
}

impl fmt::Display for ManifestPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GadgetWasm => f.write_str("`gadget.wasm`"),
            Self::GadgetIcon => f.write_str("`gadget.icon`"),
            Self::SqlMigration(path) => write!(f, "`storage.sql.migrations` entry `{path}`"),
        }
    }
}

/// An id of a shortcut, a settings page item or a view that the id rule
/// refuses. The rule is the one of gadget ids: lowercase ASCII letters,
/// digits and hyphens between them, not empty.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{kind} id `{id}` is not valid: use lowercase letters, digits and hyphens between them")]
pub struct EntryIdError {
    /// What the id names, as the text words it: `schedule`, `shortcut`,
    /// `settings item`, `view`.
    pub kind: String,
    pub id: String,
}

/// A gadget id the manifest cannot use.
///
/// `suggestion` is the id the author most likely meant, which the message
/// names when there is one ([`GadgetIdError::suggest`]).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GadgetIdError {
    #[error("gadget id must not be empty")]
    Empty,
    #[error("gadget id `{id}` must not start or end with a hyphen{}", use_instead(.suggestion))]
    HyphenAtEdge {
        id: String,
        suggestion: Option<String>,
    },
    #[error(
        "gadget id `{id}` contains invalid character `{character}`: only lowercase letters, \
         digits and hyphens are allowed{}",
        use_instead(.suggestion)
    )]
    InvalidCharacter {
        id: String,
        character: char,
        suggestion: Option<String>,
    },
}

impl GadgetIdError {
    /// The id `id` most likely meant: accents and ligatures folded to
    /// plain letters (`plügin` to `plugin`, `ﬁ` to `fi`), lowercase, every
    /// character still outside `a-z0-9-` a hyphen, no hyphen at either
    /// end. Runs of hyphens stay, as an id may hold them. `None` when
    /// nothing is left.
    pub fn suggest(id: &str) -> Option<String> {
        use unicode_normalization::UnicodeNormalization as _;
        use unicode_normalization::char::is_combining_mark;

        let mapped: String = id
            .nfkd()
            .filter(|c| !is_combining_mark(*c))
            .map(|c| c.to_ascii_lowercase())
            .map(|c| {
                if c.is_ascii_lowercase() || c.is_ascii_digit() {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let trimmed = mapped.trim_matches('-');
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }
}

/// The end of a refusal that names the id to use instead, if any.
fn use_instead(suggestion: &Option<String>) -> String {
    suggestion
        .as_deref()
        .map(|id| format!(", use `{id}`"))
        .unwrap_or_default()
}

/// A `[permissions]` entry that fails validation. Every variant names
/// the rule or entry it belongs to.
///
/// The wording of the commands' messages comes in three families
/// (`` `[[permissions.command]]` rule N ``, `Command rule N:` and
/// `rule N <where>`). Gadget authors search for these texts, so each
/// variant keeps the family it always had.
#[derive(Debug, thiserror::Error)]
pub enum PermissionError {
    // ----- `[[permissions.command]]`: the rule ------------------------
    #[error("`[[permissions.command]]` rule {rule} has empty `binary`")]
    EmptyBinary { rule: usize },
    #[error("`[[permissions.command]]` rule {rule} `binary` contains a NUL byte")]
    BinaryContainsNul { rule: usize },
    #[error(
        "Command rule {rule}: the binary \"{binary}\" must be an absolute path or a bare \
         program name"
    )]
    BinaryNeitherAbsoluteNorBare { rule: usize, binary: String },
    #[error(
        "Command rule {rule}: the binary \"{binary}\" is an opener, which starts whatever \
         application is registered for its argument; use `[permissions.opener] open-path = true` \
         instead"
    )]
    OpenerBinary { rule: usize, binary: String },
    #[error(
        "`[[permissions.command]]` rule {rule} declares an argv constraint at position \
         {position} after a `rest` constraint \u{2014} `rest` must be the trailing position"
    )]
    ArgvAfterRest { rule: usize, position: usize },
    #[error(
        "`[[permissions.command]]` rule {rule} `{field}` is 0, which allows no invocation to \
         succeed; use a positive limit or remove the key"
    )]
    ZeroCeiling { rule: usize, field: &'static str },
    #[error(
        "`[[permissions.command]]` rules {first} and {second} both grant `{binary}` and accept \
         potentially-overlapping argv shapes \u{2014} split or merge them so each invocation \
         matches exactly one rule"
    )]
    OverlappingRules {
        first: usize,
        second: usize,
        binary: String,
    },

    // ----- `[[permissions.command]]`: one constraint ------------------
    #[error("{site}.{part}")]
    UnknownVariable {
        site: ConstraintSite,
        /// The constraint field that holds the reference: `value`,
        /// `values` or `root`.
        part: &'static str,
        #[source]
        source: VariableError,
    },
    #[error("{site} `enum` constraint has empty `values` list")]
    EmptyEnum { site: ConstraintSite },
    #[error("{site} `glob` constraint has empty `pattern`")]
    EmptyGlob { site: ConstraintSite },
    #[error("{site} `glob` pattern `{pattern}` does not compile")]
    GlobDoesNotCompile {
        site: ConstraintSite,
        pattern: String,
        #[source]
        source: globset::Error,
    },
    #[error("{site} `regex` pattern `{pattern}` does not compile")]
    RegexDoesNotCompile {
        site: ConstraintSite,
        pattern: String,
        #[source]
        source: regex::Error,
    },
    #[error("{site} `path-under` constraint has empty `root`")]
    EmptyPathUnderRoot { site: ConstraintSite },
    #[error(
        "{site} declares a `rest` constraint nested inside another `rest` \u{2014} `rest` may \
         only appear at the top level"
    )]
    NestedRest { site: ConstraintSite },

    // ----- `[[permissions.command]]`: where a value points ------------
    #[error(
        "Command rule {rule}: {spot} \"{value}\" uses {variable}, an area the gadget can write"
    )]
    WritableVariable {
        rule: usize,
        spot: ValueSpot,
        value: String,
        variable: &'static str,
    },
    #[error("Command rule {rule}: {spot} \"{value}\" contains a path with \"..\"")]
    ParentSegmentInValue {
        rule: usize,
        spot: ValueSpot,
        value: String,
    },
    #[error("Command rule {rule}: {spot} is empty")]
    EmptyRoot { rule: usize, spot: ValueSpot },
    #[error(
        "Command rule {rule}: {spot} \"{root}\" is not absolute; start it with / or a ${{...}} \
         variable"
    )]
    RootNotAbsolute {
        rule: usize,
        spot: ValueSpot,
        root: String,
    },
    #[error("Command rule {rule}: {spot} \"{root}\" contains \"..\"")]
    ParentSegmentInRoot {
        rule: usize,
        spot: ValueSpot,
        root: String,
    },
    #[error("rule {rule} {spot}")]
    UnknownVariableInRoot {
        rule: usize,
        spot: ValueSpot,
        #[source]
        source: VariableError,
    },

    // ----- `[[permissions.command]]`: environment ---------------------
    #[error("Command rule {rule}: an environment variable has an empty name")]
    EmptyEnvName { rule: usize },
    #[error("Command rule {rule}: the environment variable name \"{key}\" contains a NUL byte")]
    EnvNameContainsNul { rule: usize, key: String },
    #[error("Command rule {rule}: the environment variable name \"{key}\" contains \"=\"")]
    EnvNameContainsEquals { rule: usize, key: String },
    #[error(
        "Command rule {rule}: the environment variable {key} cannot be declared, since it \
         makes the program load or run other code"
    )]
    EnvKeyRejected { rule: usize, key: String },
    #[error("Command rule {rule}: rest is not a value constraint, as used for {key}")]
    EnvValueIsRest { rule: usize, key: String },
    #[error(
        "Command rule {rule}: environment variable {key}: the value \"{value}\" contains the \
         relative path \"{token}\"; use an absolute path or a ${{...}} variable"
    )]
    EnvValueHasRelativePath {
        rule: usize,
        key: String,
        value: String,
        token: String,
    },

    // ----- `[permissions.filesystem]` ---------------------------------
    #[error(
        "`[permissions.filesystem]` grants nothing: add a `read` pattern, set `pick = true` or \
         remove the section"
    )]
    NothingGranted,
    #[error(
        "`[permissions.filesystem]` read[{index}]: empty pattern; remove the entry or supply a \
         real path"
    )]
    EmptyReadPattern { index: usize },
    #[error(
        "`[permissions.filesystem]` read[{index}]: pattern `{pattern}` is not absolute; start it \
         with `/` or a `${{...}}` variable"
    )]
    ReadPatternNotAbsolute { index: usize, pattern: String },
    #[error(
        "`[permissions.filesystem]` read[{index}]: pattern `{pattern}` contains a `..` \
         traversal segment; declare absolute paths only"
    )]
    ReadPatternTraversal { index: usize, pattern: String },
    #[error("permissions.filesystem.read[{index}]")]
    UnknownVariableInReadPattern {
        index: usize,
        #[source]
        source: VariableError,
    },

    // ----- `[permissions.filesystem]`, compiled when the gadget loads -
    #[error("`[permissions.filesystem]` pattern `{pattern}` substitution failed")]
    PatternSubstitutionFailed {
        pattern: String,
        #[source]
        source: ResolveError,
    },
    #[error(
        "`[permissions.filesystem]` pattern `{pattern}` uses unsupported glob metacharacter \
         `{character}`; only `*` (single segment) and `**` (multi-segment) are accepted"
    )]
    UnsupportedGlobCharacter { pattern: String, character: char },
    #[error(
        "`[permissions.filesystem]` pattern `{pattern}` (resolved to `{resolved}`) is not a \
         valid glob"
    )]
    PatternNotAGlob {
        pattern: String,
        resolved: String,
        #[source]
        source: globset::Error,
    },

    // ----- `[permissions.http]` ---------------------------------------
    #[error(
        "`[permissions.http]` declared with an empty `origins` list \u{2014} either add at least \
         one origin (or `\"*\"`) or remove the section"
    )]
    EmptyOrigins,
    #[error("`[permissions.http]` origin `{origin}` is not a valid URL")]
    OriginNotAUrl {
        origin: String,
        #[source]
        source: url::ParseError,
    },
    #[error(
        "`[permissions.http]` origin `{origin}` has no scheme and host; write an origin such as \
         `https://api.example.com`"
    )]
    OriginWithoutHost { origin: String },
    #[error(
        "`[permissions.http]` origin `{origin}` has a path, query or fragment; an origin grants \
         its whole host, so write only scheme, host and port"
    )]
    OriginWithPath { origin: String },
    #[error(
        "`[permissions.http]` declared with an empty `local-network` list; list the origins \
         whose names may resolve to the local network, or remove the key"
    )]
    EmptyLocalNetwork,
    #[error(
        "`[permissions.http]` `local-network` cannot hold `\"*\"`; list each origin on the local \
         network"
    )]
    LocalNetworkWildcard,
    #[error(
        "`[permissions.http]` `local-network` origin `{origin}` is not in `origins`; list it \
         there too"
    )]
    LocalNetworkNotInOrigins { origin: String },

    // ----- `[permissions.opener]` -------------------------------------
    #[error(
        "`[permissions.opener]` declared without granting any capability \u{2014} add at least \
         one scheme or set `open-path` / `reveal-path` to `true`"
    )]
    OpenerGrantsNothing,
    #[error(
        "`[permissions.opener]` schemes[{index}]: `{scheme}` is not a valid URL scheme; write \
         the bare name, such as `https`"
    )]
    InvalidScheme { index: usize, scheme: String },
    #[error(
        "`[permissions.opener]` schemes[{index}]: `*` is not accepted; list each scheme the \
         gadget opens, such as `https` and `mailto`"
    )]
    SchemeWildcard { index: usize },
    #[error(
        "`[permissions.opener]` schemes[{index}]: `{scheme}` is not accepted; open a file by \
         its path with `open-path`"
    )]
    FileScheme { index: usize, scheme: String },
}

/// Where in a command rule a constraint sits: an argv position or the
/// value of a declared environment variable. It words the front of the
/// constraint messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstraintSite {
    Argv { rule: usize, index: usize },
    Env { rule: usize, key: String },
}

impl fmt::Display for ConstraintSite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Argv { rule, index } => write!(f, "rule {rule} argv[{index}]"),
            Self::Env { rule, key } => {
                write!(f, "Command rule {rule}: environment variable {key}")
            }
        }
    }
}

/// The value of a command rule a location check names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueSpot {
    WorkingDirectory,
    Argument(usize),
    ArgumentRoot(usize),
    EnvValue(String),
    EnvRoot(String),
}

impl fmt::Display for ValueSpot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkingDirectory => f.write_str("the working directory"),
            Self::Argument(index) => write!(f, "argument {index}"),
            Self::ArgumentRoot(index) => write!(f, "the path-under root of argument {index}"),
            Self::EnvValue(key) => write!(f, "the value of {key}"),
            Self::EnvRoot(key) => write!(f, "the path-under root of {key}"),
        }
    }
}
