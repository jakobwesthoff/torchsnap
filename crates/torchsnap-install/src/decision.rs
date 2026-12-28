// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether an install or uninstall may proceed.
//!
//! Both decisions combine two views of a gadget id: how it was
//! registered at startup (frozen) and what happened to it since
//! (`PendingChanges`). They are pure functions so every combination
//! is pinned by a test.

use super::pending::{PendingChange, PendingChanges};
use super::registered::{RegisteredGadgets, Registration};
use torchsnap_base::renamed_gadgets::renamed_to;
use torchsnap_gadget_manifest::{GadgetId, GadgetPlatform, Manifest, in_words, runs_on};
use torchsnap_gadget_services::host_api::gadget_name::{
    ProtectedName, check_display_name, fixed_protected_names,
};

#[derive(Debug)]
pub enum InstallDecision {
    Fresh,
    /// Swap the archive currently on disk, whose manifest is
    /// `previous`, for the incoming one.
    Replace {
        previous: Box<Manifest>,
        relation: VersionRelation,
    },
    /// Refused. `reason` is the sentence the review shows; `detail` is
    /// a technical error behind it, shown apart from the sentence.
    Reject {
        reason: String,
        detail: Option<String>,
    },
}

/// The part of an [`InstallDecision`] that allows the install, and
/// what the install needs from it.
#[derive(Debug)]
pub(crate) enum Accepted {
    Fresh,
    Replace {
        previous: Box<Manifest>,
        relation: VersionRelation,
    },
}

impl InstallDecision {
    /// The accepted install, or the reason of the refusal.
    pub(crate) fn accepted(self) -> Result<Accepted, String> {
        match self {
            InstallDecision::Fresh => Ok(Accepted::Fresh),
            InstallDecision::Replace { previous, relation } => {
                Ok(Accepted::Replace { previous, relation })
            }
            InstallDecision::Reject { reason, .. } => Err(reason),
        }
    }
}

/// How the incoming version relates to the one it replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionRelation {
    Upgrade,
    Same,
    Downgrade,
}

#[derive(Debug, PartialEq, Eq)]
pub enum UninstallDecision {
    Allowed,
    Reject(String),
}

/// Why the incoming gadget's display name cannot be used, if it cannot.
///
/// The name may not look like Torchsnap's, a native gadget's or the
/// name of another gadget: one registered at startup (not uninstalled
/// since), or one written in this session. The gadget that has the name
/// keeps it, so the incoming one is refused.
pub fn name_problem(
    registered: &RegisteredGadgets,
    pending: &PendingChanges,
    incoming: &Manifest,
) -> Option<String> {
    let mut names: std::collections::HashMap<&GadgetId, &str> = registered.names().collect();
    for id in pending.uninstalled() {
        names.remove(id);
    }
    for (id, manifest) in pending.manifests() {
        names.insert(id, manifest.gadget.name.as_str());
    }
    let mut protected = fixed_protected_names();
    // A bundled gadget that failed to load has no registration, so its
    // name comes from what the loader reserved.
    protected.extend(registered.bundled_names().iter().cloned());
    protected.extend(
        names
            .into_iter()
            .map(|(id, name)| ProtectedName::new(Some(id), name)),
    );
    check_display_name(&incoming.gadget.name, &incoming.gadget.id, &protected)
        .err()
        .map(|error| {
            format!(
                "The name {:?} cannot be used: {error}.",
                incoming.gadget.name
            )
        })
}

/// The sentence that refuses the incoming gadget when its `platforms`
/// leave out `system`, the system the app runs on.
pub fn platform_problem(incoming: &Manifest, system: Option<GadgetPlatform>) -> Option<String> {
    let platforms = &incoming.gadget.platforms;
    (!runs_on(platforms, system))
        .then(|| format!("This gadget runs on {} only.", in_words(platforms)))
}

/// Whether `incoming` may join the gadgets known so far: its id by
/// [`decide_install`], its display name by [`name_problem`].
pub(crate) fn decide_against_gadgets(
    registered: &RegisteredGadgets,
    pending: &PendingChanges,
    incoming: &Manifest,
) -> InstallDecision {
    let gadget_id = &incoming.gadget.id;
    let decision = decide_install(
        registered.get(gadget_id),
        pending.get(gadget_id),
        incoming,
        registered.bundled_ids(),
    );
    if matches!(decision, InstallDecision::Reject { .. }) {
        return decision;
    }
    match name_problem(registered, pending, incoming) {
        Some(reason) => InstallDecision::Reject {
            reason,
            detail: None,
        },
        None => decision,
    }
}

