// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::registered::Registration;
use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_source::test_helpers::{
    archive_with_manifest, write_archive_without_manifest,
};

fn temp_paths() -> (tempfile::TempDir, InstallPaths) {
    let root = tempfile::tempdir().expect("create temp app data dir");
    let paths = InstallPaths::new(root.path());
    (root, paths)
}

/// Stage `archive_path` next to the test's gadgets dir and install
/// the staged copy, the way a confirmed queue request does.
fn install(
    paths: &InstallPaths,
    registered: &RegisteredGadgets,
    pending: &mut PendingChanges,
    archive_path: &Path,
) -> anyhow::Result<InstalledGadgetInfo> {
    let staging = StagingArea::new(paths.gadgets_dir.with_file_name("install-staging"));
    install_via(paths, registered, pending, &staging, archive_path)
}

fn install_via(
    paths: &InstallPaths,
    registered: &RegisteredGadgets,
    pending: &mut PendingChanges,
    staging: &StagingArea,
    archive_path: &Path,
) -> anyhow::Result<InstalledGadgetInfo> {
    let staged = staging.stage(archive_path)?;
    let result = install_staged(paths, registered, pending, &staged);
    staged.discard();
    result
}

fn manifest_of(archive: &Path) -> Manifest {
    ArchiveSource::open(archive)
        .expect("fixture archive opens")
        .manifest()
        .clone()
}

fn dir_entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|entry| {
                    entry
                        .expect("read dir entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Place a user gadget on disk the way a previous session left it,
/// with some data in its home tree, and return its registration.
fn registered_user_gadget(paths: &InstallPaths, id: &str, version: &str) -> RegisteredGadgets {
    let (_src, archive) = archive_with_manifest(id, version, "");
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::copy(&archive, paths.archive(&gid(id))).expect("place installed archive");
    std::fs::create_dir_all(paths.home(&gid(id))).expect("create gadget home");
    std::fs::write(paths.home(&gid(id)).join("storage.sqlite3"), b"db").expect("write gadget data");
    RegisteredGadgets::from_entries([(
        gid(id),
        Registration::User {
            manifest: Box::new(manifest_of(&archive)),
            is_directory: false,
        },
    )])
}

// =========================================================
// Fresh install
// =========================================================

#[test]
fn install_publishes_the_archive_under_its_manifest_id() {
    let (_root, paths) = temp_paths();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");

    let info = install(
        &paths,
        &RegisteredGadgets::default(),
        &mut PendingChanges::default(),
        &archive,
    )
    .expect("install should succeed");

    assert_eq!(info.id, "weather");
    assert_eq!(info.version, "1.4.0");
    assert_eq!(info.previous_version, None);
    assert_eq!(info.version_relation, None);
    assert!(info.requires_restart);
    assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
    assert_eq!(
        std::fs::read(paths.archive(&gid("weather"))).expect("published archive"),
        std::fs::read(&archive).expect("source archive")
    );
}

/// What a previous session left for a gadget that no longer loads: an
/// archive whose manifest breaks a rule (the version is no semantic
/// version), and data in the gadget's home. Returns the archive's
/// bytes.
fn unloaded_gadget(paths: &InstallPaths, id: &str) -> Vec<u8> {
    let (_src, broken) = archive_with_manifest(id, "nightly", "");
    assert!(
        ArchiveSource::open(&broken).is_err(),
        "the fixture archive must not load"
    );
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::fs::copy(&broken, paths.archive(&gid(id))).expect("place installed archive");
    std::fs::create_dir_all(paths.home(&gid(id))).expect("create gadget home");
    std::fs::write(paths.home(&gid(id)).join("storage.sqlite3"), b"db").expect("write gadget data");
    std::fs::read(&broken).expect("read the broken archive")
}

fn data_kept(paths: &InstallPaths, id: &str) -> bool {
    std::fs::read(paths.home(&gid(id)).join("storage.sqlite3")).is_ok_and(|data| data == b"db")
}

/// Installing a new version over a gadget that no longer loads takes
/// the place of its archive, keeps the old archive as the backup and
/// keeps the gadget's data.
#[test]
fn install_over_a_gadget_whose_manifest_no_longer_loads_keeps_its_archive_as_the_backup() {
    let (_root, paths) = temp_paths();
    let broken = unloaded_gadget(&paths, "weather");
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    let mut pending = PendingChanges::default();

    let info = install(
        &paths,
        &RegisteredGadgets::default(),
        &mut pending,
        &archive,
    )
    .expect("the install goes through");

    assert_eq!(info.version, "1.4.0");
    assert_eq!(info.previous_version, None);
    assert_eq!(
        dir_entries(&paths.gadgets_dir),
        vec![".weather.torchsnap.prev", "weather.torchsnap"]
    );
    assert_eq!(
        std::fs::read(paths.archive(&gid("weather"))).expect("published archive"),
        std::fs::read(&archive).expect("source archive")
    );
    assert_eq!(
        std::fs::read(paths.backup(&gid("weather"))).expect("the backup"),
        broken
    );
    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Replaced { .. })
    ));
    assert!(data_kept(&paths, "weather"));
}

#[test]
fn install_rejects_ids_owned_by_other_source_kinds() {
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
        let (_root, paths) = temp_paths();
        let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
        let registry = RegisteredGadgets::from_entries([(gid("weather"), registration)]);

        let error = install(&paths, &registry, &mut PendingChanges::default(), &archive)
            .expect_err("install over an existing id should fail");

        assert!(format!("{error:#}").contains(expected), "`{error:#}`");
        assert!(dir_entries(&paths.gadgets_dir).is_empty());
    }
}

#[test]
fn install_rejects_a_name_that_looks_like_an_installed_gadget_and_publishes_nothing() {
    let (_root, paths) = temp_paths();
    // The installed gadget is "Gadget weather"; the incoming one
    // takes the same name under another id, with a Cyrillic letter.
    let (_first, installed) = archive_with_manifest("weather", "1.0.0", "");
    let registry = RegisteredGadgets::from_entries([(
        gid("weather"),
        Registration::User {
            manifest: Box::new(manifest_of(&installed)),
            is_directory: false,
        },
    )]);
    let manifest = r#"
            [gadget]
            id = "shell"
            name = "Gadget w\u0435ather"
            description = "Look-alike"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
        "#;
    let (_second, renamed) = torchsnap_gadget_source::test_helpers::write_archive(
        manifest,
        &[("gadget.wasm", b"fake wasm")],
    );

    let error = install(&paths, &registry, &mut PendingChanges::default(), &renamed)
        .expect_err("a look-alike name is refused");

    assert!(
        format!("{error:#}").contains("looks like \"Gadget weather\""),
        "`{error:#}`"
    );
    assert!(dir_entries(&paths.gadgets_dir).is_empty());
}

