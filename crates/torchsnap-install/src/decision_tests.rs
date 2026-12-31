// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_manifest::{GadgetPlatform, Manifest, api};

/// The manifest line of a gadget built for the minor after this host's.
fn newer_api() -> String {
    format!("api = \"{}\"", api::GADGET_PACKAGE_API.newer_track())
}

fn manifest(version: &str, extra: &str) -> Manifest {
    let hosts_api = format!("api = \"{}\"", api::GADGET_PACKAGE_API.track());
    let api_line = if extra.contains("api = ") {
        ""
    } else {
        &hosts_api
    };
    Manifest::parse(&format!(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "{version}"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            {api_line}
            {extra}
            "#
    ))
    .expect("test manifest parses")
}

#[test]
fn a_gadget_built_for_another_api_is_rejected_with_the_mismatch() {
    let incoming = manifest("1.0.0", "api = \"0.2\"");

    let InstallDecision::Reject { reason, detail } = decide_install(None, None, &incoming, &[])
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

    let InstallDecision::Reject { reason, .. } = decide_install(None, None, &incoming, &[]) else {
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

    let decision = decide_install(Some(&registered), None, &incoming, &[]);

    assert!(matches!(decision, InstallDecision::Reject { .. }));
}

#[test]
fn a_gadget_for_the_hosts_api_is_decided_as_before() {
    let incoming = manifest(
        "1.0.0",
        &format!("api = \"{}\"", api::GADGET_PACKAGE_API.track()),
    );

    assert!(matches!(
        decide_install(None, None, &incoming, &[]),
        InstallDecision::Fresh
    ));
}

fn with_migrations(version: &str, count: usize) -> Manifest {
    let migrations: Vec<String> = (0..count)
        .map(|i| format!("\"migrations/{i:03}.sql\""))
        .collect();
    manifest(
        version,
        &format!("[storage.sql]\nmigrations = [{}]\n", migrations.join(", ")),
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
            api = "0.19"
            "#
    ))
    .expect("test manifest parses")
}