pub fn decide_install(
    registered: Option<&Registration>,
    pending: Option<&PendingChange>,
    incoming: &Manifest,
    bundled_ids: &[GadgetId],
) -> InstallDecision {
    let gadget_id = &incoming.gadget.id;

    // A component for another gadget API would not load, so no
    // replacement or fresh install is worth reviewing.
    if let Err(mismatch) = incoming.check_gadget_api() {
        return InstallDecision::Reject {
            reason: mismatch.user_message(&incoming.gadget.name),
            detail: None,
        };
    }

    // Built-in, system and dev ids are never installable, whatever
    // happened in this session.
    let registered_user = match registered {
        Some(Registration::Builtin) => {
            return InstallDecision::Reject {
                reason: format!(
                    "A built-in gadget with id `{gadget_id}` already exists. Built-in gadgets cannot be replaced."
                ),
                detail: None,
            };
        }
        Some(Registration::System) => {
            return InstallDecision::Reject {
                reason: format!(
                    "A bundled gadget with id `{gadget_id}` ships with Torchsnap. Bundled gadgets cannot be replaced."
                ),
                detail: None,
            };
        }
        Some(Registration::Dev) => {
            return InstallDecision::Reject {
                reason: format!(
                    "A development gadget with id `{gadget_id}` is loaded from the repository. Edit the dev gadget directly or change its id before installing."
                ),
                detail: None,
            };
        }
        Some(Registration::User {
            manifest,
            is_directory,
        }) => Some((manifest.as_ref(), *is_directory)),
        None => None,
    };

    // A bundled gadget that failed to load has no registration, yet its
    // id stays its own: the loader refuses a user copy of it, and the
    // copy would otherwise share the bundled gadget's data.
    if bundled_ids.contains(gadget_id) {
        return InstallDecision::Reject {
            reason: format!(
                "The id `{gadget_id}` is reserved for the gadget of that id that ships with Torchsnap. Change the id before installing."
            ),
            detail: None,
        };
    }

    // The start moves what a profile keeps under an old id to the new
    // id, so a gadget under an old id would hand its state to
    // Torchsnap's gadget.
    if let Some(new_id) = renamed_to(gadget_id.as_str()) {
        return InstallDecision::Reject {
            reason: format!(
                "The id `{gadget_id}` is reserved: it is the old id of the gadget `{new_id}` that ships with Torchsnap. Change the id before installing."
            ),
            detail: None,
        };
    }

    // What is on disk now decides what gets replaced: an archive
    // published in this session wins over the startup registration.
    let previous = match (pending, registered_user) {
        (Some(PendingChange::Uninstalled), _) => return InstallDecision::Fresh,
        (Some(change), _) => change
            .manifest()
            .expect("installed and replaced changes carry a manifest"),
        (None, Some((_, true))) => {
            return InstallDecision::Reject {
                reason: format!(
                    "The gadget `{gadget_id}` is installed as a directory under gadgets/. Remove that directory by hand to install this version."
                ),
                detail: None,
            };
        }
        (None, Some((manifest, false))) => manifest,
        (None, None) => return InstallDecision::Fresh,
    };

    // A gadget's SQLite database carries the number of migrations
    // applied to it. Opening it with fewer migrations fails, so the
    // gadget would not load after restart; that downgrade is refused
    // here with a way out instead.
    let previous_migrations = sql_migration_count(previous);
    let incoming_migrations = sql_migration_count(incoming);
    if incoming_migrations < previous_migrations {
        return InstallDecision::Reject {
            reason: format!(
                "This version of `{gadget_id}` declares fewer storage migrations ({incoming_migrations}) than the installed one ({previous_migrations}), so it could not open the installed version's data. Uninstall the installed version first, then install this one."
            ),
            detail: None,
        };
    }

    InstallDecision::Replace {
        relation: version_relation(&previous.gadget.version, &incoming.gadget.version),
        previous: Box::new(previous.clone()),
    }
}

fn sql_migration_count(manifest: &Manifest) -> usize {
    manifest
        .storage
        .as_ref()
        .and_then(|storage| storage.sql.as_ref())
        .map_or(0, |sql| sql.migrations.len())
}

/// How `incoming` relates to `installed`, both versions of parsed
/// manifests.
pub fn version_relation(installed: &str, incoming: &str) -> VersionRelation {
    let parse = |version: &str| {
        semver::Version::parse(version).expect("the manifest parse accepts only semantic versions")
    };
    match parse(incoming).cmp(&parse(installed)) {
        std::cmp::Ordering::Greater => VersionRelation::Upgrade,
        std::cmp::Ordering::Equal => VersionRelation::Same,
        std::cmp::Ordering::Less => VersionRelation::Downgrade,
    }
}

/// Whether `gadget_id` may be uninstalled. `archive_present` says that
/// `gadgets/<id>.torchsnap` is on disk, which makes a gadget that did not
/// load at startup, and so is not registered, removable.
pub fn decide_uninstall(
    registered: Option<&Registration>,
    pending: Option<&PendingChange>,
    gadget_id: &GadgetId,
    archive_present: bool,
) -> UninstallDecision {
    let kind = match registered {
        Some(Registration::Builtin) => Some("built-in"),
        Some(Registration::System) => Some("bundled"),
        Some(Registration::Dev) => Some("development"),
        Some(Registration::User { .. }) | None => None,
    };
    if let Some(kind) = kind {
        return UninstallDecision::Reject(format!(
            "gadget `{gadget_id}` is a {kind} gadget; only user-installed gadgets can be uninstalled"
        ));
    }

    match (registered, pending) {
        (
            _,
            Some(
                PendingChange::Installed { .. }
                | PendingChange::Replaced { .. }
                | PendingChange::Reinstalled { .. },
            ),
        ) => UninstallDecision::Allowed,
        (_, Some(PendingChange::Uninstalled)) => UninstallDecision::Reject(format!(
            "gadget `{gadget_id}` is already uninstalled; restart Torchsnap to finish removing it"
        )),
        (Some(_), None) => UninstallDecision::Allowed,
        (None, None) if archive_present => UninstallDecision::Allowed,
        (None, None) => UninstallDecision::Reject(format!("unknown gadget id `{gadget_id}`")),
    }
}

#[cfg(test)]
#[path = "decision_tests.rs"]
mod tests;
