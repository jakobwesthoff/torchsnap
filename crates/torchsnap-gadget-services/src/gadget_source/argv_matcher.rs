// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Argv Matcher
//
// Security-critical core of the `command` host capability.
// Pure module — no wasmtime, no tokio, no I/O beyond what
// `path_safety::canonical_under_root` performs internally
// for `path-under` constraints.
//
// Two phases:
//
// 1. **Compile**: take the raw `[[permissions.command]]`
//    rules from the manifest plus a `PathContext` (resolved
//    paths for the substitution variables), substitute
//    variables, compile regex/glob patterns, and produce a
//    `Vec<CompiledCommandRule>` ready for runtime
//    evaluation.
//
// 2. **Match**: given an observed `(binary, argv)` from a
//    `command::run` call, walk the compiled rules and find
//    the (single) rule that accepts it. Manifest-time
//    overlap detection guarantees at most one rule
//    matches, so the matcher returns the first hit.
//
// The matcher is a pure function: no caching, no
// allocation beyond what `Result<&CompiledCommandRule, _>`
// requires.
// =========================================================

use std::path::{Path, PathBuf};

use regex::Regex;
use thiserror::Error;

use super::path_safety::{self, PathError};
use torchsnap_base::paths::{PathResolver, ResolveError};
use torchsnap_gadget_manifest::permissions::argv_glob;
use torchsnap_gadget_manifest::{ArgvConstraint, CommandPermissionDef};

// =========================================================
// Compiled rule representation
// =========================================================

/// One per-position constraint, in compiled form.
/// Variants mirror [`ArgvConstraint`] but carry compiled
/// forms (substituted strings, anchored `Regex`, compiled
/// `globset::GlobMatcher`, resolved `PathBuf` root) so the
/// matcher does no work beyond the actual comparison.
#[derive(Debug)]
pub enum CompiledArgvConstraint {
    Literal(String),
    Enum(Vec<String>),
    Glob(globset::GlobMatcher),
    Regex(Regex),
    PathUnder(PathBuf),
    AnyString,
    Rest(Box<CompiledArgvConstraint>),
}

/// One `[[permissions.command]]` rule, compiled.
#[derive(Debug)]
pub struct CompiledCommandRule {
    pub binary: String,
    pub argv: Vec<CompiledArgvConstraint>,
    /// The rule's `cwd` root with its variables resolved.
    pub cwd: Option<PathBuf>,
    /// The environment variables a call may set, each with the
    /// constraint its value must meet, sorted by key.
    pub env: Vec<(String, CompiledArgvConstraint)>,
    /// The rule's own ceilings on a call it lets through.
    pub bounds: RuleBounds,
}

/// The ceilings a command rule puts on the calls it lets through, below the
/// host's own. `None` leaves the host's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuleBounds {
    pub timeout_ms_max: Option<u32>,
    pub max_output_bytes: Option<u64>,
    pub max_stdin_bytes: Option<u64>,
}

// =========================================================
// Errors
// =========================================================

#[derive(Debug, Error)]
pub enum CompileError {
    #[error("rule {rule_index} {field}")]
    Resolve {
        rule_index: usize,
        field: String,
        #[source]
        source: ResolveError,
    },
    #[error("rule {rule_index} {position} regex `{pattern}` failed to compile")]
    Regex {
        rule_index: usize,
        position: String,
        pattern: String,
        #[source]
        source: regex::Error,
    },
    #[error("rule {rule_index} {position} glob `{pattern}` failed to compile")]
    Glob {
        rule_index: usize,
        position: String,
        pattern: String,
        #[source]
        source: globset::Error,
    },
}

#[derive(Debug, Error)]
pub enum MatchError {
    /// No declared rule accepts the observed `(binary, argv)`.
    /// The string is the binary name; the argv list is
    /// available on the host side for diagnostic logging if
    /// desired.
    #[error("no `[[permissions.command]]` rule accepts `{0}`")]
    NoMatchingRule(String),
}

// =========================================================
// Compile
// =========================================================

