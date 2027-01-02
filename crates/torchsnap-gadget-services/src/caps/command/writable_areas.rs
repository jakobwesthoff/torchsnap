// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The gadget's writable areas
//
// Nothing the gadget can write may be visible to a program as
// configuration. Every root a rule names, every fixed value that
// names a path, and every path a call passes is kept out of the
// areas whose files the gadget controls. A working directory or a
// path argument also may not contain such an area, since programs
// look for configuration below the directories they are given.
// =========================================================

use std::path::PathBuf;

use super::CommandCapError;
use crate::gadget_source::argv_matcher::{self, CompiledCommandRule};
use crate::gadget_source::path_safety::{Containment, lies_within};
use torchsnap_base::app_dirs::OwnDir;
use torchsnap_base::paths::PathResolver;

/// The areas whose files the gadget controls: Torchsnap's own
/// directories ([`torchsnap_base::app_dirs::AppDirs::own_dirs`]) and
/// the gadget's own package.
///
/// Each own directory holds files gadgets decide. The data directory
/// holds every gadget's `gadget-home/<id>/`, the installed packages in
/// `gadgets/` and the host's stores, which keep values gadgets set. The
/// cache directory holds the icons gadgets hand over, the log directory
/// the log file with the gadgets' records. Where these directories lie
/// is the platform's choice in `AppDirs`.
#[derive(Debug, Clone)]
pub(super) struct WritableAreas {
    pub(super) own: Vec<OwnDir>,
    /// The gadget's own package (`${gadget-archive}`). A directory for
    /// a development gadget, the archive file for an installed one.
    pub(super) package: Option<PathBuf>,
}

/// What a path is used for, which decides the areas it must avoid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    /// A working directory or an environment value: everything the
    /// gadget controls, its own package included.
    Configuration,
    /// A program argument: the own directories, except the gadget's own
    /// package, whose scripts a granted interpreter may run. The review
    /// shows such an argument as written.
    Argument,
}

impl WritableAreas {
    /// Torchsnap's `own_dirs` and the package `resolver` names as
    /// `${gadget-archive}`, when it names one.
    pub(super) fn for_gadget(own_dirs: &[OwnDir], resolver: &impl PathResolver) -> Self {
        let package = resolver
            .resolve("gadget-archive")
            .filter(|package| !package.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf);
        Self {
            own: own_dirs.to_vec(),
            package,
        }
    }

    /// Whether `path` lies in an area of `scope`.
    fn holds(&self, path: &std::path::Path, scope: Scope) -> Containment {
        let in_own = || any_inside(self.own.iter().map(|own| lies_within(path, own.path())));
        let in_package = || match &self.package {
            Some(package) => lies_within(path, package),
            None => Containment::Outside,
        };
        match scope {
            Scope::Configuration => any_inside([in_own(), in_package()]),
            Scope::Argument => match in_own() {
                Containment::Inside if in_package() == Containment::Inside => Containment::Outside,
                other => other,
            },
        }
    }

    /// Whether `path` lies in an area of `scope` or contains one.
    fn touches(&self, path: &std::path::Path, scope: Scope) -> Containment {
        let contains_own = any_inside(self.own.iter().map(|own| lies_within(own.path(), path)));
        let contains_package = match (&self.package, scope) {
            (Some(package), Scope::Configuration) => lies_within(package, path),
            _ => Containment::Outside,
        };
        any_inside([self.holds(path, scope), contains_own, contains_package])
    }

    /// `Err` with the reason when `path` lies in or contains an area of
    /// `scope`, or when that cannot be established.
    pub(super) fn deny_touching(&self, path: &std::path::Path, scope: Scope) -> Result<(), String> {
        match self.touches(path, scope) {
            Containment::Outside => Ok(()),
            Containment::Inside => Err(format!(
                "lies in or contains {}, which the gadget can write",
                self.describe_area_near(path, scope)
            )),
            Containment::Undetermined(reason) => Err(format!(
                "cannot be checked against the areas the gadget can write: {reason}"
            )),
        }
    }