fn registry_with(user_gadgets: &[(&str, &str)]) -> RegisteredGadgets {
    RegisteredGadgets::from_entries(user_gadgets.iter().map(|(id, name)| {
        (
            gid(id),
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
fn the_name_of_a_bundled_gadget_that_failed_to_load_is_refused() {
    let registry = RegisteredGadgets::default().with_bundled_names(vec![ProtectedName::new(
        Some(&gid("calculator")),
        "Calculator",
    )]);
    for name in ["Calculator", "CALCULATOR", "Calcul\u{430}tor"] {
        let reason = name_problem(
            &registry,
            &PendingChanges::default(),
            &named("my-calc", name),
        )
        .unwrap_or_else(|| panic!("{name:?} was accepted"));
        assert!(reason.contains("looks like \"Calculator\""), "{reason}");
    }
}

#[test]
fn a_gadget_of_a_bundled_id_may_use_the_bundled_name() {
    let registry = RegisteredGadgets::default().with_bundled_names(vec![ProtectedName::new(
        Some(&gid("calculator")),
        "Calculator",
    )]);
    assert_eq!(
        name_problem(
            &registry,
            &PendingChanges::default(),
            &named("calculator", "Calculator")
        ),
        None
    );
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
fn a_name_that_looks_like_torchsnap_or_a_bundled_gadget_is_refused() {
    let registry = RegisteredGadgets::default().with_bundled_names(vec![ProtectedName::new(
        Some(&gid("app-torchsnap-clipboard-manager")),
        "Clipboard",
    )]);
    for name in ["Torchsnap", "Clipboard"] {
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
    pending.record_install(&gid("tides"), named("tides", "Tides"));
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
    pending.record_uninstall(&gid("weather"), true);
    assert_eq!(
        name_problem(&registry, &pending, &named("clouds", "Weather")),
        None
    );
}

#[test]
fn a_replaced_gadgets_new_name_is_what_counts() {
    let registry = registry_with(&[("weather", "Weather")]);
    let mut pending = PendingChanges::default();
    pending.record_replace(&gid("weather"), Some("1.0.0"), named("weather", "Forecast"));
    assert!(name_problem(&registry, &pending, &named("clouds", "Forecast")).is_some());
    assert_eq!(
        name_problem(&registry, &pending, &named("clouds", "Weather")),
        None
    );
}

#[test]
fn the_names_of_bundled_gadgets_are_protected_too() {
    use std::collections::HashMap;
    use std::sync::Arc;
    use torchsnap_gadget_services::gadget_source::source::{
        ArchiveSource, GadgetSource, GadgetSourceKind,
    };
    use torchsnap_gadget_services::gadget_source::test_helpers::archive_with_manifest;

    let (_dir, archive) = archive_with_manifest("calculator", "1.0.0", "");
    let source: Arc<dyn GadgetSource> =
        Arc::new(ArchiveSource::open(&archive).expect("archive opens"));
    let registry = RegisteredGadgets::from_host(
        HashMap::from([(gid("calculator"), GadgetSourceKind::System)]),
        &HashMap::from([(gid("calculator"), source)]),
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
        decide_install(None, None, &manifest("1.0.0", ""), &[]),
        InstallDecision::Fresh
    ));
}

#[test]
fn registered_user_gadget_that_was_uninstalled_installs_fresh() {
    assert!(matches!(
        decide_install(
            Some(&user("1.0.0")),
            Some(&PendingChange::Uninstalled),
            &manifest("1.0.0", ""),
            &[]
        ),
        InstallDecision::Fresh
    ));
}

#[test]
fn registered_user_gadget_is_replaced_against_the_registered_version() {
    let decision = decide_install(Some(&user("1.0.0")), None, &manifest("1.1.0", ""), &[]);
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
            &[],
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
        &[],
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
        &[],
    ));
    assert!(message.contains("installed as a directory"));
}

#[test]
fn a_bundled_id_is_refused_although_no_gadget_is_registered_under_it() {
    // A bundled gadget that failed to load has no registration, and its
    // id is no less reserved for it.
    let bundled = [gid("weather")];

    let message = rejection(decide_install(None, None, &manifest("1.0.0", ""), &bundled));

    assert!(message.contains("`weather`"), "{message}");
    assert!(message.contains("reserved"), "{message}");
}

#[test]
fn a_bundled_id_is_refused_whatever_happened_to_it_in_this_session() {
    let bundled = [gid("weather")];
    let installed = PendingChange::Installed {
        manifest: manifest("1.0.0", ""),
    };

    for pending in [None, Some(&PendingChange::Uninstalled), Some(&installed)] {
        let decision = decide_install(None, pending, &manifest("1.0.0", ""), &bundled);
        assert!(
            matches!(decision, InstallDecision::Reject { .. }),
            "{pending:?}"
        );
    }
}

/// The start would move the state of a gadget under an old id to the
/// renamed gadget, so the old ids stay out of reach.
#[test]
fn the_old_id_of_a_renamed_gadget_is_refused_and_the_reason_names_its_new_id() {
    let decision = decide_install(None, None, &named("hello-world", "Greeter"), &[]);

    let InstallDecision::Reject { reason, .. } = decision else {
        panic!("an old id installs: {decision:?}");
    };
    assert!(reason.contains("app-torchsnap-hello-world"), "{reason}");
}

#[test]
fn an_id_that_is_not_bundled_installs_although_others_are() {
    let bundled = [gid("calculator")];

    assert!(matches!(
        decide_install(None, None, &manifest("1.0.0", ""), &bundled),
        InstallDecision::Fresh
    ));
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
                &[],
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
        &[],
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
        let decision = decide_install(
            Some(&registration),
            None,
            &with_migrations("1.0.0", count),
            &[],
        );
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
    let decision = decide_install(Some(&registration), None, &manifest("1.0.0", ""), &[]);
    assert!(matches!(decision, InstallDecision::Reject { .. }));
}

#[test]
fn replace_without_storage_on_either_side_is_allowed() {
    let decision = decide_install(Some(&user("2.0.0")), None, &manifest("1.0.0", ""), &[]);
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
        decide_uninstall(Some(&user("1.0.0")), None, &gid("weather"), false),
        UninstallDecision::Allowed
    );
}

#[test]
fn pending_installs_and_replaces_can_be_uninstalled() {
    assert_eq!(
        decide_uninstall(None, Some(&installed("1.0.0")), &gid("weather"), false),
        UninstallDecision::Allowed
    );
    assert_eq!(
        decide_uninstall(
            Some(&user("1.0.0")),
            Some(&installed("1.0.0")),
            &gid("weather"),
            false
        ),
        UninstallDecision::Allowed
    );
    assert_eq!(
        decide_uninstall(
            Some(&user("1.0.0")),
            Some(&replaced("1.0.0", "1.1.0")),
            &gid("weather"),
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
        &gid("weather"),
        false,
    ) else {
        panic!("expected a rejection");
    };
    assert!(message.contains("already uninstalled"));
    assert!(message.contains("restart"));
}

#[test]
fn unknown_id_cannot_be_uninstalled() {
    let UninstallDecision::Reject(message) = decide_uninstall(None, None, &gid("weather"), false)
    else {
        panic!("expected a rejection");
    };
    assert!(message.contains("unknown gadget id `weather`"));
}

#[test]
fn a_gadget_that_did_not_load_can_be_uninstalled_while_its_archive_is_on_disk() {
    assert_eq!(
        decide_uninstall(None, None, &gid("weather"), true),
        UninstallDecision::Allowed
    );
}

#[test]
fn an_archive_on_disk_does_not_make_a_non_user_gadget_uninstallable() {
    assert!(matches!(
        decide_uninstall(Some(&Registration::System), None, &gid("weather"), true),
        UninstallDecision::Reject(_)
    ));
}

#[test]
fn an_uninstalled_gadget_that_never_loaded_asks_for_a_restart_too() {
    let UninstallDecision::Reject(message) = decide_uninstall(
        None,
        Some(&PendingChange::Uninstalled),
        &gid("weather"),
        false,
    ) else {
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
            decide_uninstall(None, Some(&change), &gid("weather"), true),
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
            decide_uninstall(Some(&registration), None, &gid("weather"), false)
        else {
            panic!("expected a rejection for {registration:?}");
        };
        assert!(message.contains("only user-installed gadgets can be uninstalled"));
    }
}

#[test]
fn a_gadget_without_platforms_runs_on_every_system() {
    let incoming = manifest("1.0.0", "");

    for system in [
        Some(GadgetPlatform::Macos),
        Some(GadgetPlatform::Linux),
        None,
    ] {
        assert_eq!(platform_problem(&incoming, system), None, "{system:?}");
    }
}

#[test]
fn a_gadget_for_another_system_is_refused_with_the_sentence() {
    let incoming = manifest_for(r#"["macos"]"#);

    assert_eq!(
        platform_problem(&incoming, Some(GadgetPlatform::Linux)),
        Some("This gadget runs on macOS only.".to_owned())
    );
    assert_eq!(
        platform_problem(&incoming, None),
        Some("This gadget runs on macOS only.".to_owned())
    );
    assert_eq!(
        platform_problem(&incoming, Some(GadgetPlatform::Macos)),
        None
    );
}

#[test]
fn the_sentence_names_every_system_of_the_list() {
    let incoming = manifest_for(r#"["macos", "linux"]"#);

    assert_eq!(
        platform_problem(&incoming, None),
        Some("This gadget runs on macOS and Linux only.".to_owned())
    );
}

/// A manifest that names `platforms`, a line of the `[gadget]` table.
fn manifest_for(platforms: &str) -> Manifest {
    let hosts_api = api::GADGET_PACKAGE_API.track();
    Manifest::parse(&format!(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "{hosts_api}"
            platforms = {platforms}
            "#
    ))
    .expect("test manifest parses")
}
