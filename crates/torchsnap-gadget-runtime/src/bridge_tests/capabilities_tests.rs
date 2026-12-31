// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The capabilities a manifest asks for.

use super::super::*;
use super::support::*;
use torchsnap_base::console::testing::quiet_console;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;

/// The cap requests of a gadget directory that holds the minimal
/// component and `manifest_tail` after the `[gadget]` table.
fn requests_for_manifest(manifest_tail: &str) -> Vec<torchsnap_gadget_services::caps::CapRequest> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let gadget_dir = tmp.path().join("requests-gadget");
    std::fs::create_dir_all(&gadget_dir).expect("mkdir");
    std::fs::copy(
        std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm"),
        gadget_dir.join("minimal_gadget.wasm"),
    )
    .expect("copy wasm");
    std::fs::write(
        gadget_dir.join("manifest.toml"),
        format!(
            "[gadget]\nid = \"requests-gadget\"\nname = \"Requests\"\n\
                 description = \"asks for caps\"\nversion = \"0.0.0\"\n\
                 wasm = \"minimal_gadget.wasm\"\nicon = \"heroicons:circle-stack\"\n\
                 api = \"{}\"\n{manifest_tail}",
            api::GADGET_PACKAGE_API.track()
        ),
    )
    .expect("write manifest");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
    let manifest = source.manifest().clone();
    WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source).expect("the requests build")
}

// =========================================================
// Building and enabling a bridge
// =========================================================

/// Build a bridge from a committed fixture directory with
/// explicit caps, for tests that vary provisioned
/// capabilities (e.g. icon-cache gating) rather than using
/// the default `test_caps()`.
fn test_bridge_with_caps(
    fixture: &str,
    app_data_dir: &std::path::Path,
    caps: Arc<torchsnap_gadget_services::caps::ProvisionedCaps>,
) -> anyhow::Result<WasmGadgetBridge> {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(&fixture_path)
            .with_context(|| format!("open fixture `{fixture}`"))?,
    );
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, quiet_console()),
        source,
        app_data_dir,
        compile_cache,
        caps,
    )
}

// =========================================================
// Capability requests
// =========================================================

#[test]
fn new_builds_app_icon_resolver_iff_icon_cache_provisioned() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let without_cache = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
    assert!(!without_cache.has_app_icon_resolver());

    let caps_with_cache = Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        icon_cache: Some(Arc::new(
            torchsnap_gadget_services::caps::IconCacheCap::new(tmp.path().join("icon-cache")),
        )),
        ..test_caps_inner()
    });
    let with_cache = test_bridge_with_caps("minimal-gadget", tmp.path(), caps_with_cache)
        .expect("bridge construction");
    assert!(with_cache.has_app_icon_resolver());
}

#[test]
fn the_icon_gate_allows_favicons_iff_website_metadata_is_provisioned() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let without = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
    assert!(!without.slot.icon_grants().favicons);

    let service =
        torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService::new(
            tmp.path().join("metadata"),
            &torchsnap_base::settings::notifier::SettingsNotifier::new(),
            30,
        )
        .expect("construct the metadata service");
    let caps = Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        website_metadata: Some(Arc::new(
            torchsnap_gadget_services::caps::WebsiteMetadataCap::new(Arc::new(service)),
        )),
        ..test_caps_inner()
    });
    let with =
        test_bridge_with_caps("minimal-gadget", tmp.path(), caps).expect("bridge construction");
    assert!(with.slot.icon_grants().favicons);
}

#[test]
fn cap_requests_surfaces_missing_migration_file() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let gadget_dir = tmp.path().join("sql-gadget");
    std::fs::create_dir_all(&gadget_dir).expect("mkdir");

    // Copy the minimal-gadget wasm so the compile step
    // passes; we want the migration-read step to fail.
    let wasm_src = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
    std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

    std::fs::write(
        gadget_dir.join("manifest.toml"),
        r#"
[gadget]
id = "sql-gadget"
name = "SQL Gadget"
description = "missing migration"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"
api = "0.19"

[storage.sql]
migrations = ["migrations/001_init.sql"]
"#,
    )
    .expect("write manifest");

    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
    let manifest = source.manifest().clone();

    let result = WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source);
    let err = result.err().expect("missing migration file must error");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("001_init.sql"),
        "error should name the missing migration (got: {msg})"
    );
}