#[test]
fn install_rejects_a_file_that_is_not_a_zip() {
    let (_root, paths) = temp_paths();
    let source = tempfile::tempdir().expect("create source dir");
    let not_a_zip = source.path().join("weather.torchsnap");
    std::fs::write(&not_a_zip, b"definitely not a zip").expect("write source file");

    let result = install(
        &paths,
        &RegisteredGadgets::default(),
        &mut PendingChanges::default(),
        &not_a_zip,
    );

    assert!(result.is_err());
    assert!(dir_entries(&paths.gadgets_dir).is_empty());
}

#[test]
fn install_rejects_an_archive_without_manifest() {
    let (_root, paths) = temp_paths();
    let (_src, archive) = write_archive_without_manifest(&[("README.md", b"no manifest here")]);

    let result = install(
        &paths,
        &RegisteredGadgets::default(),
        &mut PendingChanges::default(),
        &archive,
    );

    assert!(result.is_err());
    assert!(dir_entries(&paths.gadgets_dir).is_empty());
}

// =========================================================
// Replace
// =========================================================

#[test]
fn installing_another_version_replaces_and_keeps_the_data() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");

    let info = install(&paths, &registry, &mut PendingChanges::default(), &v2)
        .expect("replace should succeed");

    assert_eq!(info.version, "2.0.0");
    assert_eq!(info.previous_version.as_deref(), Some("1.0.0"));
    assert_eq!(info.version_relation, Some(VersionRelation::Upgrade));
    assert_eq!(
        manifest_of(&paths.archive(&gid("weather"))).gadget.version,
        "2.0.0"
    );
    assert!(paths.home(&gid("weather")).join("storage.sqlite3").exists());
}

#[test]
fn a_pending_install_can_be_replaced_before_restart() {
    let (_root, paths) = temp_paths();
    let registry = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_a, v1) = archive_with_manifest("weather", "1.0.0", "");
    let (_b, v2) = archive_with_manifest("weather", "1.1.0", "");
    install(&paths, &registry, &mut pending, &v1).expect("fresh install");

    let info = install(&paths, &registry, &mut pending, &v2).expect("replace of pending install");

    assert_eq!(info.previous_version.as_deref(), Some("1.0.0"));
    assert_eq!(
        manifest_of(&paths.archive(&gid("weather"))).gadget.version,
        "1.1.0"
    );
}

#[test]
fn replace_is_rejected_for_a_gadget_installed_as_a_directory() {
    let (_root, paths) = temp_paths();
    let (_src, v1) = archive_with_manifest("weather", "1.0.0", "");
    std::fs::create_dir_all(paths.directory(&gid("weather"))).expect("create directory form");
    let registry = RegisteredGadgets::from_entries([(
        gid("weather"),
        Registration::User {
            manifest: Box::new(manifest_of(&v1)),
            is_directory: true,
        },
    )]);
    let (_b, v2) = archive_with_manifest("weather", "2.0.0", "");

    let error = install(&paths, &registry, &mut PendingChanges::default(), &v2)
        .expect_err("replace over a directory form should fail");

    assert!(format!("{error:#}").contains("installed as a directory"));
    assert!(!paths.archive(&gid("weather")).exists());
}

// =========================================================
// Undo
// =========================================================

#[test]
fn undo_of_a_replace_restores_the_running_version() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let mut pending = PendingChanges::default();
    let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
    install(&paths, &registry, &mut pending, &v2).expect("replace");

    let undone =
        undo(&paths, &registry, &mut pending, &gid("weather")).expect("undo should succeed");

    assert_eq!(undone.restored_version.as_deref(), Some("1.0.0"));
    assert_eq!(
        manifest_of(&paths.archive(&gid("weather"))).gadget.version,
        "1.0.0"
    );
    assert!(pending.get(&gid("weather")).is_none());
    // The version that loaded at startup is back on disk.
    assert!(!undone.requires_restart);
}

#[test]
fn undo_of_a_fresh_install_removes_it() {
    let (_root, paths) = temp_paths();
    let registry = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_src, v1) = archive_with_manifest("weather", "1.0.0", "");
    install(&paths, &registry, &mut pending, &v1).expect("fresh install");

    let undone =
        undo(&paths, &registry, &mut pending, &gid("weather")).expect("undo should succeed");

    assert_eq!(undone.restored_version, None);
    assert!(!paths.archive(&gid("weather")).exists());
    assert!(pending.get(&gid("weather")).is_none());
    assert!(!undone.requires_restart);
}

#[test]
fn undo_of_a_replaced_pending_install_restores_the_first_install() {
    let (_root, paths) = temp_paths();
    let registry = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_a, v1) = archive_with_manifest("weather", "1.0.0", "");
    let (_b, v2) = archive_with_manifest("weather", "1.1.0", "");
    install(&paths, &registry, &mut pending, &v1).expect("fresh install");
    install(&paths, &registry, &mut pending, &v2).expect("replace");

    let undone =
        undo(&paths, &registry, &mut pending, &gid("weather")).expect("undo should succeed");

    assert_eq!(undone.restored_version.as_deref(), Some("1.0.0"));
    // The first install is still new since startup.
    assert!(undone.requires_restart);
    assert!(matches!(
        pending.get(&gid("weather")).and_then(pending::PendingChange::manifest),
        Some(m) if m.gadget.version == "1.0.0"
    ));
}