/// Compile a single raw `[[permissions.command]]` rule
/// against the provided [`PathResolver`]. Variables in
/// `literal`, `enum` value, and `path-under` root are
/// substituted; regex and glob patterns are compiled. The
/// resulting [`CompiledCommandRule`] is ready for runtime
/// evaluation.
pub fn compile_rule(
    raw: &CommandPermissionDef,
    rule_index: usize,
    resolver: &impl PathResolver,
) -> Result<CompiledCommandRule, CompileError> {
    let argv = raw
        .argv
        .iter()
        .enumerate()
        .map(|(argv_index, c)| {
            compile_constraint(c, rule_index, &format!("argv[{argv_index}]"), resolver)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let cwd = raw
        .cwd
        .as_deref()
        .map(|root| {
            resolver
                .substitute_variables(root)
                .map(PathBuf::from)
                .map_err(|e| CompileError::Resolve {
                    rule_index,
                    field: "cwd".to_string(),
                    source: e,
                })
        })
        .transpose()?;

    let env = raw
        .env
        .iter()
        .map(|(key, constraint)| {
            compile_constraint(constraint, rule_index, &format!("env `{key}`"), resolver)
                .map(|compiled| (key.clone(), compiled))
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(CompiledCommandRule {
        binary: raw.binary.clone(),
        argv,
        cwd,
        env,
        bounds: RuleBounds {
            timeout_ms_max: raw.timeout_ms_max,
            max_output_bytes: raw.max_output_bytes,
            max_stdin_bytes: raw.max_stdin_bytes,
        },
    })
}

fn compile_constraint(
    constraint: &ArgvConstraint,
    rule_index: usize,
    position: &str,
    resolver: &impl PathResolver,
) -> Result<CompiledArgvConstraint, CompileError> {
    match constraint {
        ArgvConstraint::Literal { value } => {
            let resolved =
                resolver
                    .substitute_variables(value)
                    .map_err(|e| CompileError::Resolve {
                        rule_index,
                        field: format!("{position}.value"),
                        source: e,
                    })?;
            Ok(CompiledArgvConstraint::Literal(resolved))
        }
        ArgvConstraint::Enum { values } => {
            let resolved = values
                .iter()
                .map(|v| {
                    resolver
                        .substitute_variables(v)
                        .map_err(|e| CompileError::Resolve {
                            rule_index,
                            field: format!("{position}.values"),
                            source: e,
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(CompiledArgvConstraint::Enum(resolved))
        }
        ArgvConstraint::Glob { pattern } => {
            let glob = argv_glob(pattern).map_err(|e| CompileError::Glob {
                rule_index,
                position: position.to_string(),
                pattern: pattern.clone(),
                source: e,
            })?;
            Ok(CompiledArgvConstraint::Glob(glob.compile_matcher()))
        }
        ArgvConstraint::Regex { pattern } => {
            // Anchor the user pattern. The manifest validator
            // already compile-checks the same anchored form,
            // so this should always succeed — but if globset
            // and regex disagree on what is valid we surface
            // the runtime error rather than panicking.
            let anchored = format!("^(?:{pattern})$");
            let compiled = Regex::new(&anchored).map_err(|e| CompileError::Regex {
                rule_index,
                position: position.to_string(),
                pattern: pattern.clone(),
                source: e,
            })?;
            Ok(CompiledArgvConstraint::Regex(compiled))
        }
        ArgvConstraint::PathUnder { root } => {
            let resolved =
                resolver
                    .substitute_variables(root)
                    .map_err(|e| CompileError::Resolve {
                        rule_index,
                        field: format!("{position}.root"),
                        source: e,
                    })?;
            Ok(CompiledArgvConstraint::PathUnder(PathBuf::from(resolved)))
        }
        ArgvConstraint::AnyString => Ok(CompiledArgvConstraint::AnyString),
        ArgvConstraint::Rest { constraint } => {
            // The manifest validator rejects nested `Rest`,
            // so the inner constraint here is never another
            // `Rest`. Compile recursively to keep the type
            // shape consistent.
            let inner = compile_constraint(constraint, rule_index, position, resolver)?;
            Ok(CompiledArgvConstraint::Rest(Box::new(inner)))
        }
    }
}

// =========================================================
// Match
// =========================================================

/// Given a set of compiled rules and the observed
/// `(binary, argv)`, return the first rule that accepts
/// the call. Manifest-time overlap detection guarantees at
/// most one rule will match; this function does not check
/// that invariant at runtime.
///
/// Returns `Err(NoMatchingRule)` when no rule accepts the
/// call. The rule set may be empty (deny by default).
pub fn matches<'r>(
    rules: &'r [CompiledCommandRule],
    binary: &str,
    argv: &[String],
) -> Result<&'r CompiledCommandRule, MatchError> {
    for rule in rules {
        if rule.binary == binary && argv_satisfies_rule(&rule.argv, argv) {
            return Ok(rule);
        }
    }
    Err(MatchError::NoMatchingRule(binary.to_string()))
}

/// The positions in `argv` that `rule`'s `path-under` constraints
/// accepted, each with the root of its constraint, for the checks the
/// caller makes beyond the root. `rule` must be the rule [`matches()`]
/// returned for `argv`.
pub fn path_under_arguments<'a>(
    rule: &'a CompiledCommandRule,
    argv: &[String],
) -> Vec<(usize, &'a Path)> {
    let rest = match rule.argv.last() {
        Some(CompiledArgvConstraint::Rest(inner)) => Some(inner.as_ref()),
        _ => None,
    };
    let prefix_len = rule.argv.len() - usize::from(rest.is_some());
    (0..argv.len())
        .filter_map(|index| {
            let constraint = if index < prefix_len {
                Some(&rule.argv[index])
            } else {
                rest
            };
            match constraint {
                Some(CompiledArgvConstraint::PathUnder(root)) => Some((index, root.as_path())),
                _ => None,
            }
        })
        .collect()
}

fn argv_satisfies_rule(rule_argv: &[CompiledArgvConstraint], argv: &[String]) -> bool {
    let has_rest = matches!(rule_argv.last(), Some(CompiledArgvConstraint::Rest(_)));
    let prefix_len = if has_rest {
        rule_argv.len() - 1
    } else {
        rule_argv.len()
    };

    if has_rest {
        if argv.len() < prefix_len {
            return false;
        }
    } else if argv.len() != prefix_len {
        return false;
    }

    for (i, c) in rule_argv[..prefix_len].iter().enumerate() {
        if !position_matches(c, &argv[i]) {
            return false;
        }
    }

    if has_rest {
        let CompiledArgvConstraint::Rest(inner) = &rule_argv[prefix_len] else {
            unreachable!("guard above");
        };
        for arg in &argv[prefix_len..] {
            if !position_matches(inner, arg) {
                return false;
            }
        }
    }

    true
}

/// Whether `value` meets one compiled constraint, as an argv position
/// would. Env values use the same constraint vocabulary.
pub fn value_matches(constraint: &CompiledArgvConstraint, value: &str) -> bool {
    position_matches(constraint, value)
}

fn position_matches(constraint: &CompiledArgvConstraint, arg: &str) -> bool {
    match constraint {
        CompiledArgvConstraint::Literal(v) => v == arg,
        CompiledArgvConstraint::Enum(values) => values.iter().any(|v| v == arg),
        CompiledArgvConstraint::Glob(matcher) => matcher.is_match(arg),
        CompiledArgvConstraint::Regex(re) => re.is_match(arg),
        CompiledArgvConstraint::PathUnder(root) => {
            // Plugins must pass absolute paths for
            // path-under to evaluate. A relative path is a
            // mismatch (not an error) — a different rule
            // could still accept the call, so the matcher
            // simply returns false here.
            let candidate = Path::new(arg);
            // The program receives the argument as written, and the
            // kernel resolves `link/..` against the link's target where
            // the check below resolves it lexically, so `..` never
            // matches.
            if !candidate.is_absolute()
                || candidate
                    .components()
                    .any(|component| component == std::path::Component::ParentDir)
            {
                return false;
            }
            match path_safety::canonical_under_root(candidate, root) {
                Ok(_) => true,
                Err(PathError::EscapesRoot { .. })
                | Err(PathError::DanglingSymlink(_))
                | Err(PathError::CandidateCanonicalize(_))
                | Err(PathError::CandidateNotAbsolute(_))
                | Err(PathError::RootNotAbsolute(_))
                | Err(PathError::RootCanonicalize { .. }) => false,
            }
        }
        CompiledArgvConstraint::AnyString => true,
        CompiledArgvConstraint::Rest(_) => {
            unreachable!("Rest constraints are handled by argv_satisfies_rule directly")
        }
    }
}

#[cfg(test)]
#[path = "argv_matcher_tests.rs"]
mod tests;
