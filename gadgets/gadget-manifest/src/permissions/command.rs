// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::super::error::{ConstraintSite, PermissionError, ValueSpot};
use crate::vars::{ParseTimeResolver, PathResolver};

/// `[[permissions.command]]` rule — a single binary +
/// argv-shape pattern the gadget is permitted to invoke
/// via `command::run`.
///
/// ```toml
/// [[permissions.command]]
/// binary = "mdfind"
/// argv = [
///     { kind = "literal", value = "kMDItemContentType == 'com.apple.application-bundle'" },
/// ]
/// ```
///
/// The `binary` field is either an absolute path
/// (`"/usr/bin/mdfind"`) or a `PATH`-resolved name
/// (`"mdfind"`). Openers such as `open` and `xdg-open` (see
/// `OPENER_BINARIES`, matched by base name in any directory)
/// are rejected at manifest parse time. Gadgets wanting "open with the
/// registered application" use
/// `[permissions.opener] open-path = true` instead.
///
/// `argv` is a per-position constraint list. Each element
/// declares what kind of argv value is accepted at that
/// position. An empty `argv` list means the binary is
/// invoked with no arguments. The `rest` constraint kind
/// covers all remaining positions and may only appear at
/// the trailing position.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandPermissionDef {
    /// The binary the rule grants: an absolute path, or a bare
    /// name looked up on the child's `PATH`. Validated at
    /// manifest parse time (non-empty, no NUL bytes, no relative
    /// path with a separator, no opener).
    pub binary: String,

    /// Per-position argv constraints. Empty means the
    /// rule grants `binary` with zero arguments.
    #[serde(default)]
    pub argv: Vec<ArgvConstraint>,

    /// Root of the working directories this rule allows. A call
    /// without a `cwd` runs in the root itself; a call with one
    /// must name the root or a directory below it. Without a
    /// rule `cwd`, a call cannot choose a working directory and
    /// the program runs in an empty directory the host creates
    /// for that one spawn.
    pub cwd: Option<String>,

    /// Environment variables a call may set, each with the
    /// constraint its value must meet (the argv kinds except
    /// `rest`). A call may set no other variable.
    ///
    /// ```toml
    /// [permissions.command.env]
    /// GIT_AUTHOR_NAME = { kind = "regex", pattern = "[A-Za-z ]{1,64}" }
    /// ```
    #[serde(default)]
    pub env: BTreeMap<String, ArgvConstraint>,

    /// Hard ceiling on `command-options.timeout-ms` for
    /// invocations matching this rule. Calls that request
    /// a longer timeout are clamped down. `None` defers to
    /// the host default.
    #[serde(default, rename = "timeout-ms-max")]
    pub timeout_ms_max: Option<u32>,

    /// Hard ceiling on `command-options.max-output-bytes`
    /// for invocations matching this rule. `None` defers
    /// to the host default.
    #[serde(default, rename = "max-output-bytes")]
    pub max_output_bytes: Option<u64>,

    /// Hard ceiling on `command-options.stdin` byte length
    /// for invocations matching this rule: a call with more
    /// is refused. `None` sets no ceiling of the rule's own.
    #[serde(default, rename = "max-stdin-bytes")]
    pub max_stdin_bytes: Option<u64>,
}

/// Programs that hand their argument to whatever application is
/// registered for it. A command rule for one would let the gadget start
/// any application with any file or URL, far beyond what its argv
/// constraints show in the review.
const OPENER_BINARIES: &[&str] = &[
    "open",
    "xdg-open",
    "start",
    "kde-open",
    "kde-open5",
    "gnome-open",
    "exo-open",
    "gtk-launch",
    "mimeopen",
    "handlr",
];

/// Whether `file_name` names an opener. The comparison ignores case
/// because the default macOS file system does: `/usr/bin/OPEN` runs
/// `open`.
pub fn is_opener_name(file_name: &str) -> bool {
    OPENER_BINARIES
        .iter()
        .any(|opener| file_name.eq_ignore_ascii_case(opener))
}