    /// The area `path` lies in or contains, in words: the gadget's
    /// package when it is that one, else the first own directory it lies
    /// in or contains. Called once `path` was found to touch an area, so
    /// one of them matches. Should none, the words name the own folders as
    /// a whole.
    fn describe_area_near(&self, path: &std::path::Path, scope: Scope) -> String {
        let near = |area: &std::path::Path| {
            lies_within(path, area) == Containment::Inside
                || lies_within(area, path) == Containment::Inside
        };
        if let Some(package) = &self.package
            && scope == Scope::Configuration
            && near(package)
        {
            return format!("the gadget's package \"{}\"", package.display());
        }
        match self.own.iter().find(|own| near(own.path())) {
            Some(own) => {
                let folder = match own {
                    OwnDir::Data(_) => "data folder",
                    OwnDir::Config(_) => "settings folder",
                    OwnDir::Cache(_) => "cache folder",
                    OwnDir::Logs(_) => "log folder",
                };
                format!("Torchsnap's {folder} \"{}\"", own.path().display())
            }
            None => "one of Torchsnap's own folders".to_owned(),
        }
    }
}

/// `Inside` if any is, else the first `Undetermined`, else `Outside`.
fn any_inside(results: impl IntoIterator<Item = Containment>) -> Containment {
    let mut undetermined = None;
    for result in results {
        match result {
            Containment::Inside => return Containment::Inside,
            Containment::Undetermined(reason) => {
                undetermined.get_or_insert(reason);
            }
            Containment::Outside => {}
        }
    }
    undetermined.map_or(Containment::Outside, Containment::Undetermined)
}

/// Load-time check of one compiled rule: its `cwd` root, its
/// `path-under` roots and the paths in its fixed values must not lie in
/// an area the gadget can write. A root that cannot be resolved now (a
/// dangling link) is accepted here; the check at run time denies it if it
/// is still unresolved then. No check at run time looks at a fixed value,
/// so one that cannot be resolved is refused here.
pub(super) fn check_rule_locations(
    rule: &CompiledCommandRule,
    rule_index: usize,
    writable: &WritableAreas,
    notes: &mut Vec<String>,
) -> anyhow::Result<()> {
    use argv_matcher::CompiledArgvConstraint as C;

    let notes = std::cell::RefCell::new(notes);
    let lies_in_writable_area = |path: &std::path::Path, scope: Scope, field: &str| {
        anyhow::anyhow!(
            "Command rule {rule_index}: {field} \"{}\" lies in {}, which the gadget can write",
            path.display(),
            writable.describe_area_near(path, scope)
        )
    };
    let check = |path: &std::path::Path, scope: Scope, field: &str| -> anyhow::Result<()> {
        match writable.holds(path, scope) {
            Containment::Inside => Err(lies_in_writable_area(path, scope, field)),
            Containment::Undetermined(reason) => {
                notes.borrow_mut().push(format!(
                    "Left the check of command rule {rule_index}, {field} \"{}\", to the call \
                     that uses it, since it cannot be resolved now: {reason}",
                    path.display()
                ));
                Ok(())
            }
            Containment::Outside => Ok(()),
        }
    };
    let check_fixed = |value: &str, scope: Scope, field: &str| -> anyhow::Result<()> {
        possible_paths(value).try_for_each(|path| match writable.holds(path, scope) {
            Containment::Inside => Err(lies_in_writable_area(path, scope, field)),
            Containment::Undetermined(reason) => anyhow::bail!(
                "Command rule {rule_index}: {field} \"{}\" cannot be resolved, so nobody can \
                 tell whether the gadget can write there: {reason}",
                path.display()
            ),
            Containment::Outside => Ok(()),
        })
    };
    let check_constraint = |constraint: &C, scope: Scope, field: &str| -> anyhow::Result<()> {
        let constraint = match constraint {
            C::Rest(inner) => inner.as_ref(),
            other => other,
        };
        match constraint {
            C::PathUnder(root) => check(root, scope, &format!("the path-under root of {field}")),
            C::Literal(value) => check_fixed(value, scope, field),
            C::Enum(values) => values
                .iter()
                .try_for_each(|value| check_fixed(value, scope, field)),
            C::Glob(_) | C::Regex(_) | C::AnyString | C::Rest(_) => Ok(()),
        }
    };

    if let Some(root) = &rule.cwd {
        check(root, Scope::Configuration, "the working directory")?;
    }
    for (argv_index, constraint) in rule.argv.iter().enumerate() {
        check_constraint(
            constraint,
            Scope::Argument,
            &format!("argument {argv_index}"),
        )?;
    }
    for (key, constraint) in &rule.env {
        check_constraint(
            constraint,
            Scope::Configuration,
            &format!("the environment variable {key}"),
        )?;
    }
    Ok(())
}