#[test]
fn undo_of_a_reinstall_after_uninstall_returns_to_uninstalled() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let mut pending = PendingChanges::default();
    uninstall(&paths, &registry, &mut pending, &gid("weather")).expect("uninstall");
    let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
    install(&paths, &registry, &mut pending, &v2).expect("reinstall");

    let undone =
        undo(&paths, &registry, &mut pending, &gid("weather")).expect("undo should succeed");

    // The uninstall from before the reinstall still waits for a restart.
    assert!(undone.requires_restart);
    assert!(!paths.archive(&gid("weather")).exists());
    assert!(paths.uninstall_marker(&gid("weather")).exists());
    assert!(matches!(
        pending.get(&gid("weather")),
        Some(pending::PendingChange::Uninstalled)
    ));
}

#[test]
fn undo_of_an_uninstall_brings_the_gadget_back() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let mut pending = PendingChanges::default();
    uninstall(&paths, &registry, &mut pending, &gid("weather")).expect("uninstall");

    let undone =
        undo(&paths, &registry, &mut pending, &gid("weather")).expect("undo should succeed");

    assert_eq!(undone.restored_version.as_deref(), Some("1.0.0"));
    assert!(!undone.requires_restart);
    assert_eq!(
        manifest_of(&paths.archive(&gid("weather"))).gadget.version,
        "1.0.0"
    );
    assert!(!paths.uninstall_marker(&gid("weather")).exists());
    assert!(pending.get(&gid("weather")).is_none());
}

#[test]
fn undo_of_an_uninstall_after_a_replace_returns_to_the_startup_version() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let mut pending = PendingChanges::default();
    let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
    install(&paths, &registry, &mut pending, &v2).expect("replace");
    uninstall(&paths, &registry, &mut pending, &gid("weather")).expect("uninstall");

    let undone =
        undo(&paths, &registry, &mut pending, &gid("weather")).expect("undo should succeed");

    assert_eq!(undone.restored_version.as_deref(), Some("1.0.0"));
    assert!(pending.get(&gid("weather")).is_none());
}

/// Overwrite the backup of `id` with bytes that are no archive, so the
/// manifest of what an undo restores cannot be read.
fn corrupt_backup(paths: &InstallPaths, id: &str) {
    std::fs::write(paths.backup(&gid(id)), b"not an archive").expect("overwrite the backup");
}

#[test]
fn undo_of_a_replace_succeeds_when_the_restored_manifest_cannot_be_read() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let mut pending = PendingChanges::default();
    let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
    install(&paths, &registry, &mut pending, &v2).expect("replace");
    corrupt_backup(&paths, "weather");

    let undone = undo(&paths, &registry, &mut pending, &gid("weather"))
        .expect("the files are back, so the undo happened");

    assert_eq!(undone.restored_version, None);
    assert!(!undone.requires_restart);
    assert_eq!(
        std::fs::read(paths.archive(&gid("weather"))).expect("restored archive"),
        b"not an archive"
    );
    assert!(!paths.backup(&gid("weather")).exists());
    assert!(pending.get(&gid("weather")).is_none());
}

#[test]
fn undo_of_an_uninstall_succeeds_when_the_restored_manifest_cannot_be_read() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let mut pending = PendingChanges::default();
    uninstall(&paths, &registry, &mut pending, &gid("weather")).expect("uninstall");
    corrupt_backup(&paths, "weather");

    let undone = undo(&paths, &registry, &mut pending, &gid("weather"))
        .expect("the files are back, so the undo happened");

    assert_eq!(undone.restored_version, None);
    assert!(!undone.requires_restart);
    assert_eq!(
        std::fs::read(paths.archive(&gid("weather"))).expect("restored archive"),
        b"not an archive"
    );
    assert!(!paths.uninstall_marker(&gid("weather")).exists());
    assert!(pending.get(&gid("weather")).is_none());
}

#[test]
fn undo_of_a_replaced_pending_install_fails_untouched_when_the_backup_cannot_be_read() {
    // The pending record needs the first install's manifest, so an
    // unreadable backup is a real failure and nothing may have moved.
    let (_root, paths) = temp_paths();
    let registry = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_a, v1) = archive_with_manifest("weather", "1.0.0", "");
    let (_b, v2) = archive_with_manifest("weather", "1.1.0", "");
    install(&paths, &registry, &mut pending, &v1).expect("fresh install");
    install(&paths, &registry, &mut pending, &v2).expect("replace");
    corrupt_backup(&paths, "weather");

    let error = undo(&paths, &registry, &mut pending, &gid("weather"))
        .expect_err("the first install cannot be recorded");

    assert!(format!("{error:#}").contains("manifest"), "{error:#}");
    assert_eq!(
        manifest_of(&paths.archive(&gid("weather"))).gadget.version,
        "1.1.0"
    );
    assert!(paths.backup(&gid("weather")).exists());
    assert!(matches!(
        pending.get(&gid("weather")).and_then(pending::PendingChange::manifest),
        Some(m) if m.gadget.version == "1.1.0"
    ));
}

#[test]
fn undo_without_a_change_in_this_session_is_rejected() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");

    let error = undo(
        &paths,
        &registry,
        &mut PendingChanges::default(),
        &gid("weather"),
    )
    .expect_err("nothing to undo");

    assert!(format!("{error:#}").contains("nothing to undo"));
}

// =========================================================
// Uninstall
// =========================================================

#[test]
fn uninstall_removes_both_forms_and_defers_the_state_cleanup() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    std::fs::create_dir_all(paths.directory(&gid("weather"))).expect("create directory form");

    let result = uninstall(
        &paths,
        &registry,
        &mut PendingChanges::default(),
        &gid("weather"),
    )
    .expect("uninstall should succeed");

    assert!(result.requires_restart);
    assert_eq!(
        dir_entries(&paths.gadgets_dir),
        vec![".weather.torchsnap.prev", ".weather.uninstall"]
    );
    assert!(paths.home(&gid("weather")).join("storage.sqlite3").exists());
}

#[test]
fn uninstall_rejects_unknown_ids_and_non_user_gadgets() {
    let (_root, paths) = temp_paths();
    let registry =
        RegisteredGadgets::from_entries([(gid("clipboard-manager"), Registration::Builtin)]);

    let unknown = uninstall(
        &paths,
        &registry,
        &mut PendingChanges::default(),
        &gid("weather"),
    )
    .expect_err("unknown id");
    assert!(format!("{unknown:#}").contains("unknown gadget id `weather`"));

    let builtin = uninstall(
        &paths,
        &registry,
        &mut PendingChanges::default(),
        &gid("clipboard-manager"),
    )
    .expect_err("builtin");
    assert!(format!("{builtin:#}").contains("only user-installed gadgets can be uninstalled"));
}