impl CommandPermissionDef {
    /// Validate a single rule's argv shape and binary name.
    /// Errors include the rule index for actionable diagnostics.
    pub(super) fn validate_rule(&self, index: usize) -> Result<(), PermissionError> {
        if self.binary.is_empty() {
            return Err(PermissionError::EmptyBinary { rule: index });
        }
        if self.binary.contains('\0') {
            return Err(PermissionError::BinaryContainsNul { rule: index });
        }
        // A relative path such as `bin/tool` would be resolved against
        // the working directory, which the guest may choose, so it could
        // pick which program runs. Only `/` starts an absolute path.
        let is_bare_name =
            !self.binary.contains(['/', '\\']) && self.binary != "." && self.binary != "..";
        if !(self.binary.starts_with('/') || is_bare_name) {
            return Err(PermissionError::BinaryNeitherAbsoluteNorBare {
                rule: index,
                binary: self.binary.clone(),
            });
        }
        // The base name decides, so `/usr/bin/open` and a copy of it in
        // another directory are both refused. A link to an opener under
        // another name passes here; the command capability checks the
        // program the name resolves to before each call.
        let base_name = self.binary.rsplit('/').next().unwrap_or(&self.binary);
        if is_opener_name(base_name) {
            return Err(PermissionError::OpenerBinary {
                rule: index,
                binary: self.binary.clone(),
            });
        }

        let mut saw_rest = false;
        for (argv_index, constraint) in self.argv.iter().enumerate() {
            if saw_rest {
                return Err(PermissionError::ArgvAfterRest {
                    rule: index,
                    position: argv_index,
                });
            }
            validate_argv_constraint(
                constraint,
                &ConstraintSite::Argv {
                    rule: index,
                    index: argv_index,
                },
                false,
            )?;
            validate_argv_location(constraint, index, argv_index)?;
            if matches!(constraint, ArgvConstraint::Rest { .. }) {
                saw_rest = true;
            }
        }

        if let Some(cwd) = &self.cwd {
            validate_rule_root(
                cwd,
                index,
                ValueSpot::WorkingDirectory,
                ValueUse::Configuration,
            )?;
        }

        for (key, constraint) in &self.env {
            validate_env_declaration(key, constraint, index)?;
        }

        // A zero ceiling clamps every call to nothing: no time to run,
        // no output kept, no stdin accepted. Leave the key out to use
        // the host default instead.
        let ceilings = [
            ("timeout-ms-max", self.timeout_ms_max.map(u64::from)),
            ("max-output-bytes", self.max_output_bytes),
            ("max-stdin-bytes", self.max_stdin_bytes),
        ];
        for (field, value) in ceilings {
            if value == Some(0) {
                return Err(PermissionError::ZeroCeiling { rule: index, field });
            }
        }

        Ok(())
    }
}

/// Reject any pair of `[[permissions.command]]` rules whose
/// `(binary, argv-shape)` could both accept the same call.
/// Forces unambiguous manifests so a permission decision can
/// never silently depend on rule ordering at runtime.
///
/// Detection is conservative: when constraints are not
/// computable as a set (`glob`, `regex`, `path-under`,
/// pre-substitution variable references), the helper
/// assumes overlap. False positives force authors to
/// differentiate via positions that *are* computable
/// (`binary`, `literal`, `enum`, length, `rest` placement).
/// This is the safe direction — better to ask authors to
/// be more specific than to silently merge two rules at
/// runtime.
pub(super) fn validate_rules(rules: &[CommandPermissionDef]) -> Result<(), PermissionError> {
    for (index, rule) in rules.iter().enumerate() {
        rule.validate_rule(index)?;
    }
    detect_command_rule_overlap(rules)
}

/// The glob of a `glob` argv constraint: `*` and `?` stay within one
/// path segment and `**` crosses segments. The manifest check and the
/// matcher both build it here, so a pattern that parses at install
/// time means the same at run time.
///
/// Without the separator rule a pattern such as `refs/heads/*` would
/// also accept `refs/heads/a/../../etc`, wider than an author who writes
/// a rule for one segment means.
pub fn argv_glob(pattern: &str) -> Result<globset::Glob, globset::Error> {
    globset::GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
}

/// The regex of a `regex` argv constraint, which has to match the whole
/// argument. The manifest check and the matcher both build it here.
///
/// The pattern has to compile alone as well. Otherwise `log)|(?:x` would
/// close the group around it, and only its two halves would be anchored.
pub fn argv_regex(pattern: &str) -> Result<regex::Regex, regex::Error> {
    regex::Regex::new(pattern)?;
    regex::Regex::new(&format!("^(?:{pattern})$"))
}