/// Every stretch of a fixed value that a program may take for an absolute
/// path. It starts at the first `/` of a word, so a path in a list or after
/// `--option=`, `-o` or `file://` counts. Where it ends cannot be told, as a
/// path may hold a space or a separator: each start gives the path up to the
/// next space, up to the next separator and up to the end of the value.
fn possible_paths(value: &str) -> impl Iterator<Item = &std::path::Path> {
    const LIST_SEPARATORS: [char; 4] = [':', ';', ',', '='];
    let word_ends = |c: char| LIST_SEPARATORS.contains(&c) || c.is_ascii_whitespace();

    let mut word_start = 0;
    value.split_inclusive(word_ends).flat_map(move |word| {
        let start = word.find('/').map(|slash| word_start + slash);
        word_start += word.len();
        start.into_iter().flat_map(move |start| {
            let rest = &value[start..];
            let up_to =
                |end: Option<usize>| std::path::Path::new(&rest[..end.unwrap_or(rest.len())]);
            [
                up_to(rest.find(word_ends)),
                up_to(rest.find(LIST_SEPARATORS)),
                up_to(None),
            ]
        })
    })
}

// =========================================================
// Working directory
//
// A rule's `cwd` is the root of the working directories a call
// may choose; without one, a call cannot choose at all. The child
// is started in the canonical path, so what was checked is what
// it runs in. A guest path with `..` is refused outright: the
// lexical check reads `root/link/..` as `root`, while the kernel
// resolves it against the link's target.
// =========================================================

/// The working directory the guest asked for, checked against the
/// rule's root, or `None` when it asked for none.
pub(super) fn check_guest_cwd(
    rule: &CompiledCommandRule,
    guest: Option<&str>,
    writable: &WritableAreas,
) -> Result<Option<PathBuf>, CommandCapError> {
    use crate::gadget_source::path_safety::{self, PathError};

    let Some(guest) = guest else {
        return Ok(None);
    };
    let Some(root) = &rule.cwd else {
        return Err(CommandCapError::denied(format!(
            "the rule for \"{}\" declares no cwd, so a call cannot choose a working directory",
            rule.binary
        )));
    };
    let requested = std::path::Path::new(guest);
    if requested
        .components()
        .any(|component| component == std::path::Component::ParentDir)
    {
        return Err(CommandCapError::denied("working directory contains \"..\""));
    }

    let canonical = match path_safety::canonical_under_root(requested, root) {
        Ok(canonical) => canonical,
        Err(
            e @ (PathError::CandidateNotAbsolute(_)
            | PathError::DanglingSymlink(_)
            | PathError::EscapesRoot { .. }),
        ) => {
            return Err(CommandCapError::denied_by(
                "working directory is not inside the rule's cwd",
                e,
            ));
        }
        Err(
            e @ (PathError::RootNotAbsolute(_)
            | PathError::RootCanonicalize { .. }
            | PathError::CandidateCanonicalize(_)),
        ) => {
            return Err(CommandCapError::spawn_failed_by(
                "resolve working directory",
                e,
            ));
        }
    };

    writable
        .deny_touching(&canonical, Scope::Configuration)
        .map_err(|reason| CommandCapError::denied(format!("working directory {reason}")))?;

    match std::fs::metadata(&canonical) {
        Ok(meta) if meta.is_dir() => Ok(Some(canonical)),
        Ok(_) => Err(CommandCapError::spawn_failed(
            "working directory is not a directory",
        )),
        Err(e) => Err(CommandCapError::spawn_failed_by("working directory", e)),
    }
}

/// The rule's root as the default working directory, created when
/// it does not exist yet. It is checked before it is created, since
/// creating follows symlinks, and again once it is canonical.
pub(super) fn prepare_rule_root(
    root: &std::path::Path,
    writable: &WritableAreas,
) -> Result<PathBuf, CommandCapError> {
    writable
        .deny_touching(root, Scope::Configuration)
        .map_err(|reason| rule_cwd_denied(root, &reason))?;
    let canonical = std::fs::create_dir_all(root)
        .and_then(|()| root.canonicalize())
        .map_err(|e| {
            CommandCapError::spawn_failed_by(
                format!("prepare the rule's cwd \"{}\"", root.display()),
                e,
            )
        })?;
    writable
        .deny_touching(&canonical, Scope::Configuration)
        .map_err(|reason| rule_cwd_denied(root, &reason))?;
    Ok(canonical)
}

/// The refusal for a rule root that lies in, or around, an area the
/// gadget can write. `reason` is the writable areas' own wording.
fn rule_cwd_denied(root: &std::path::Path, reason: &str) -> CommandCapError {
    CommandCapError::denied(format!("the rule's cwd \"{}\" {reason}", root.display()))
}

#[cfg(test)]
#[path = "writable_areas_tests.rs"]
mod tests;