// =========================================================
// Changes before restart
// =========================================================

#[test]
fn a_gadget_installed_in_this_session_can_be_uninstalled_again() {
    let (_root, paths) = temp_paths();
    let registry = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    install(&paths, &registry, &mut pending, &archive).expect("install should succeed");

    uninstall(&paths, &registry, &mut pending, &gid("weather"))
        .expect("uninstall of a pending install should succeed");

    assert!(!paths.archive(&gid("weather")).exists());
    assert!(pending.get(&gid("weather")).is_none());
    // With the record gone, the same file installs fresh again.
    let info =
        install(&paths, &registry, &mut pending, &archive).expect("reinstall should succeed");
    assert_eq!(info.previous_version, None);
}

#[test]
fn an_uninstalled_gadget_can_be_reinstalled_before_restart() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let mut pending = PendingChanges::default();
    uninstall(&paths, &registry, &mut pending, &gid("weather")).expect("uninstall should succeed");
    let (_src, archive) = archive_with_manifest("weather", "1.5.0", "");

    let info = install(&paths, &registry, &mut pending, &archive)
        .expect("reinstall after uninstall should succeed");

    assert_eq!(info.version, "1.5.0");
    assert_eq!(info.previous_version, None);
    assert!(paths.archive(&gid("weather")).exists());
}

#[test]
fn a_second_uninstall_before_restart_asks_for_a_restart() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let mut pending = PendingChanges::default();
    uninstall(&paths, &registry, &mut pending, &gid("weather")).expect("uninstall should succeed");

    let error = uninstall(&paths, &registry, &mut pending, &gid("weather"))
        .expect_err("a second uninstall should be rejected");

    assert!(format!("{error:#}").contains("already uninstalled"));
}

// =========================================================
// Staging
// =========================================================

#[test]
fn install_leaves_no_staged_copy_behind() {
    let (root, paths) = temp_paths();
    let staging = StagingArea::new(root.path().join("install-staging"));
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");

    install_via(
        &paths,
        &RegisteredGadgets::default(),
        &mut PendingChanges::default(),
        &staging,
        &archive,
    )
    .expect("install should succeed");

    assert!(dir_entries(&root.path().join("install-staging")).is_empty());
}

#[test]
fn a_rejected_install_leaves_no_staged_copy_behind() {
    let (root, paths) = temp_paths();
    let staging = StagingArea::new(root.path().join("install-staging"));
    let (_src, archive) = archive_with_manifest("clipboard-manager", "1.0.0", "");
    let registry =
        RegisteredGadgets::from_entries([(gid("clipboard-manager"), Registration::Builtin)]);

    install_via(
        &paths,
        &registry,
        &mut PendingChanges::default(),
        &staging,
        &archive,
    )
    .expect_err("builtin id must be rejected");

    assert!(dir_entries(&root.path().join("install-staging")).is_empty());
}

// =========================================================
// Pending overview
// =========================================================

#[test]
fn the_pending_overview_names_each_gadget_and_its_versions() {
    let (_root, paths) = temp_paths();
    let mut registry = registered_user_gadget(&paths, "weather", "1.0.0");
    registry = RegisteredGadgets::from_entries([
        (
            gid("weather"),
            registry.get(&gid("weather")).cloned().expect("registered"),
        ),
        (
            gid("zerotier"),
            registered_user_gadget(&paths, "zerotier", "0.1.0")
                .get(&gid("zerotier"))
                .cloned()
                .expect("registered"),
        ),
    ]);
    let mut pending = PendingChanges::default();
    let (_a, weather_v2) = archive_with_manifest("weather", "2.0.0", "");
    let (_b, calendar) = archive_with_manifest("calendar", "1.0.0", "");
    install(&paths, &registry, &mut pending, &weather_v2).expect("replace");
    install(&paths, &registry, &mut pending, &calendar).expect("fresh install");
    uninstall(&paths, &registry, &mut pending, &gid("zerotier")).expect("uninstall");

    let overview = pending_overview(&pending, &registry);

    let weather = &overview["weather"];
    assert_eq!(weather.kind, pending::PendingKind::Replaced);
    assert_eq!(weather.version.as_deref(), Some("2.0.0"));
    assert_eq!(weather.previous_version.as_deref(), Some("1.0.0"));

    let calendar = &overview["calendar"];
    assert_eq!(calendar.kind, pending::PendingKind::Installed);
    assert_eq!(calendar.name, "Gadget calendar");
    assert_eq!(calendar.version.as_deref(), Some("1.0.0"));
    assert_eq!(calendar.previous_version, None);

    let zerotier = &overview["zerotier"];
    assert_eq!(zerotier.kind, pending::PendingKind::Uninstalled);
    assert_eq!(zerotier.version, None);
    assert_eq!(zerotier.previous_version.as_deref(), Some("0.1.0"));

    assert_eq!(
        serde_json::to_value(zerotier).expect("serializes"),
        serde_json::json!({
            "kind": "uninstalled",
            "name": "Gadget zerotier",
            "description": "Test gadget zerotier",
            "version": null,
            "previousVersion": "0.1.0"
        })
    );
}

// =========================================================
// GadgetInstaller
// =========================================================

#[test]
fn the_installer_publishes_the_overview_after_uninstall_and_undo() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let installer = GadgetInstaller::new(paths, registry);
    let mut overview = installer.subscribe_pending();
    assert!(overview.borrow_and_update().is_empty());

    installer.uninstall(&gid("weather")).expect("uninstall");

    assert!(overview.has_changed().expect("installer is alive"));
    assert_eq!(
        overview.borrow_and_update()["weather"].kind,
        pending::PendingKind::Uninstalled
    );
    assert_eq!(installer.pending_overview().len(), 1);

    installer.undo(&gid("weather")).expect("undo");

    assert!(overview.has_changed().expect("installer is alive"));
    assert!(overview.borrow_and_update().is_empty());
}