/// One per-position argv constraint. Internally tagged via
/// the `kind` discriminator.
///
/// Constraint kinds:
///
/// - `literal`     — exact byte match against `value`.
/// - `enum`        — argv element must equal one of `values`.
/// - `glob`        — argv element must match `pattern` as a glob, see
///   [`argv_glob`].
/// - `regex`       — argv element must match `pattern` as a whole, see
///   [`argv_regex`].
/// - `path-under`  — argv element parses as an absolute path that
///   canonicalizes under `root`. `root` may use the
///   substitution variables `${gadget-data}`,
///   `${gadget-archive}`, `${home}`, `${xdg-config}`,
///   `${xdg-data}`.
/// - `any-string`  — argv element accepted unconditionally.
/// - `rest`        — applies `constraint` to every remaining argv
///   element. May only appear at the trailing position.
#[derive(Debug, Clone, Deserialize)]
// `schema_tests` serializes each variant to compare its keys with the schema.
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ArgvConstraint {
    Literal {
        value: String,
    },
    Enum {
        values: Vec<String>,
    },
    Glob {
        pattern: String,
    },
    Regex {
        pattern: String,
    },
    #[serde(rename = "path-under")]
    PathUnder {
        root: String,
    },
    #[serde(deserialize_with = "no_further_keys")]
    AnyString,
    Rest {
        constraint: Box<ArgvConstraint>,
    },
}

/// Refuses every key beside `kind`. Serde's `deny_unknown_fields` does not
/// reach a variant without fields.
fn no_further_keys<'de, D>(deserializer: D) -> Result<(), D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct NoKeys {}

    NoKeys::deserialize(deserializer).map(|NoKeys {}| ())
}

// Substitution variables recognized in `literal`, `enum`,
// `path-under`, and per-rule `cwd` fields are validated via
// `crate::vars::ParseTimeResolver` and resolved at runtime
// through `crate::vars::PathResolver` implementations.

// =========================================================
// Internal validators
// =========================================================

/// What a rule value is for, which decides the variables naming areas
/// the gadget can write that it may not contain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueUse {
    /// A working directory or an environment value: neither
    /// `${gadget-data}` nor the gadget's package `${gadget-archive}`.
    Configuration,
    /// A program argument: not `${gadget-data}`. Arguments may name
    /// files in the package, such as a script a granted interpreter
    /// runs; the review shows them as written.
    Argument,
}

/// Reject a value that names a directory the gadget can write through
/// a variable. Parsing cannot know where the other variables resolve;
/// the host checks the resolved values when it loads the gadget.
fn reject_writable_variables(
    value: &str,
    rule_index: usize,
    spot: &ValueSpot,
    use_: ValueUse,
) -> Result<(), PermissionError> {
    let variables: &[&'static str] = match use_ {
        ValueUse::Configuration => &["${gadget-data}", "${gadget-archive}"],
        ValueUse::Argument => &["${gadget-data}"],
    };
    if let Some(variable) = variables.iter().find(|variable| value.contains(**variable)) {
        return Err(PermissionError::WritableVariable {
            rule: rule_index,
            spot: spot.clone(),
            value: value.to_string(),
            variable,
        });
    }
    Ok(())
}

/// Parse-time checks of a fixed (`literal` or `enum`) value: no
/// variable naming an area the gadget can write, and no `..` in a path
/// inside it, so the path means the same before and after symlinks
/// are resolved.
fn validate_fixed_value_location(
    value: &str,
    rule_index: usize,
    spot: &ValueSpot,
    use_: ValueUse,
) -> Result<(), PermissionError> {
    reject_writable_variables(value, rule_index, spot, use_)?;
    for token in path_tokens(value) {
        if token.split('/').any(|segment| segment == "..") {
            return Err(PermissionError::ParentSegmentInValue {
                rule: rule_index,
                spot: spot.clone(),
                value: value.to_string(),
            });
        }
    }
    Ok(())
}