/// The SQL storage request carries the bound of `[storage.sql]
/// max-size`, held to the host's cap.
#[test]
fn cap_requests_carry_the_manifest_s_database_bound() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bound_of = |max_size: &str| {
        let gadget_dir = tmp.path().join(format!("sql-gadget-{}", max_size.len()));
        std::fs::create_dir_all(&gadget_dir).expect("mkdir");
        std::fs::copy(
            std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm"),
            gadget_dir.join("minimal_gadget.wasm"),
        )
        .expect("copy wasm");
        std::fs::write(
            gadget_dir.join("manifest.toml"),
            format!(
                r#"
[gadget]
id = "sql-gadget"
name = "SQL Gadget"
description = "a bound"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"
api = "0.19"

[storage.sql]
migrations = []
{max_size}
"#
            ),
        )
        .expect("write manifest");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
        let manifest = source.manifest().clone();
        let requests = WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source)
            .expect("the requests build");
        requests
            .into_iter()
            .find_map(|request| match request {
                torchsnap_gadget_services::caps::CapRequest::SqlStorage { config } => {
                    Some(config.max_bytes)
                }
                _ => None,
            })
            .expect("a SQL storage request")
    };

    assert_eq!(
        bound_of(""),
        torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES
    );
    assert_eq!(bound_of(r#"max-size = "1 GiB""#), 1024 * 1024 * 1024);
    assert_eq!(
        bound_of(r#"max-size = "64 GiB""#),
        torchsnap_gadget_manifest::storage::MAX_DATABASE_BYTES
    );
}

#[test]
fn a_storage_table_alone_asks_for_sql_storage() {
    let requests = requests_for_manifest("\n[storage.sql]\nmigrations = []\n");
    assert!(
        requests.iter().any(|request| matches!(
            request,
            torchsnap_gadget_services::caps::CapRequest::SqlStorage { .. }
        )),
        "{} requests",
        requests.len()
    );
}

#[test]
fn a_manifest_without_a_storage_table_asks_for_no_sql_storage() {
    let requests = requests_for_manifest("");
    assert!(!requests.iter().any(|request| matches!(
        request,
        torchsnap_gadget_services::caps::CapRequest::SqlStorage { .. }
    )),);
}

#[test]
fn every_wasm_gadget_asks_for_settings_and_frecency() {
    for tail in ["", "\n[permissions]\nclipboard = true\n"] {
        let requests = requests_for_manifest(tail);
        assert!(
            requests.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::Settings
            )),
            "{tail:?}: no settings request"
        );
        assert!(
            requests.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::Frecency
            )),
            "{tail:?}: no frecency request"
        );
    }
}

#[test]
fn the_app_icons_key_asks_for_the_icon_cache() {
    let with = requests_for_manifest("\n[permissions]\napp-icons = true\n");
    assert!(with.iter().any(|request| matches!(
        request,
        torchsnap_gadget_services::caps::CapRequest::IconCache
    )));
    for tail in ["", "\n[permissions]\nclipboard = true\n"] {
        let without = requests_for_manifest(tail);
        assert!(
            !without.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::IconCache
            )),
            "{tail:?}"
        );
    }
}

#[test]
fn the_app_commands_key_asks_for_the_commands_it_names() {
    let with =
        requests_for_manifest("\n[permissions]\napp-commands = [\"quit\", \"open-settings\"]\n");
    let granted = with.iter().find_map(|request| match request {
        torchsnap_gadget_services::caps::CapRequest::AppCommands { permissions } => {
            Some(permissions.iter().map(|command| command.name()).collect())
        }
        _ => None,
    });
    assert_eq!(granted, Some(vec!["quit", "open-settings"]));
    for tail in ["", "\n[permissions]\napp-commands = []\n"] {
        let without = requests_for_manifest(tail);
        assert!(
            !without.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::AppCommands { .. }
            )),
            "{tail:?}"
        );
    }
}

#[test]
fn the_website_metadata_key_asks_for_the_metadata_service() {
    let with = requests_for_manifest("\n[permissions]\nwebsite-metadata = true\n");
    assert!(with.iter().any(|request| matches!(
        request,
        torchsnap_gadget_services::caps::CapRequest::WebsiteMetadata
    )));
    for tail in ["", "\n[permissions]\nclipboard = true\n"] {
        let without = requests_for_manifest(tail);
        assert!(
            !without.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::WebsiteMetadata
            )),
            "{tail:?}"
        );
    }
}

#[test]
fn the_system_actions_key_asks_for_the_actions_it_names() {
    let with =
        requests_for_manifest("\n[permissions]\nsystem-actions = [\"sleep\", \"restart\"]\n");
    let granted = with.iter().find_map(|request| match request {
        torchsnap_gadget_services::caps::CapRequest::SystemActions { permissions } => {
            Some(permissions.iter().map(|action| action.name()).collect())
        }
        _ => None,
    });
    assert_eq!(granted, Some(vec!["sleep", "restart"]));
    for tail in ["", "\n[permissions]\nsystem-actions = []\n"] {
        let without = requests_for_manifest(tail);
        assert!(
            !without.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::SystemActions { .. }
            )),
            "{tail:?}"
        );
    }
}

#[test]
fn the_clipboard_watch_is_asked_for_only_when_the_key_is_true() {
    for (tail, asked) in [
        ("\n[permissions]\nclipboard-watch = true\n", true),
        ("\n[permissions]\nclipboard-watch = false\n", false),
        ("\n[permissions]\nclipboard = true\n", false),
        ("", false),
    ] {
        let requests = requests_for_manifest(tail);
        assert_eq!(
            requests.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::ClipboardWatch
            )),
            asked,
            "{tail:?}"
        );
    }
}

#[test]
fn dark_mode_is_asked_for_only_when_the_key_is_true() {
    for (tail, asked) in [
        ("\n[permissions]\ndark-mode = true\n", true),
        ("\n[permissions]\ndark-mode = false\n", false),
        ("", false),
    ] {
        let requests = requests_for_manifest(tail);
        assert_eq!(
            requests.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::DarkMode
            )),
            asked,
            "{tail:?}"
        );
    }
}

#[test]
fn the_launchables_key_asks_for_the_kinds_it_names() {
    let with = requests_for_manifest("\n[permissions]\nlaunchables = [\"settings-pane\"]\n");
    let granted = with.iter().find_map(|request| match request {
        torchsnap_gadget_services::caps::CapRequest::Launchables { permissions } => {
            Some(permissions.iter().map(|kind| kind.name()).collect())
        }
        _ => None,
    });
    assert_eq!(granted, Some(vec!["settings-pane"]));
    for tail in ["", "\n[permissions]\nlaunchables = []\n"] {
        let without = requests_for_manifest(tail);
        assert!(
            !without.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::Launchables { .. }
            )),
            "{tail:?}"
        );
    }
}