#[test]
fn a_rejected_uninstall_leaves_the_overview_empty() {
    let (_root, paths) = temp_paths();
    let installer = GadgetInstaller::new(paths, RegisteredGadgets::default());

    installer
        .uninstall(&gid("weather"))
        .expect_err("unknown id");

    assert!(installer.pending_overview().is_empty());
}

// =========================================================
// Restart to apply
// =========================================================

#[test]
fn restart_leaves_the_reopen_marker_before_it_relaunches() {
    let (_root, paths) = temp_paths();
    let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());
    let mut marker_seen_by_relaunch = false;

    installer
        .restart_to_apply(|| {
            marker_seen_by_relaunch = paths.reopen_settings_marker.exists();
            Ok(())
        })
        .expect("restart");

    assert!(marker_seen_by_relaunch);
}

#[test]
fn the_reopen_marker_is_consumed_once_at_the_next_start() {
    let (_root, paths) = temp_paths();
    let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());
    installer.restart_to_apply(|| Ok(())).expect("restart");

    assert!(take_reopen_marker(&paths).expect("first start"));
    assert!(!take_reopen_marker(&paths).expect("second start"));
    assert!(!paths.reopen_settings_marker.exists());
}

#[test]
fn a_start_without_a_restart_finds_no_reopen_marker() {
    let (_root, paths) = temp_paths();

    assert!(!take_reopen_marker(&paths).expect("start"));
}

#[test]
fn a_marker_that_cannot_be_written_does_not_stop_the_relaunch() {
    let (root, _) = temp_paths();
    // The app data directory is a regular file, so nothing can be
    // created below it.
    let blocked = root.path().join("blocked");
    std::fs::write(&blocked, b"").expect("write blocker");
    let installer = GadgetInstaller::new(InstallPaths::new(&blocked), RegisteredGadgets::default());
    let mut relaunched = false;

    installer
        .restart_to_apply(|| {
            relaunched = true;
            Ok(())
        })
        .expect("restart goes ahead");

    assert!(relaunched);
}

#[test]
fn a_failed_relaunch_is_reported() {
    let (_root, paths) = temp_paths();
    let installer = GadgetInstaller::new(paths, RegisteredGadgets::default());

    let error = installer
        .restart_to_apply(|| anyhow::bail!("exec failed"))
        .expect_err("relaunch failure surfaces");

    assert!(format!("{error:#}").contains("exec failed"));
}

// =========================================================
// Failures name the gadget and the step
// =========================================================

/// Takes the write permission off a directory until it drops, so
/// every rename into or out of it fails.
#[cfg(unix)]
struct ReadOnly(std::path::PathBuf);

#[cfg(unix)]
impl ReadOnly {
    fn new(dir: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555))
            .expect("make the directory read-only");
        Self(dir.to_path_buf())
    }
}

#[cfg(unix)]
impl Drop for ReadOnly {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755))
            .expect("make the directory writable again");
    }
}

/// Asserts that `error` starts with `prefix` and that an `io::Error`
/// is among its sources.
fn assert_io_failure_after(prefix: &str, error: anyhow::Error) {
    let chain = format!("{error:#}");
    assert!(
        chain.starts_with(prefix),
        "expected `{prefix}` first: {chain}"
    );
    assert!(
        torchsnap_base::error::find_source::<std::io::Error>(error.as_ref()).is_some(),
        "no io::Error among the sources of {chain}"
    );
}

#[test]
fn a_fresh_install_that_cannot_publish_names_the_gadget() {
    let (_root, paths) = temp_paths();
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    std::fs::write(&paths.gadgets_dir, b"a file where the directory belongs")
        .expect("block the gadgets directory");

    let error = install(
        &paths,
        &RegisteredGadgets::default(),
        &mut PendingChanges::default(),
        &archive,
    )
    .expect_err("the gadgets directory cannot be created");

    assert_io_failure_after(
        "install `weather`: create the user gadgets directory",
        error,
    );
}

#[cfg(unix)]
#[test]
fn a_replace_that_cannot_publish_names_the_gadget() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
    let _locked = ReadOnly::new(&paths.gadgets_dir);

    let error = install(&paths, &registry, &mut PendingChanges::default(), &v2)
        .expect_err("the gadgets directory is read-only");

    assert_io_failure_after(
        "replace `weather` with the new version: keep the replaced archive as a backup",
        error,
    );
}

#[cfg(unix)]
#[test]
fn an_undo_that_cannot_restore_the_backup_names_the_gadget() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let mut pending = PendingChanges::default();
    let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
    install(&paths, &registry, &mut pending, &v2).expect("replace");
    let _locked = ReadOnly::new(&paths.gadgets_dir);

    let error = undo(&paths, &registry, &mut pending, &gid("weather"))
        .expect_err("the gadgets directory is read-only");

    assert_io_failure_after(
        "restore the backup of `weather`: restore the backed-up archive",
        error,
    );
}

#[cfg(unix)]
#[test]
fn an_undo_that_cannot_remove_a_fresh_install_names_the_gadget() {
    let (_root, paths) = temp_paths();
    let registry = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_src, v1) = archive_with_manifest("weather", "1.0.0", "");
    install(&paths, &registry, &mut pending, &v1).expect("fresh install");
    let _locked = ReadOnly::new(&paths.gadgets_dir);

    let error = undo(&paths, &registry, &mut pending, &gid("weather"))
        .expect_err("the gadgets directory is read-only");

    assert_io_failure_after(
        "remove the archive of `weather`: remove the installed archive",
        error,
    );
}

#[cfg(unix)]
#[test]
fn an_uninstall_that_cannot_remove_the_archive_names_the_gadget() {
    let (_root, paths) = temp_paths();
    let registry = registered_user_gadget(&paths, "weather", "1.0.0");
    let _locked = ReadOnly::new(&paths.gadgets_dir);

    let error = uninstall(
        &paths,
        &registry,
        &mut PendingChanges::default(),
        &gid("weather"),
    )
    .expect_err("the gadgets directory is read-only");

    assert_io_failure_after(
        "uninstall `weather`: keep the gadget archive for undo",
        error,
    );
}

// =========================================================
// A gadget that no longer loads
// =========================================================