/// The location checks of one argv constraint, `rest` unwrapped.
fn validate_argv_location(
    constraint: &ArgvConstraint,
    rule_index: usize,
    argv_index: usize,
) -> Result<(), PermissionError> {
    let spot = ValueSpot::Argument(argv_index);
    match constraint {
        ArgvConstraint::Rest { constraint } => {
            validate_argv_location(constraint, rule_index, argv_index)
        }
        ArgvConstraint::PathUnder { root } => validate_rule_root(
            root,
            rule_index,
            ValueSpot::ArgumentRoot(argv_index),
            ValueUse::Argument,
        ),
        ArgvConstraint::Literal { value } => {
            validate_fixed_value_location(value, rule_index, &spot, ValueUse::Argument)
        }
        ArgvConstraint::Enum { values } => values.iter().try_for_each(|value| {
            validate_fixed_value_location(value, rule_index, &spot, ValueUse::Argument)
        }),
        ArgvConstraint::Glob { .. } | ArgvConstraint::Regex { .. } | ArgvConstraint::AnyString => {
            Ok(())
        }
    }
}

/// Parse-time checks of a directory a rule names as a root: it must
/// be non-empty, start with `/` or a `${...}` variable (every variable
/// resolves to an absolute directory), and contain no `..` segment, so
/// the root means the same before and after symlinks are resolved.
///
/// Only `/`-anchored paths with `/` separators are accepted.
fn validate_rule_root(
    root: &str,
    rule_index: usize,
    spot: ValueSpot,
    use_: ValueUse,
) -> Result<(), PermissionError> {
    reject_writable_variables(root, rule_index, &spot, use_)?;
    if root.is_empty() {
        return Err(PermissionError::EmptyRoot {
            rule: rule_index,
            spot,
        });
    }
    if !(root.starts_with('/') || root.starts_with("${")) {
        return Err(PermissionError::RootNotAbsolute {
            rule: rule_index,
            spot,
            root: root.to_string(),
        });
    }
    if root.split('/').any(|segment| segment == "..") {
        return Err(PermissionError::ParentSegmentInRoot {
            rule: rule_index,
            spot,
            root: root.to_string(),
        });
    }
    ParseTimeResolver
        .validate_variable_references(root)
        .map_err(|source| PermissionError::UnknownVariableInRoot {
            rule: rule_index,
            spot,
            source,
        })
}

/// Reject any pair of rules for the same binary whose argv
/// shapes could both accept the same call.
fn detect_command_rule_overlap(rules: &[CommandPermissionDef]) -> Result<(), PermissionError> {
    for i in 0..rules.len() {
        for j in (i + 1)..rules.len() {
            if rules[i].binary != rules[j].binary {
                continue;
            }
            if argv_shapes_can_overlap(&rules[i].argv, &rules[j].argv) {
                return Err(PermissionError::OverlappingRules {
                    first: i,
                    second: j,
                    binary: rules[i].binary.clone(),
                });
            }
        }
    }
    Ok(())
}

/// Can two argv-shape vectors both accept the same argv
/// tuple? Used by [`detect_command_rule_overlap`].
///
/// Both shapes may end in a `Rest` constraint, which acts
/// as "every remaining position must match this inner
/// constraint". The function unwraps `Rest`s and walks the
/// fixed prefixes against each other; tail handling differs
/// by whether one or both shapes carry a `Rest`.
fn argv_shapes_can_overlap(a: &[ArgvConstraint], b: &[ArgvConstraint]) -> bool {
    let a_has_rest = matches!(a.last(), Some(ArgvConstraint::Rest { .. }));
    let b_has_rest = matches!(b.last(), Some(ArgvConstraint::Rest { .. }));

    let a_prefix_len = if a_has_rest { a.len() - 1 } else { a.len() };
    let b_prefix_len = if b_has_rest { b.len() - 1 } else { b.len() };

    match (a_has_rest, b_has_rest) {
        (false, false) => {
            // Both fixed length. Lengths must match exactly,
            // then per-position constraints must overlap.
            if a.len() != b.len() {
                return false;
            }
            a.iter()
                .zip(b.iter())
                .all(|(ca, cb)| position_overlaps(ca, cb))
        }
        (true, false) => fixed_compatible_with_rest_rule(b, a),
        (false, true) => fixed_compatible_with_rest_rule(a, b),
        (true, true) => {
            // Both shapes carry a `Rest`. The fixed prefixes
            // must overlap up to the shorter prefix length;
            // beyond that, each rule's `Rest` constraint
            // must accept the other rule's still-fixed
            // positions. The empty-tail case (no further
            // args) is trivially compatible.
            let min_prefix = a_prefix_len.min(b_prefix_len);
            for i in 0..min_prefix {
                if !position_overlaps(&a[i], &b[i]) {
                    return false;
                }
            }
            if a_prefix_len > min_prefix {
                let b_rest_inner = unwrap_rest(&b[b_prefix_len]);
                for c in &a[min_prefix..a_prefix_len] {
                    if !position_overlaps(c, b_rest_inner) {
                        return false;
                    }
                }
            }
            if b_prefix_len > min_prefix {
                let a_rest_inner = unwrap_rest(&a[a_prefix_len]);
                for c in &b[min_prefix..b_prefix_len] {
                    if !position_overlaps(c, a_rest_inner) {
                        return false;
                    }
                }
            }
            true
        }
    }
}

