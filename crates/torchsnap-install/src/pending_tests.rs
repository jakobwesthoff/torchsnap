// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::gid;

fn manifest(version: &str) -> Manifest {
    Manifest::parse(&format!(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "{version}"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            "#
    ))
    .expect("test manifest parses")
}

fn version_on_disk(pending: &PendingChanges) -> Option<String> {
    pending
        .get(&gid("weather"))
        .and_then(PendingChange::manifest)
        .map(|m| m.gadget.version.clone())
}

#[test]
fn fresh_install_is_recorded_with_its_manifest() {
    let mut pending = PendingChanges::default();

    pending.record_install(&gid("weather"), manifest("1.0.0"));

    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Installed { .. })
    ));
    assert_eq!(version_on_disk(&pending).as_deref(), Some("1.0.0"));
}

#[test]
fn replacing_a_pending_install_stays_an_install() {
    let mut pending = PendingChanges::default();
    pending.record_install(&gid("weather"), manifest("1.0.0"));

    pending.record_replace(&gid("weather"), Some("1.0.0"), manifest("1.1.0"));

    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Installed { .. })
    ));
    assert_eq!(version_on_disk(&pending).as_deref(), Some("1.1.0"));
}

#[test]
fn replacing_a_registered_gadget_remembers_the_running_version() {
    let mut pending = PendingChanges::default();

    pending.record_replace(&gid("weather"), Some("1.0.0"), manifest("1.1.0"));

    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Replaced { previous_version, .. }) if previous_version.as_deref() == Some("1.0.0")
    ));
    assert_eq!(version_on_disk(&pending).as_deref(), Some("1.1.0"));
}

#[test]
fn a_second_replace_keeps_the_running_version() {
    let mut pending = PendingChanges::default();
    pending.record_replace(&gid("weather"), Some("1.0.0"), manifest("1.1.0"));

    pending.record_replace(&gid("weather"), Some("1.1.0"), manifest("1.2.0"));

    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Replaced { previous_version, .. }) if previous_version.as_deref() == Some("1.0.0")
    ));
    assert_eq!(version_on_disk(&pending).as_deref(), Some("1.2.0"));
}

#[test]
fn replacing_an_archive_that_did_not_load_remembers_no_running_version() {
    let mut pending = PendingChanges::default();

    pending.record_replace(&gid("weather"), None, manifest("1.1.0"));
    pending.record_replace(&gid("weather"), None, manifest("1.2.0"));

    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Replaced {
            previous_version: None,
            ..
        })
    ));
    assert_eq!(version_on_disk(&pending).as_deref(), Some("1.2.0"));
}

#[test]
fn forgetting_a_replace_removes_the_record() {
    let mut pending = PendingChanges::default();
    pending.record_replace(&gid("weather"), Some("1.0.0"), manifest("1.1.0"));

    pending.forget(&gid("weather"));

    assert!(pending.get(&gid("weather")).is_none());
}

#[test]
fn uninstalling_a_pending_install_removes_the_record() {
    let mut pending = PendingChanges::default();
    pending.record_install(&gid("weather"), manifest("1.0.0"));

    pending.record_uninstall(&gid("weather"), false);

    assert!(pending.get(&gid("weather")).is_none());
}

#[test]
fn uninstalling_a_registered_gadget_is_remembered() {
    for before in [None, Some("replaced")] {
        let mut pending = PendingChanges::default();
        if before.is_some() {
            pending.record_replace(&gid("weather"), Some("1.0.0"), manifest("1.1.0"));
        }

        pending.record_uninstall(&gid("weather"), true);

        assert!(matches!(
            pending.get(&gid("weather")),
            Some(PendingChange::Uninstalled)
        ));
        assert_eq!(version_on_disk(&pending), None);
    }
}

/// Undoing a reinstall has to return to "uninstalled", not to the
/// version that loaded at startup, so the state stays distinct
/// from a plain install.
#[test]
fn reinstalling_after_uninstall_is_recorded_as_a_reinstall() {
    let mut pending = PendingChanges::default();
    pending.record_uninstall(&gid("weather"), true);

    pending.record_install(&gid("weather"), manifest("1.0.0"));

    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Reinstalled { .. })
    ));
    assert_eq!(pending.overview()["weather"], PendingKind::Reinstalled);
}

#[test]
fn replacing_a_reinstall_stays_a_reinstall() {
    let mut pending = PendingChanges::default();
    pending.record_uninstall(&gid("weather"), true);
    pending.record_install(&gid("weather"), manifest("1.0.0"));

    pending.record_replace(&gid("weather"), Some("1.0.0"), manifest("1.1.0"));

    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Reinstalled { .. })
    ));
    assert_eq!(version_on_disk(&pending).as_deref(), Some("1.1.0"));
}

/// A registered gadget that was uninstalled, reinstalled and
/// uninstalled again is still running from startup, so it has to
/// end up as `Uninstalled`, not forgotten.
#[test]
fn uninstalling_a_reinstalled_registered_gadget_returns_to_uninstalled() {
    let mut pending = PendingChanges::default();
    pending.record_uninstall(&gid("weather"), true);
    pending.record_install(&gid("weather"), manifest("1.0.0"));

    pending.record_uninstall(&gid("weather"), true);

    assert!(matches!(
        pending.get(&gid("weather")),
        Some(PendingChange::Uninstalled)
    ));
}

#[test]
fn the_overview_reports_each_recorded_kind() {
    let mut pending = PendingChanges::default();
    pending.record_install(&gid("weather"), manifest("1.0.0"));
    pending.record_replace(&gid("calendar"), Some("1.0.0"), manifest("1.1.0"));
    pending.record_uninstall(&gid("zerotier"), true);

    let overview = pending.overview();

    assert_eq!(overview.len(), 3);
    assert_eq!(overview["weather"], PendingKind::Installed);
    assert_eq!(overview["calendar"], PendingKind::Replaced);
    assert_eq!(overview["zerotier"], PendingKind::Uninstalled);
    assert_eq!(
        serde_json::to_value(overview["zerotier"]).expect("serializes"),
        "uninstalled"
    );
}