/// The uninstall the banner of a failed load runs: an archive without a
/// registration or a record may go.
fn uninstall_unloaded_id(
    paths: &InstallPaths,
    registered: &RegisteredGadgets,
    pending: &mut PendingChanges,
    gadget_id: &str,
) -> anyhow::Result<UninstallResult> {
    uninstall_with(paths, registered, pending, &gid(gadget_id), true)
}

#[test]
fn uninstalling_a_gadget_that_no_longer_loads_keeps_its_archive_as_the_backup_and_its_data_until_restart()
 {
    let (_root, paths) = temp_paths();
    let broken = unloaded_gadget(&paths, "weather");
    let mut pending = PendingChanges::default();

    let result = uninstall_unloaded_id(
        &paths,
        &RegisteredGadgets::default(),
        &mut pending,
        "weather",
    )
    .expect("the uninstall goes through");

    assert!(result.requires_restart);
    assert_eq!(
        dir_entries(&paths.gadgets_dir),
        vec![".weather.torchsnap.prev", ".weather.uninstall"]
    );
    assert_eq!(
        std::fs::read(paths.backup(&gid("weather"))).expect("the backup"),
        broken
    );
    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Uninstalled)
    ));
    assert!(data_kept(&paths, "weather"), "data stays until the restart");

    let settings = torchsnap_settings::memory::MemorySettings::with_keys(&[]);
    let cleaned = process_uninstall_markers(&paths, &settings).expect("the next start cleans up");

    assert_eq!(cleaned, vec![gid("weather")]);
    assert!(!paths.home(&gid("weather")).exists());
}

#[test]
fn undoing_the_uninstall_of_a_gadget_that_no_longer_loads_restores_its_archive() {
    let (_root, paths) = temp_paths();
    let broken = unloaded_gadget(&paths, "weather");
    let registered = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

    let undone = undo(&paths, &registered, &mut pending, &gid("weather"))
        .expect("the undo restores the archive although it does not load");

    assert_eq!(undone.restored_version, None);
    assert!(!undone.requires_restart);
    assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
    assert_eq!(
        std::fs::read(paths.archive(&gid("weather"))).expect("restored archive"),
        broken
    );
    assert!(pending.get(&gid("weather")).is_none());
    assert!(data_kept(&paths, "weather"));
}

#[test]
fn a_second_uninstall_of_a_gadget_that_no_longer_loads_asks_for_a_restart() {
    let (_root, paths) = temp_paths();
    unloaded_gadget(&paths, "weather");
    let registered = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

    let error = uninstall_unloaded_id(&paths, &registered, &mut pending, "weather")
        .expect_err("a second uninstall is refused");

    assert!(format!("{error:#}").contains("already uninstalled"));
}

#[test]
fn an_archive_of_a_bundled_id_that_did_not_load_is_not_uninstalled() {
    // The uninstall's marker deletes the data of the id, which is the
    // bundled gadget's, not the archive's.
    let (_root, paths) = temp_paths();
    unloaded_gadget(&paths, "weather");
    let registered = RegisteredGadgets::default().with_bundled_ids(vec![gid("weather")]);
    let mut pending = PendingChanges::default();

    let error = uninstall_unloaded_id(&paths, &registered, &mut pending, "weather")
        .expect_err("the id belongs to a bundled gadget");

    assert!(format!("{error:#}").contains("reserved"), "{error:#}");
    assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
    assert!(pending.get(&gid("weather")).is_none());
    assert!(data_kept(&paths, "weather"));
}

#[test]
fn an_archive_of_a_bundled_id_is_not_installed_although_that_gadget_did_not_load() {
    let (_root, paths) = temp_paths();
    let registered = RegisteredGadgets::default().with_bundled_ids(vec![gid("weather")]);
    let mut pending = PendingChanges::default();
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    let error = install(&paths, &registered, &mut pending, &archive)
        .expect_err("the id belongs to a bundled gadget");

    assert!(format!("{error:#}").contains("reserved"), "{error:#}");
    assert!(dir_entries(&paths.gadgets_dir).is_empty());
    assert!(pending.get(&gid("weather")).is_none());
}

/// The archive path of the id `a/../../outside` is `<root>/outside.torchsnap`
/// once `gadgets/a` and `gadgets/.a` exist, and so are its backup and
/// directory paths. The paths take a `GadgetId`, and an id that climbs out
/// of the gadgets directory is none, so no path is built from it.
#[test]
fn an_id_that_climbs_out_of_the_gadgets_directory_is_no_gadget_id() {
    let (_root, paths) = temp_paths();

    for id in ["a/../../outside", "..", "../x", "a\\b", "/abs", "a/b", ""] {
        assert!(GadgetId::new(id).is_err(), "{id:?} is a gadget id");
        let archive = paths.gadgets_dir.join(format!("{id}.torchsnap"));
        assert_eq!(paths.unloaded_archive_id(&archive), None, "{id:?}");
    }
}

#[test]
fn a_directory_named_like_an_archive_is_not_uninstalled() {
    let (_root, paths) = temp_paths();
    std::fs::create_dir_all(paths.archive(&gid("weather"))).expect("create the directory");
    std::fs::write(paths.archive(&gid("weather")).join("keep"), b"keep").expect("write inside");

    let error = uninstall_unloaded_id(
        &paths,
        &RegisteredGadgets::default(),
        &mut PendingChanges::default(),
        "weather",
    )
    .expect_err("a directory is no archive");

    assert!(format!("{error:#}").contains("unknown gadget id"));
    assert_eq!(
        std::fs::read(paths.archive(&gid("weather")).join("keep")).expect("stays"),
        b"keep"
    );
}

#[test]
fn undoing_an_install_over_a_gadget_that_no_longer_loads_restores_it() {
    let (_root, paths) = temp_paths();
    let broken = unloaded_gadget(&paths, "weather");
    let registered = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    install(&paths, &registered, &mut pending, &archive).expect("install");

    let undone =
        undo(&paths, &registered, &mut pending, &gid("weather")).expect("the undo restores it");

    assert_eq!(undone.restored_version, None);
    assert!(!undone.requires_restart);
    assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
    assert_eq!(
        std::fs::read(paths.archive(&gid("weather"))).expect("restored archive"),
        broken
    );
    assert!(pending.get(&gid("weather")).is_none());
    assert!(data_kept(&paths, "weather"));
}