/// Check whether a fixed-length rule's argv could be
/// accepted by a rule that ends in `Rest`. The fixed rule
/// must be at least as long as the rest-rule's prefix, the
/// shared prefix must overlap pairwise, and every
/// remaining fixed position must overlap with the
/// rest-rule's inner constraint.
fn fixed_compatible_with_rest_rule(fixed: &[ArgvConstraint], rest_rule: &[ArgvConstraint]) -> bool {
    let rest_prefix_len = rest_rule.len() - 1;
    if fixed.len() < rest_prefix_len {
        return false;
    }
    for i in 0..rest_prefix_len {
        if !position_overlaps(&fixed[i], &rest_rule[i]) {
            return false;
        }
    }
    let rest_inner = unwrap_rest(&rest_rule[rest_prefix_len]);
    for c in &fixed[rest_prefix_len..] {
        if !position_overlaps(c, rest_inner) {
            return false;
        }
    }
    true
}

fn unwrap_rest(constraint: &ArgvConstraint) -> &ArgvConstraint {
    match constraint {
        ArgvConstraint::Rest { constraint } => constraint.as_ref(),
        _ => unreachable!("caller must pass a Rest constraint"),
    }
}

/// Per-position constraint compatibility — does there
/// exist any string accepted by both `a` and `b`?
///
/// Computable cases (`literal`, `enum`, `any-string`)
/// resolve precisely. Pattern-style constraints (`glob`,
/// `regex`, `path-under`) cannot be compared as
/// computable string sets without compilation and a string
/// solver — the helper conservatively returns `true` for
/// any pair involving them. This produces false positives,
/// but that is the safe direction: authors are forced to
/// differentiate via the *computable* positions in their
/// rule, which is exactly the kind of clarity overlap
/// detection is meant to enforce.
fn position_overlaps(a: &ArgvConstraint, b: &ArgvConstraint) -> bool {
    use ArgvConstraint::*;
    match (a, b) {
        (AnyString, _) | (_, AnyString) => true,
        (Literal { value: va }, Literal { value: vb }) => va == vb,
        (Literal { value: v }, Enum { values }) | (Enum { values }, Literal { value: v }) => {
            values.contains(v)
        }
        (Enum { values: va }, Enum { values: vb }) => va.iter().any(|v| vb.contains(v)),
        // Pattern-style constraints — conservatively true.
        (Glob { .. } | Regex { .. } | PathUnder { .. }, _)
        | (_, Glob { .. } | Regex { .. } | PathUnder { .. }) => true,
        // `Rest` lives only at the trailing position and is
        // unwrapped by callers before reaching here.
        (Rest { .. }, _) | (_, Rest { .. }) => {
            unreachable!("Rest constraints are unwrapped before per-position comparison")
        }
    }
}

