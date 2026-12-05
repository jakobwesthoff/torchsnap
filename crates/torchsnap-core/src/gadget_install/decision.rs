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
use crate::gadget_name::{ProtectedName, check_display_name, fixed_protected_names};
use crate::wasm::manifest::Manifest;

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

/// How the incoming version relates to the one it replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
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
    let mut names: std::collections::HashMap<&str, &str> = registered.names().collect();
    for id in pending.uninstalled() {
        names.remove(id);
    }
    for (id, manifest) in pending.manifests() {
        names.insert(id, manifest.gadget.name.as_str());
    }
    let mut protected = fixed_protected_names();
    protected.extend(
        names
            .into_iter()
            .map(|(id, name)| ProtectedName::new(Some(id), name)),
    );
    check_display_name(
        &incoming.gadget.name,
        incoming.gadget.id.as_str(),
        &protected,
    )
    .err()
    .map(|error| {
        format!(
            "The name {:?} cannot be used: {error}.",
            incoming.gadget.name
        )
    })
}

pub fn decide_install(
    registered: Option<&Registration>,
    pending: Option<&PendingChange>,
    incoming: &Manifest,
) -> InstallDecision {
    let gadget_id = incoming.gadget.id.as_str();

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
    gadget_id: &str,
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
mod tests {
    use super::*;
    use crate::wasm::manifest::{Manifest, api};

    /// The manifest line of a gadget built for the minor after this host's.
    fn newer_api() -> String {
        format!("api = \"{}\"", api::GADGET_PACKAGE_API.newer_track())
    }

    fn manifest(version: &str, extra: &str) -> Manifest {
        Manifest::parse(&format!(
            r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "{version}"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            {extra}
            "#
        ))
        .expect("test manifest parses")
    }

    #[test]
    fn a_gadget_built_for_another_api_is_rejected_with_the_mismatch() {
        let incoming = manifest("1.0.0", "api = \"0.2\"");

        let InstallDecision::Reject { reason, detail } = decide_install(None, None, &incoming)
        else {
            panic!("a gadget for another API is refused");
        };

        assert_eq!(
            reason,
            "Weather was made for an older version of Torchsnap. Install an updated version of the gadget."
        );
        assert_eq!(detail, None);
    }

    #[test]
    fn a_gadget_built_for_a_newer_api_is_rejected_with_the_advice_to_update_torchsnap() {
        let incoming = manifest("1.0.0", &newer_api());

        let InstallDecision::Reject { reason, .. } = decide_install(None, None, &incoming) else {
            panic!("a gadget for another API is refused");
        };

        assert_eq!(
            reason,
            "Weather needs a newer version of Torchsnap. Update Torchsnap."
        );
    }

    #[test]
    fn a_gadget_for_another_api_is_refused_even_when_it_would_replace_one() {
        let previous = manifest("1.0.0", "");
        let incoming = manifest("2.0.0", &newer_api());
        let registered = Registration::User {
            manifest: Box::new(previous),
            is_directory: false,
        };

        let decision = decide_install(Some(&registered), None, &incoming);

        assert!(matches!(decision, InstallDecision::Reject { .. }));
    }

    #[test]
    fn a_gadget_for_the_hosts_api_is_decided_as_before() {
        let incoming = manifest(
            "1.0.0",
            &format!("api = \"{}\"", api::GADGET_PACKAGE_API.track()),
        );

        assert!(matches!(
            decide_install(None, None, &incoming),
            InstallDecision::Fresh
        ));
    }

    fn with_migrations(version: &str, count: usize) -> Manifest {
        let migrations: Vec<String> = (0..count)
            .map(|i| format!("\"migrations/{i:03}.sql\""))
            .collect();
        manifest(
            version,
            &format!(
                "[storage.sql]\nmigrations = [{}]\n[permissions]\nsql-storage = true\n",
                migrations.join(", ")
            ),
        )
    }

    fn user(version: &str) -> Registration {
        Registration::User {
            manifest: Box::new(manifest(version, "")),
            is_directory: false,
        }
    }

    fn installed(version: &str) -> PendingChange {
        PendingChange::Installed {
            manifest: manifest(version, ""),
        }
    }

    fn replaced(from: &str, to: &str) -> PendingChange {
        PendingChange::Replaced {
            previous_version: Some(from.to_string()),
            manifest: manifest(to, ""),
        }
    }

    fn rejection(decision: InstallDecision) -> String {
        match decision {
            InstallDecision::Reject { reason, .. } => reason,
            other => panic!("expected a rejection, got {other:?}"),
        }
    }

    fn replaced_version(decision: InstallDecision) -> (String, VersionRelation) {
        match decision {
            InstallDecision::Replace { previous, relation } => (previous.gadget.version, relation),
            other => panic!("expected a replace, got {other:?}"),
        }
    }

    // =========================================================
    // name_problem
    // =========================================================

    fn named(id: &str, name: &str) -> Manifest {
        Manifest::parse(&format!(
            r#"
            [gadget]
            id = "{id}"
            name = "{name}"
            description = "Test"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            "#
        ))
        .expect("test manifest parses")
    }

    fn registry_with(user_gadgets: &[(&str, &str)]) -> RegisteredGadgets {
        RegisteredGadgets::from_entries(user_gadgets.iter().map(|(id, name)| {
            (
                (*id).to_string(),
                Registration::User {
                    manifest: Box::new(named(id, name)),
                    is_directory: false,
                },
            )
        }))
    }

    #[test]
    fn an_ordinary_new_name_has_no_problem() {
        let registry = registry_with(&[("weather", "Weather")]);
        let incoming = named("tides", "Tides");
        assert_eq!(
            name_problem(&registry, &PendingChanges::default(), &incoming),
            None
        );
    }

    #[test]
    fn a_name_that_looks_like_an_installed_gadget_is_refused_and_the_incumbent_wins() {
        let registry = registry_with(&[("weather", "Weather")]);
        for name in ["Weather", "WEATHER", "W\u{435}ather", "We ather"] {
            let incoming = named("other-weather", name);
            let reason = name_problem(&registry, &PendingChanges::default(), &incoming)
                .unwrap_or_else(|| panic!("{name:?} was accepted"));
            assert!(reason.contains("looks like \"Weather\""), "{reason}");
        }
    }

    #[test]
    fn a_new_version_of_a_gadget_keeps_its_own_name() {
        let registry = registry_with(&[("weather", "Weather")]);
        let incoming = named("weather", "WEATHER");
        assert_eq!(
            name_problem(&registry, &PendingChanges::default(), &incoming),
            None
        );
    }

    #[test]
    fn a_name_that_looks_like_torchsnap_or_a_native_gadget_is_refused() {
        let registry = RegisteredGadgets::default();
        for name in [
            "Torchsnap",
            "Clipboard",
            "Commands",
            "System Commands",
            "App Launcher",
        ] {
            let incoming = named("mine", name);
            assert!(
                name_problem(&registry, &PendingChanges::default(), &incoming).is_some(),
                "{name}"
            );
        }
    }

    #[test]
    fn a_name_taken_by_an_install_of_this_session_is_refused() {
        let registry = RegisteredGadgets::default();
        let mut pending = PendingChanges::default();
        pending.record_install("tides", named("tides", "Tides"));
        assert!(name_problem(&registry, &pending, &named("surf", "Tides")).is_some());
        assert_eq!(
            name_problem(&registry, &pending, &named("tides", "Tides")),
            None
        );
    }

    #[test]
    fn the_name_of_a_gadget_uninstalled_in_this_session_is_free_again() {
        let registry = registry_with(&[("weather", "Weather")]);
        let mut pending = PendingChanges::default();
        pending.record_uninstall("weather", true);
        assert_eq!(
            name_problem(&registry, &pending, &named("clouds", "Weather")),
            None
        );
    }

    #[test]
    fn a_replaced_gadgets_new_name_is_what_counts() {
        let registry = registry_with(&[("weather", "Weather")]);
        let mut pending = PendingChanges::default();
        pending.record_replace("weather", Some("1.0.0"), named("weather", "Forecast"));
        assert!(name_problem(&registry, &pending, &named("clouds", "Forecast")).is_some());
        assert_eq!(
            name_problem(&registry, &pending, &named("clouds", "Weather")),
            None
        );
    }

    #[test]
    fn the_names_of_bundled_gadgets_are_protected_too() {
        use crate::wasm::manifest::test_helpers::archive_with_manifest;
        use crate::wasm::source::{ArchiveSource, GadgetSource, GadgetSourceKind};
        use std::collections::HashMap;
        use std::sync::Arc;

        let (_dir, archive) = archive_with_manifest("calculator", "1.0.0", "");
        let source: Arc<dyn GadgetSource> =
            Arc::new(ArchiveSource::open(&archive).expect("archive opens"));
        let registry = RegisteredGadgets::from_host(
            HashMap::from([("calculator".to_string(), GadgetSourceKind::System)]),
            &HashMap::from([("calculator".to_string(), source)]),
        );
        let incoming = named("mine", "Gadget calculator");
        assert!(name_problem(&registry, &PendingChanges::default(), &incoming).is_some());
    }

    // =========================================================
    // decide_install
    // =========================================================

    #[test]
    fn unknown_id_without_pending_change_installs_fresh() {
        assert!(matches!(
            decide_install(None, None, &manifest("1.0.0", "")),
            InstallDecision::Fresh
        ));
    }

    #[test]
    fn registered_user_gadget_that_was_uninstalled_installs_fresh() {
        assert!(matches!(
            decide_install(
                Some(&user("1.0.0")),
                Some(&PendingChange::Uninstalled),
                &manifest("1.0.0", "")
            ),
            InstallDecision::Fresh
        ));
    }

    #[test]
    fn registered_user_gadget_is_replaced_against_the_registered_version() {
        let decision = decide_install(Some(&user("1.0.0")), None, &manifest("1.1.0", ""));
        assert_eq!(
            replaced_version(decision),
            ("1.0.0".to_string(), VersionRelation::Upgrade)
        );
    }

    #[test]
    fn pending_install_is_replaced_against_the_pending_version() {
        for registered in [None, Some(user("1.0.0"))] {
            let decision = decide_install(
                registered.as_ref(),
                Some(&installed("1.2.0")),
                &manifest("1.3.0", ""),
            );
            assert_eq!(
                replaced_version(decision),
                ("1.2.0".to_string(), VersionRelation::Upgrade)
            );
        }
    }

    #[test]
    fn pending_replace_is_replaced_against_its_latest_version() {
        let decision = decide_install(
            Some(&user("1.0.0")),
            Some(&replaced("1.0.0", "1.2.0")),
            &manifest("1.2.0", ""),
        );
        assert_eq!(
            replaced_version(decision),
            ("1.2.0".to_string(), VersionRelation::Same)
        );
    }

    #[test]
    fn user_gadget_installed_as_a_directory_is_rejected() {
        let registration = Registration::User {
            manifest: Box::new(manifest("1.0.0", "")),
            is_directory: true,
        };
        let message = rejection(decide_install(
            Some(&registration),
            None,
            &manifest("1.1.0", ""),
        ));
        assert!(message.contains("installed as a directory"));
    }

    #[test]
    fn other_source_kinds_are_rejected_with_their_own_message() {
        let cases = [
            (
                Registration::Builtin,
                "A built-in gadget with id `weather` already exists",
            ),
            (
                Registration::System,
                "A bundled gadget with id `weather` ships with Torchsnap",
            ),
            (
                Registration::Dev,
                "A development gadget with id `weather` is loaded from the repository",
            ),
        ];
        for (registration, expected) in cases {
            for pending in [None, Some(PendingChange::Uninstalled)] {
                let message = rejection(decide_install(
                    Some(&registration),
                    pending.as_ref(),
                    &manifest("1.0.0", ""),
                ));
                assert!(message.contains(expected), "`{message}`");
            }
        }
    }

    // =========================================================
    // Storage migrations on replace
    // =========================================================

    #[test]
    fn replace_with_fewer_migrations_is_rejected() {
        let registration = Registration::User {
            manifest: Box::new(with_migrations("2.0.0", 3)),
            is_directory: false,
        };
        let message = rejection(decide_install(
            Some(&registration),
            None,
            &with_migrations("1.0.0", 2),
        ));
        assert!(message.contains("fewer storage migrations (2) than the installed one (3)"));
        assert!(message.contains("Uninstall"));
    }

    #[test]
    fn replace_with_equal_or_more_migrations_is_allowed() {
        let registration = Registration::User {
            manifest: Box::new(with_migrations("2.0.0", 3)),
            is_directory: false,
        };
        for count in [3, 4] {
            let decision =
                decide_install(Some(&registration), None, &with_migrations("1.0.0", count));
            assert!(
                matches!(decision, InstallDecision::Replace { .. }),
                "{count}"
            );
        }
    }

    #[test]
    fn replace_that_drops_sql_storage_is_rejected() {
        let registration = Registration::User {
            manifest: Box::new(with_migrations("2.0.0", 1)),
            is_directory: false,
        };
        let decision = decide_install(Some(&registration), None, &manifest("1.0.0", ""));
        assert!(matches!(decision, InstallDecision::Reject { .. }));
    }

    #[test]
    fn replace_without_storage_on_either_side_is_allowed() {
        let decision = decide_install(Some(&user("2.0.0")), None, &manifest("1.0.0", ""));
        assert_eq!(
            replaced_version(decision),
            ("2.0.0".to_string(), VersionRelation::Downgrade)
        );
    }

    // =========================================================
    // Version relation
    // =========================================================

    #[test]
    fn version_relation_compares_semver() {
        assert_eq!(version_relation("1.0.0", "1.0.1"), VersionRelation::Upgrade);
        assert_eq!(version_relation("1.2.0", "1.2.0"), VersionRelation::Same);
        assert_eq!(
            version_relation("2.0.0", "1.9.9"),
            VersionRelation::Downgrade
        );
        assert_eq!(
            version_relation("1.0.0-beta.1", "1.0.0"),
            VersionRelation::Upgrade
        );
    }

    // =========================================================
    // decide_uninstall
    // =========================================================

    #[test]
    fn registered_user_gadget_can_be_uninstalled() {
        assert_eq!(
            decide_uninstall(Some(&user("1.0.0")), None, "weather", false),
            UninstallDecision::Allowed
        );
    }

    #[test]
    fn pending_installs_and_replaces_can_be_uninstalled() {
        assert_eq!(
            decide_uninstall(None, Some(&installed("1.0.0")), "weather", false),
            UninstallDecision::Allowed
        );
        assert_eq!(
            decide_uninstall(
                Some(&user("1.0.0")),
                Some(&installed("1.0.0")),
                "weather",
                false
            ),
            UninstallDecision::Allowed
        );
        assert_eq!(
            decide_uninstall(
                Some(&user("1.0.0")),
                Some(&replaced("1.0.0", "1.1.0")),
                "weather",
                false
            ),
            UninstallDecision::Allowed
        );
    }

    #[test]
    fn already_uninstalled_gadget_asks_for_a_restart() {
        let UninstallDecision::Reject(message) = decide_uninstall(
            Some(&user("1.0.0")),
            Some(&PendingChange::Uninstalled),
            "weather",
            false,
        ) else {
            panic!("expected a rejection");
        };
        assert!(message.contains("already uninstalled"));
        assert!(message.contains("restart"));
    }

    #[test]
    fn unknown_id_cannot_be_uninstalled() {
        let UninstallDecision::Reject(message) = decide_uninstall(None, None, "weather", false)
        else {
            panic!("expected a rejection");
        };
        assert!(message.contains("unknown gadget id `weather`"));
    }

    #[test]
    fn a_gadget_that_did_not_load_can_be_uninstalled_while_its_archive_is_on_disk() {
        assert_eq!(
            decide_uninstall(None, None, "weather", true),
            UninstallDecision::Allowed
        );
    }

    #[test]
    fn an_archive_on_disk_does_not_make_a_non_user_gadget_uninstallable() {
        assert!(matches!(
            decide_uninstall(Some(&Registration::System), None, "weather", true),
            UninstallDecision::Reject(_)
        ));
    }

    #[test]
    fn an_uninstalled_gadget_that_never_loaded_asks_for_a_restart_too() {
        let UninstallDecision::Reject(message) =
            decide_uninstall(None, Some(&PendingChange::Uninstalled), "weather", false)
        else {
            panic!("expected a rejection");
        };
        assert!(message.contains("already uninstalled"));
    }

    #[test]
    fn a_reinstalled_or_replaced_gadget_that_never_loaded_can_be_uninstalled() {
        for change in [
            PendingChange::Reinstalled {
                manifest: manifest("1.0.0", ""),
            },
            replaced("1.0.0", "1.1.0"),
        ] {
            assert_eq!(
                decide_uninstall(None, Some(&change), "weather", true),
                UninstallDecision::Allowed
            );
        }
    }

    #[test]
    fn non_user_gadgets_cannot_be_uninstalled() {
        for registration in [
            Registration::Builtin,
            Registration::System,
            Registration::Dev,
        ] {
            let UninstallDecision::Reject(message) =
                decide_uninstall(Some(&registration), None, "weather", false)
            else {
                panic!("expected a rejection for {registration:?}");
            };
            assert!(message.contains("only user-installed gadgets can be uninstalled"));
        }
    }
}