#[test]
fn an_install_over_a_gadget_that_no_longer_loads_can_be_uninstalled_and_that_undone() {
    let (_root, paths) = temp_paths();
    let broken = unloaded_gadget(&paths, "weather");
    let registered = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    install(&paths, &registered, &mut pending, &archive).expect("install");

    uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

    assert_eq!(
        dir_entries(&paths.gadgets_dir),
        vec![".weather.torchsnap.prev", ".weather.uninstall"]
    );
    assert_eq!(
        std::fs::read(paths.backup(&gid("weather"))).expect("the backup"),
        broken
    );
    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Uninstalled)
    ));

    undo(&paths, &registered, &mut pending, &gid("weather")).expect("undo");

    assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
    assert_eq!(
        std::fs::read(paths.archive(&gid("weather"))).expect("restored archive"),
        broken
    );
    assert!(pending.get(&gid("weather")).is_none());
    assert!(data_kept(&paths, "weather"));
}

#[test]
fn undoing_a_reinstall_over_a_gadget_that_no_longer_loads_returns_to_uninstalled() {
    let (_root, paths) = temp_paths();
    let broken = unloaded_gadget(&paths, "weather");
    let registered = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    install(&paths, &registered, &mut pending, &archive).expect("reinstall");
    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Reinstalled { .. })
    ));

    let undone = undo(&paths, &registered, &mut pending, &gid("weather")).expect("undo");

    assert!(undone.requires_restart);
    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Uninstalled)
    ));
    assert_eq!(
        dir_entries(&paths.gadgets_dir),
        vec![".weather.torchsnap.prev", ".weather.uninstall"]
    );
    assert_eq!(
        std::fs::read(paths.backup(&gid("weather"))).expect("the backup"),
        broken
    );
}

/// A symlinked archive is moved and removed as the link; what it points
/// to is never touched, not by the uninstall, the undo or the cleanup
/// at the next start.
#[cfg(unix)]
#[test]
fn a_gadget_that_no_longer_loads_behind_a_symlink_leaves_its_target_alone() {
    let (root, paths) = temp_paths();
    let (_src, broken) = archive_with_manifest("weather", "nightly", "");
    let target = root.path().join("elsewhere.torchsnap");
    std::fs::copy(&broken, &target).expect("place the target");
    let target_bytes = std::fs::read(&target).expect("read the target");
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::os::unix::fs::symlink(&target, paths.archive(&gid("weather"))).expect("create the link");
    std::fs::create_dir_all(paths.home(&gid("weather"))).expect("create gadget home");
    let registered = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let target_is_untouched = || {
        std::fs::read(&target).is_ok_and(|bytes| bytes == target_bytes)
            && std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_file())
    };

    uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

    assert!(
        std::fs::symlink_metadata(paths.backup(&gid("weather")))
            .expect("the backup")
            .is_symlink(),
        "the link itself is the backup"
    );
    assert!(!paths.archive(&gid("weather")).exists());
    assert!(target_is_untouched());

    undo(&paths, &registered, &mut pending, &gid("weather")).expect("undo");

    assert!(
        std::fs::symlink_metadata(paths.archive(&gid("weather")))
            .expect("the restored archive")
            .is_symlink()
    );
    assert!(target_is_untouched());

    uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall again");
    let settings = torchsnap_settings::memory::MemorySettings::with_keys(&[]);
    process_uninstall_markers(&paths, &settings).expect("the next start cleans up");

    assert!(!paths.home(&gid("weather")).exists());
    assert!(target_is_untouched());
}

// The link is made with the Unix call, so the test exists only where
// that call does.
#[cfg(unix)]
#[test]
fn an_install_over_a_symlinked_gadget_that_no_longer_loads_keeps_the_link_as_the_backup() {
    let (root, paths) = temp_paths();
    let (_src, broken) = archive_with_manifest("weather", "nightly", "");
    let target = root.path().join("elsewhere.torchsnap");
    std::fs::copy(&broken, &target).expect("place the target");
    let target_bytes = std::fs::read(&target).expect("read the target");
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::os::unix::fs::symlink(&target, paths.archive(&gid("weather"))).expect("create the link");
    let registered = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_new, archive) = archive_with_manifest("weather", "1.4.0", "");

    install(&paths, &registered, &mut pending, &archive).expect("install");

    assert!(
        std::fs::symlink_metadata(paths.backup(&gid("weather")))
            .expect("the backup")
            .is_symlink()
    );
    assert!(
        std::fs::symlink_metadata(paths.archive(&gid("weather")))
            .expect("the new archive")
            .is_file()
    );
    assert_eq!(std::fs::read(&target).expect("target"), target_bytes);

    undo(&paths, &registered, &mut pending, &gid("weather")).expect("undo");

    assert!(
        std::fs::symlink_metadata(paths.archive(&gid("weather")))
            .expect("the restored link")
            .is_symlink()
    );
    assert_eq!(std::fs::read(&target).expect("target"), target_bytes);
}

// =========================================================
// Uninstalling a failed load by its archive path
// =========================================================

#[test]
fn the_installer_uninstalls_a_failed_load_by_its_archive_path_and_names_it_by_its_id() {
    let (_root, paths) = temp_paths();
    unloaded_gadget(&paths, "weather");
    let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());

    let result = installer
        .uninstall_unloaded(&paths.archive(&gid("weather")))
        .expect("the uninstall goes through");

    assert!(result.requires_restart);
    assert_eq!(
        installer.pending_overview().get("weather"),
        Some(&PendingGadget {
            kind: pending::PendingKind::Uninstalled,
            name: "weather".to_owned(),
            description: String::new(),
            version: None,
            previous_version: None,
        })
    );
    assert!(paths.backup(&gid("weather")).exists());
}