/// Validate a single `[[permissions.command]]` rule's
/// shape. Errors are reported with the rule index so a
/// manifest with multiple rules can pinpoint the offender.
///
/// Validation only — no resolution or compilation. Variable
/// references are recognized but not substituted; regex and
/// glob patterns are compile-tested but the compiled form is
/// discarded (the matcher recompiles when it builds its
/// compiled rule set).
fn validate_argv_constraint(
    constraint: &ArgvConstraint,
    site: &ConstraintSite,
    nested_in_rest: bool,
) -> Result<(), PermissionError> {
    let unknown_variable = |part: &'static str| {
        let site = site.clone();
        move |source| PermissionError::UnknownVariable { site, part, source }
    };
    match constraint {
        ArgvConstraint::Literal { value } => {
            ParseTimeResolver
                .validate_variable_references(value)
                .map_err(unknown_variable("value"))?;
        }
        ArgvConstraint::Enum { values } => {
            if values.is_empty() {
                return Err(PermissionError::EmptyEnum { site: site.clone() });
            }
            for v in values {
                ParseTimeResolver
                    .validate_variable_references(v)
                    .map_err(unknown_variable("values"))?;
            }
        }
        ArgvConstraint::Glob { pattern } => {
            if pattern.is_empty() {
                return Err(PermissionError::EmptyGlob { site: site.clone() });
            }
            // Same builder the matcher uses, so a pattern that parses
            // here also compiles there.
            argv_glob(pattern).map_err(|source| PermissionError::GlobDoesNotCompile {
                site: site.clone(),
                pattern: pattern.clone(),
                source,
            })?;
        }
        ArgvConstraint::Regex { pattern } => {
            argv_regex(pattern).map_err(|source| PermissionError::RegexDoesNotCompile {
                site: site.clone(),
                pattern: pattern.clone(),
                source,
            })?;
        }
        ArgvConstraint::PathUnder { root } => {
            if root.is_empty() {
                return Err(PermissionError::EmptyPathUnderRoot { site: site.clone() });
            }
            ParseTimeResolver
                .validate_variable_references(root)
                .map_err(unknown_variable("root"))?;
        }
        ArgvConstraint::AnyString => {}
        ArgvConstraint::Rest { constraint } => {
            if nested_in_rest {
                return Err(PermissionError::NestedRest { site: site.clone() });
            }
            validate_argv_constraint(constraint, site, true)?;
        }
    }
    Ok(())
}

// =========================================================
// Declared environment
// =========================================================

/// Keys a rule can never declare, compared case-insensitively. They
/// make a program load or run other code: the dynamic loader, `PATH`
/// lookups, interpreter startup hooks, the modules of GTK, GIO, Qt,
/// GStreamer, glibc and OpenSSL, and programs a tool starts on its own
/// (pagers, editors, ssh, askpass helpers, git config from the
/// environment). `HOME` and `TMPDIR` are the spawn's own empty
/// directories; declaring them would undo that. The session keys are the
/// ones Torchsnap passes to the program on Linux, which no rule may
/// override. The list is defense in
/// depth on top of declared, reviewed keys, not the guarantee.
const REJECTED_ENV_KEYS: &[&str] = &[
    "PATH",
    "HOME",
    "TMPDIR",
    "NODE_OPTIONS",
    "NODE_PATH",
    "PYTHONPATH",
    "PYTHONSTARTUP",
    "PYTHONHOME",
    "PERL5LIB",
    "PERL5OPT",
    "RUBYOPT",
    "RUBYLIB",
    "JAVA_TOOL_OPTIONS",
    "BASH_ENV",
    "ENV",
    "IFS",
    "ZDOTDIR",
    "PROMPT_COMMAND",
    "SHELL",
    "PAGER",
    "LESSOPEN",
    "EDITOR",
    "VISUAL",
    "BROWSER",
    "SSH_ASKPASS",
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_EXTERNAL_DIFF",
    "GIT_PAGER",
    "GIT_EDITOR",
    "GIT_SEQUENCE_EDITOR",
    "GIT_ASKPASS",
    "GIT_PROXY_COMMAND",
    "GIT_EXEC_PATH",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GTK_MODULES",
    "GTK3_MODULES",
    "GTK_PATH",
    "GIO_EXTRA_MODULES",
    "GIO_MODULE_DIR",
    "QT_PLUGIN_PATH",
    "QT_QPA_PLATFORM_PLUGIN_PATH",
    "GST_PLUGIN_PATH",
    "GST_PLUGIN_SYSTEM_PATH",
    "GCONV_PATH",
    "OPENSSL_CONF",
    "OPENSSL_ENGINES",
    "OPENSSL_MODULES",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
];

/// Key prefixes a rule can never declare, compared case-insensitively.
/// `DYLD_` is the macOS dynamic loader and `LD_` the Linux one.
/// `GIT_CONFIG_KEY_<n>` and `GIT_CONFIG_VALUE_<n>` set git configuration
/// such as `core.pager`, and `npm_config_*` sets npm's.
const REJECTED_ENV_KEY_PREFIXES: &[&str] = &[
    "LD_",
    "DYLD_",
    "GIT_CONFIG_KEY_",
    "GIT_CONFIG_VALUE_",
    "NPM_CONFIG_",
];

/// Parse-time checks of one `[permissions.command.env]` entry.
fn validate_env_declaration(
    key: &str,
    constraint: &ArgvConstraint,
    rule_index: usize,
) -> Result<(), PermissionError> {
    let site = ConstraintSite::Env {
        rule: rule_index,
        key: key.to_string(),
    };
    if key.is_empty() {
        return Err(PermissionError::EmptyEnvName { rule: rule_index });
    }
    if key.contains('\0') {
        return Err(PermissionError::EnvNameContainsNul {
            rule: rule_index,
            key: key.to_string(),
        });
    }
    if key.contains('=') {
        return Err(PermissionError::EnvNameContainsEquals {
            rule: rule_index,
            key: key.to_string(),
        });
    }
    let upper = key.to_ascii_uppercase();
    if REJECTED_ENV_KEYS.contains(&upper.as_str())
        || REJECTED_ENV_KEY_PREFIXES
            .iter()
            .any(|prefix| upper.starts_with(prefix))
    {
        return Err(PermissionError::EnvKeyRejected {
            rule: rule_index,
            key: key.to_string(),
        });
    }

    let value_spot = ValueSpot::EnvValue(key.to_string());
    match constraint {
        ArgvConstraint::Rest { .. } => {
            return Err(PermissionError::EnvValueIsRest {
                rule: rule_index,
                key: key.to_string(),
            });
        }
        ArgvConstraint::PathUnder { root } => {
            validate_rule_root(
                root,
                rule_index,
                ValueSpot::EnvRoot(key.to_string()),
                ValueUse::Configuration,
            )?;
        }
        ArgvConstraint::Literal { value } => {
            validate_fixed_env_value(value, rule_index, key)?;
            validate_fixed_value_location(value, rule_index, &value_spot, ValueUse::Configuration)?;
        }
        ArgvConstraint::Enum { values } => {
            for value in values {
                validate_fixed_env_value(value, rule_index, key)?;
                validate_fixed_value_location(
                    value,
                    rule_index,
                    &value_spot,
                    ValueUse::Configuration,
                )?;
            }
        }
        ArgvConstraint::Glob { .. } | ArgvConstraint::Regex { .. } | ArgvConstraint::AnyString => {}
    }
    validate_argv_constraint(constraint, &site, false)
}

/// A fixed env value names a path only absolutely: a relative path
/// would be resolved against whatever directory the program runs in.
/// The value is checked part by part, so a path inside a list or after
/// `--option=` counts too. A URL with a scheme other than `file`
/// names no file.
fn validate_fixed_env_value(
    value: &str,
    rule_index: usize,
    key: &str,
) -> Result<(), PermissionError> {
    let is_absolute = |word: &str| word.starts_with('/') || word.starts_with("${");
    for part in list_parts(value) {
        // A space may belong to a path, as in `/Library/Application Support`,
        // so what follows an absolute path in its part counts as its rest.
        let relative = part
            .split_ascii_whitespace()
            .take_while(|word| !is_absolute(word))
            .find(|word| word.contains('/'));
        if let Some(token) = relative {
            return Err(PermissionError::EnvValueHasRelativePath {
                rule: rule_index,
                key: key.to_string(),
                value: value.to_string(),
                token: token.to_string(),
            });
        }
    }
    Ok(())
}

/// The words of `value` that may be paths or pieces of one: its
/// [`list_parts`] split at whitespace.
fn path_tokens(value: &str) -> impl Iterator<Item = &str> {
    list_parts(value)
        .into_iter()
        .flat_map(str::split_ascii_whitespace)
}

/// The parts of `value` between the separators lists and options use (`:`,
/// `;`, `,`, `=`). A `file://` URL contributes its path; a URL of any other
/// scheme contributes nothing.
///
/// Splitting at `:` fits Unix path lists but would cut a Windows drive
/// letter off its path.
fn list_parts(value: &str) -> Vec<&str> {
    if let Some((scheme, rest)) = value.split_once("://")
        && !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return if scheme.eq_ignore_ascii_case("file") {
            vec![rest]
        } else {
            Vec::new()
        };
    }
    value.split([':', ';', ',', '=']).collect()
}

#[cfg(test)]
#[path = "command_tests.rs"]
mod tests;