#[test]
fn a_failed_load_whose_id_another_gadget_runs_under_is_not_uninstalled() {
    let (_root, paths) = temp_paths();
    // `foo.torchsnap` does not load, while `other.torchsnap` holds a
    // healthy gadget whose manifest id is `foo`.
    let registered = registered_user_gadget(&paths, "foo", "1.0.0");
    std::fs::remove_file(paths.archive(&gid("foo"))).expect("move the healthy archive away");
    let (_src, broken) = archive_with_manifest("foo", "nightly", "");
    std::fs::copy(&broken, paths.archive(&gid("foo"))).expect("place the broken archive");
    let installer = GadgetInstaller::new(paths.clone(), registered);

    let error = installer
        .uninstall_unloaded(&paths.archive(&gid("foo")))
        .expect_err("a loaded gadget owns the id");

    assert!(format!("{error:#}").contains("loaded"));
    assert_eq!(dir_entries(&paths.gadgets_dir), vec!["foo.torchsnap"]);
    assert!(data_kept(&paths, "foo"));
    assert!(installer.pending_overview().is_empty());
}

#[test]
fn a_failed_load_with_a_change_waiting_for_its_id_is_not_uninstalled_again() {
    let (_root, paths) = temp_paths();
    unloaded_gadget(&paths, "weather");
    let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());
    installer
        .uninstall_unloaded(&paths.archive(&gid("weather")))
        .expect("uninstall");
    let before = dir_entries(&paths.gadgets_dir);

    let error = installer
        .uninstall_unloaded(&paths.archive(&gid("weather")))
        .expect_err("a change waits");

    assert!(format!("{error:#}").contains("waiting"));
    assert_eq!(dir_entries(&paths.gadgets_dir), before);
}

#[test]
fn a_path_that_is_no_archive_of_the_gadgets_directory_is_not_uninstalled() {
    let (root, paths) = temp_paths();
    unloaded_gadget(&paths, "weather");
    let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());
    let stray = root.path().join("weather.torchsnap");
    std::fs::write(&stray, b"elsewhere").expect("write the stray file");

    for path in [
        stray.clone(),
        paths.directory(&gid("weather")),
        paths.backup(&gid("weather")),
        paths.gadgets_dir.join("..").join("weather.torchsnap"),
    ] {
        let error = installer
            .uninstall_unloaded(&path)
            .expect_err("not an archive of the gadgets directory");
        assert!(
            format!("{error:#}").contains("gadgets directory"),
            "{path:?}: {error:#}"
        );
    }

    assert_eq!(std::fs::read(&stray).expect("stays"), b"elsewhere");
    assert_eq!(dir_entries(&paths.gadgets_dir), vec!["weather.torchsnap"]);
    assert!(installer.pending_overview().is_empty());
}

#[test]
fn a_failed_load_next_to_a_hand_placed_directory_of_its_id_is_not_uninstalled() {
    let (_root, paths) = temp_paths();
    unloaded_gadget(&paths, "weather");
    std::fs::create_dir_all(paths.directory(&gid("weather"))).expect("create the directory form");
    std::fs::write(paths.directory(&gid("weather")).join("keep"), b"keep").expect("write inside");
    let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());

    let error = installer
        .uninstall_unloaded(&paths.archive(&gid("weather")))
        .expect_err("the directory would be deleted for good");

    assert!(
        format!("{error:#}").contains(&paths.directory(&gid("weather")).display().to_string()),
        "{error:#}"
    );
    assert_eq!(
        std::fs::read(paths.directory(&gid("weather")).join("keep")).expect("stays"),
        b"keep"
    );
    assert!(paths.archive(&gid("weather")).exists());
    assert!(installer.pending_overview().is_empty());
}

#[test]
fn the_plain_uninstall_refuses_an_archive_that_nothing_registered() {
    let (_root, paths) = temp_paths();
    unloaded_gadget(&paths, "foo");
    let installer = GadgetInstaller::new(paths.clone(), RegisteredGadgets::default());

    let error = installer
        .uninstall(&gid("foo"))
        .expect_err("only the banner's entry takes such an archive");

    assert!(format!("{error:#}").contains("unknown gadget id `foo`"));
    assert_eq!(dir_entries(&paths.gadgets_dir), vec!["foo.torchsnap"]);
    assert!(installer.pending_overview().is_empty());
}

/// A link whose target is gone is still the entry that discovery and
/// the removal see, so it is moved and restored like any archive.
#[cfg(unix)]
#[test]
fn a_dangling_link_is_uninstalled_and_restored_as_the_link() {
    let (root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::os::unix::fs::symlink(
        root.path().join("gone.torchsnap"),
        paths.archive(&gid("weather")),
    )
    .expect("create the link");
    let registered = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();

    uninstall_unloaded_id(&paths, &registered, &mut pending, "weather").expect("uninstall");

    assert!(
        std::fs::symlink_metadata(paths.backup(&gid("weather")))
            .expect("the link is the backup")
            .is_symlink()
    );
    assert!(std::fs::symlink_metadata(paths.archive(&gid("weather"))).is_err());
    assert!(paths.uninstall_marker(&gid("weather")).exists());

    undo(&paths, &registered, &mut pending, &gid("weather")).expect("undo");

    assert!(
        std::fs::symlink_metadata(paths.archive(&gid("weather")))
            .expect("the link is back")
            .is_symlink()
    );
    assert!(std::fs::symlink_metadata(paths.backup(&gid("weather"))).is_err());
    assert!(!paths.uninstall_marker(&gid("weather")).exists());
}

#[cfg(unix)]
#[test]
fn an_install_over_a_dangling_link_keeps_the_link_as_the_backup() {
    let (root, paths) = temp_paths();
    std::fs::create_dir_all(&paths.gadgets_dir).expect("create gadgets dir");
    std::os::unix::fs::symlink(
        root.path().join("gone.torchsnap"),
        paths.archive(&gid("weather")),
    )
    .expect("create the link");
    let registered = RegisteredGadgets::default();
    let mut pending = PendingChanges::default();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");

    install(&paths, &registered, &mut pending, &archive).expect("install");

    assert!(
        std::fs::symlink_metadata(paths.backup(&gid("weather")))
            .expect("the link is the backup")
            .is_symlink()
    );
    assert!(
        std::fs::symlink_metadata(paths.archive(&gid("weather")))
            .expect("the new archive")
            .is_file()
    );

    undo(&paths, &registered, &mut pending, &gid("weather")).expect("undo");

    assert!(
        std::fs::symlink_metadata(paths.archive(&gid("weather")))
            .expect("the link is back")
            .is_symlink()
    );
}
