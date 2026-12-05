// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Interface Gate — WIT import validation
//
// Validates that a compiled WASM component only imports WIT
// interfaces it has permissions for. Called between component
// compilation and instantiation so a gadget with undeclared
// imports is rejected with a clear error before any guest
// code runs.
//
// After the WIT-name-alignment refactor, every gated WIT
// interface name matches its manifest permission key exactly.
// The only knowledge this module carries is *which*
// interfaces are ungated (always available without a
// permission declaration) — everything else must be
// provisioned.
// =========================================================

use wasmtime::Engine;
use wasmtime::component::Component;

use crate::caps::ProvisionedCaps;

use super::manifest::api;

// =========================================================
// Constants
// =========================================================

/// The package of the host's services, which the manifest gates.
const HOST_PACKAGE: &str = "torchsnap:host";

/// The package of the gadget's exports and the types they share.
const GADGET_PACKAGE: &str = "torchsnap:gadget";

/// Interfaces of the host package every gadget may import without a
/// manifest permission: they either grant nothing (the type-only ones)
/// or are open to every gadget by design. `requests` is open because it only
/// sleeps and cancels: the interfaces that start work on a capability are gated.
/// `start-*` checks the grant of the capability it starts. `settings` and
/// `frecency` are scoped to the gadget's own id, so every gadget may read
/// its own. New host services are gated by default.
const UNGATED_HOST: &[&str] = &[
    "logging", "platform", "assets", "requests", "settings", "frecency", "props",
];

/// Interfaces of the gadget package a gadget imports: the type-only ones,
/// `catalog`, through which every gadget may publish its entries, and
/// `ui-host`, through which it reaches its own open views.
const UNGATED_GADGET: &[&str] = &["tree", "ui-types", "catalog", "ui-host"];

/// The interfaces that need the capability of the same name. Every one
/// has an arm in `is_provisioned`.
const GATED: &[&str] = &[
    "clipboard",
    "command",
    "filesystem",
    "http",
    "opener",
    "path-resolver",
    "sql-storage",
    "website-metadata",
];

// =========================================================
// Public API
// =========================================================

/// How one import of a component is judged.
#[derive(Debug, PartialEq, Eq)]
enum Import {
    /// A WASI import: the host's WASI layer answers it.
    Wasi,
    /// An interface of this host's gadget package that needs no permission.
    Ungated,
    /// An interface that needs the capability of the same name.
    Gated(String),
    /// A versioned `torchsnap:*` name of another API than this host's. It is
    /// reported as such, so the user hears "update" or "rebuild" and not
    /// that an interface is unknown.
    Mismatch(api::ApiMismatch),
    /// Anything else: another package, another namespace, a name that is
    /// no interface, or an interface this host does not have.
    Unknown(String),
}

/// Judge one import by its package and interface. Only `wasi:` imports
/// are skipped: a name the gate does not know is refused, so a package
/// added to the host later cannot slip a gadget past the permissions.
fn classify(import: &str) -> Import {
    if import.starts_with("wasi:") {
        return Import::Wasi;
    }
    let split = split_import(import);
    // `from_linker_error` finds a package name anywhere in a message, so
    // only a name whose package is exactly one of ours may reach it.
    if matches!(split, Some((HOST_PACKAGE | GADGET_PACKAGE, _)))
        && let Some(mismatch) = api::from_linker_error(import)
    {
        return Import::Mismatch(mismatch);
    }
    match split {
        Some((HOST_PACKAGE, interface)) if UNGATED_HOST.contains(&interface) => Import::Ungated,
        Some((HOST_PACKAGE, interface)) if GATED.contains(&interface) => {
            Import::Gated(interface.to_owned())
        }
        Some((GADGET_PACKAGE, interface)) if UNGATED_GADGET.contains(&interface) => Import::Ungated,
        _ => Import::Unknown(import.to_owned()),
    }
}

/// Validate that `component`'s WIT imports are covered by
/// `caps`. Returns `Ok(())` when every gated import has a
/// corresponding provisioned capability, or a descriptive
/// error listing the missing interfaces. An import of another
/// gadget API is an [`api::ApiMismatch`] in the error, which the
/// bridge turns into the message for the user.
pub fn validate(
    component: &Component,
    engine: &Engine,
    caps: &ProvisionedCaps,
    gadget_id: &str,
) -> anyhow::Result<()> {
    let component_type = component.component_type();
    validate_imports(
        component_type.imports(engine).map(|(name, _)| name),
        caps,
        gadget_id,
    )
}

fn validate_imports<'a>(
    imports: impl Iterator<Item = &'a str>,
    caps: &ProvisionedCaps,
    gadget_id: &str,
) -> anyhow::Result<()> {
    let mut missing: Vec<String> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();

    for import in imports {
        match classify(import) {
            Import::Wasi | Import::Ungated => {}
            Import::Mismatch(mismatch) => return Err(anyhow::Error::new(mismatch)),
            Import::Gated(interface) => {
                if !is_provisioned(&interface, caps) {
                    missing.push(interface);
                }
            }
            Import::Unknown(name) => unknown.push(name),
        }
    }

    if unknown.is_empty() && missing.is_empty() {
        return Ok(());
    }
    unknown.sort();
    unknown.dedup();
    missing.sort();
    missing.dedup();
    if !unknown.is_empty() {
        anyhow::bail!(
            "gadget `{gadget_id}` imports interfaces this Torchsnap does not provide: [{}]",
            unknown.join(", "),
        )
    }
    anyhow::bail!(
        "gadget `{gadget_id}` imports interfaces without matching permissions: [{}]",
        missing.join(", "),
    )
}

// =========================================================
// Internal helpers
// =========================================================

/// Split a fully-qualified WIT import name into its package and its bare
/// interface name. Returns `None` for a name that has no `package/interface`
/// shape.
///
/// Handles both versioned (`torchsnap:host/sql-storage@0.11.0`) and
/// unversioned (`torchsnap:host/sql-storage`) forms.
fn split_import(import: &str) -> Option<(&str, &str)> {
    let (package, rest) = import.split_once('/')?;
    // Strip optional `@<version>` suffix.
    Some((package, rest.split('@').next().unwrap_or(rest)))
}

/// Check whether a gated interface has a matching provisioned
/// capability. The match arms correspond 1:1 to the gated WIT
/// interfaces in `deps/host/host.wit` — after name
/// alignment, each arm's string is both the WIT interface
/// name and the manifest permission key.
///
/// Unknown interfaces return `false` (fail-safe: reject
/// anything we don't recognize).
fn is_provisioned(interface: &str, caps: &ProvisionedCaps) -> bool {
    match interface {
        "clipboard" => caps.clipboard.is_some(),
        "command" => caps.command.is_some(),
        "filesystem" => caps.filesystem.is_some(),
        "http" => caps.http.is_some(),
        "opener" => caps.opener.is_some(),
        "path-resolver" => caps.path_resolver.is_some(),
        "sql-storage" => caps.sql_storage.is_some(),
        "website-metadata" => caps.website_metadata.is_some(),
        _ => false,
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::caps::*;
    use crate::wasm::runtime::WasmRuntime;

    const MINIMAL_GADGET_WASM: &[u8] =
        include_bytes!("../../tests/fixtures/minimal-gadget/minimal_gadget.wasm");

    /// The opener-http fixture imports `opener` and `path-resolver`
    /// (gated interfaces), making it suitable for testing
    /// validation rejections.
    const OPENER_HTTP_GADGET_WASM: &[u8] =
        include_bytes!("../../tests/fixtures/opener-http-gadget/opener_http_gadget.wasm");

    const REQUESTS_GADGET_WASM: &[u8] =
        include_bytes!("../../tests/fixtures/requests-gadget/requests_gadget.wasm");

    const ASYNC_GADGET_WASM: &[u8] =
        include_bytes!("../../tests/fixtures/async-gadget/async_gadget.wasm");

    fn test_runtime() -> Arc<WasmRuntime> {
        WasmRuntime::new().expect("WasmRuntime::new")
    }

    fn test_paths() -> Arc<crate::paths::GadgetPaths> {
        Arc::new(crate::paths::GadgetPaths {
            platform: Arc::new(crate::paths::PlatformPaths {
                home: std::path::PathBuf::from("/tmp/test"),
                xdg_config: std::path::PathBuf::from("/tmp/test/.config"),
                xdg_data: std::path::PathBuf::from("/tmp/test/.local/share"),
            }),
            gadget_data: std::path::PathBuf::from("/tmp/test-data"),
            gadget_archive: std::path::PathBuf::from("/tmp/test-archive"),
        })
    }

    /// Caps with every capability provisioned. Uses minimal
    /// stub implementations — the validation only checks
    /// `is_some()`, never invokes the caps.
    ///
    /// The returned `TempDir` owns the SQL storage directory and must
    /// stay alive for as long as the caps are used. Each call gets its
    /// own directory: tests run as parallel threads in one process, and
    /// a shared database path would race on creating the file.
    fn full_caps() -> (ProvisionedCaps, tempfile::TempDir) {
        let paths = test_paths();
        let dir = tempfile::tempdir().expect("create temp dir");
        let caps = ProvisionedCaps {
            opener: Some(Arc::new(OpenerCap::from_closures(
                OpenerPermissions {
                    schemes: vec![],
                    open_path: false,
                    reveal_path: false,
                },
                Box::new(|_, _| Ok(())),
                Box::new(|_, _| Ok(())),
                Box::new(|_, _| Ok(())),
            ))),
            http: Some(Arc::new(HttpCap::new(vec![]))),
            filesystem: Some(Arc::new(
                FilesystemCap::new(&[], &*paths).expect("test filesystem cap"),
            )),
            command: Some(Arc::new(CommandCap::from_compiled_rules(
                vec![],
                std::path::PathBuf::from("/tmp/test"),
            ))),
            clipboard: Some(Arc::new(ClipboardCap::new(Box::new(|_| Ok(()))))),
            sql_storage: Some(Arc::new(SqlStorageCap::new(
                dir.path().join("gate.sqlite3"),
                vec!["CREATE TABLE _gate_probe (id INTEGER PRIMARY KEY);".to_owned()],
                std::time::Duration::from_secs(10),
            ))),
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: Some(Arc::new(PathResolverCap::new(paths))),
        };
        (caps, dir)
    }

    /// `name` with `@TRACK` read as this host's `major.minor` and `@NEWER` as
    /// the next minor, so a version bump moves the table and no test literal.
    fn versioned(name: &str) -> String {
        name.replace("@TRACK", &format!("@{}", api::GADGET_PACKAGE_API.track()))
            .replace(
                "@NEWER",
                &format!("@{}", api::GADGET_PACKAGE_API.newer_track()),
            )
    }

    /// Caps with nothing provisioned.
    fn empty_caps() -> ProvisionedCaps {
        ProvisionedCaps {
            opener: None,
            http: None,
            filesystem: None,
            command: None,
            clipboard: None,
            sql_storage: None,
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: None,
        }
    }

    // ----- split_import --------------------------------------

    #[test]
    fn split_a_versioned_name() {
        assert_eq!(
            split_import("torchsnap:host/sql-storage@0.11.0"),
            Some(("torchsnap:host", "sql-storage")),
        );
    }

    #[test]
    fn split_an_unversioned_name() {
        assert_eq!(
            split_import("torchsnap:gadget/types"),
            Some(("torchsnap:gadget", "types")),
        );
    }

    #[test]
    fn split_a_name_without_an_interface_returns_none() {
        assert_eq!(split_import("torchsnap:host"), None);
        assert_eq!(split_import(""), None);
        assert_eq!(split_import("not-a-package"), None);
    }

    #[test]
    fn no_interface_is_both_ungated_and_gated() {
        for name in UNGATED_HOST {
            assert!(!GATED.contains(name), "{name}");
        }
    }

    // ----- is_provisioned ------------------------------------

    #[test]
    fn provisioned_caps_pass_check() {
        let (caps, _dir) = full_caps();
        // full_caps() provisions these — verify they pass.
        for name in [
            "clipboard",
            "sql-storage",
            "filesystem",
            "opener",
            "path-resolver",
        ] {
            assert!(
                is_provisioned(name, &caps),
                "{name} should be provisioned with full caps",
            );
        }
    }

    #[test]
    fn unprovisioned_caps_fail_check() {
        let (caps, _dir) = full_caps();
        // full_caps() does NOT provision these (they need
        // a settings store / FrecencyStore / MetadataService).
        for name in ["settings", "frecency", "website-metadata"] {
            assert!(
                !is_provisioned(name, &caps),
                "{name} should NOT be provisioned in test full_caps",
            );
        }
    }

    #[test]
    fn no_gated_interface_provisioned_with_empty_caps() {
        let caps = empty_caps();
        for name in [
            "clipboard",
            "sql-storage",
            "filesystem",
            "opener",
            "path-resolver",
            "website-metadata",
        ] {
            assert!(
                !is_provisioned(name, &caps),
                "{name} should NOT be provisioned with empty caps",
            );
        }
    }

    #[test]
    fn settings_and_frecency_need_no_permission() {
        let imports = [
            versioned("torchsnap:host/settings@TRACK.0"),
            versioned("torchsnap:host/frecency@TRACK.0"),
        ];
        validate_imports(imports.iter().map(String::as_str), &empty_caps(), "g")
            .expect("a gadget reads its own settings and usage without a grant");
    }

    #[test]
    fn unknown_interface_is_not_provisioned() {
        let (caps, _dir) = full_caps();
        assert!(!is_provisioned("invented-interface", &caps));
    }

    #[test]
    fn individual_cap_presence_checked_correctly() {
        let mut caps = empty_caps();
        caps.clipboard = Some(Arc::new(ClipboardCap::new(Box::new(|_| Ok(())))));
        assert!(is_provisioned("clipboard", &caps));
        assert!(!is_provisioned("sql-storage", &caps));
    }

    // ----- validate (integration) ----------------------------

    /// The minimal-gadget fixture only imports `types` (the
    /// shared type definitions) — no gated interfaces. It
    /// passes validation even with empty caps.
    #[test]
    fn validate_passes_for_minimal_gadget_with_empty_caps() {
        let runtime = test_runtime();
        let component = runtime.compile(MINIMAL_GADGET_WASM).expect("compile");
        validate(&component, runtime.engine(), &empty_caps(), "minimal")
            .expect("minimal gadget should pass with no caps");
    }

    /// A gadget that only sleeps imports `requests` and nothing gated, so it
    /// needs no grant at all.
    #[test]
    fn a_gadget_that_only_sleeps_imports_requests_and_nothing_gated() {
        let runtime = test_runtime();
        let component = runtime.compile(REQUESTS_GADGET_WASM).expect("compile");
        let imports: Vec<String> = component
            .component_type()
            .imports(runtime.engine())
            .map(|(name, _)| name.to_owned())
            .collect();
        assert!(
            imports.iter().any(|name| name.contains("host/requests@")),
            "{imports:?}"
        );
        for gated in GATED {
            assert!(
                !imports
                    .iter()
                    .any(|name| split_import(name) == Some((HOST_PACKAGE, gated))),
                "{gated}: {imports:?}"
            );
        }

        validate(&component, runtime.engine(), &empty_caps(), "requests")
            .expect("the requests import is open to every gadget");
    }

    /// Caps with every capability the async fixture imports, a website
    /// metadata cap included.
    fn async_caps() -> (ProvisionedCaps, tempfile::TempDir) {
        let (mut caps, dir) = full_caps();
        let notifier = crate::settings::notifier::SettingsNotifier::new();
        let service = crate::network::website_metadata::WebsiteMetadataService::new(
            dir.path().to_path_buf(),
            &notifier,
            30,
        )
        .expect("construct the metadata service");
        caps.website_metadata = Some(Arc::new(WebsiteMetadataCap::new(Arc::new(service))));
        (caps, dir)
    }

    /// The async fixture imports `http`, `command` and `website-metadata`:
    /// without the grant of one of them it does not load.
    fn missing_for(edit: impl FnOnce(&mut ProvisionedCaps)) -> String {
        let runtime = test_runtime();
        let component = runtime.compile(ASYNC_GADGET_WASM).expect("compile");
        let (mut caps, _dir) = async_caps();
        edit(&mut caps);
        validate(&component, runtime.engine(), &caps, "async")
            .expect_err("a gated import without its grant")
            .to_string()
    }

    #[test]
    fn a_gadget_importing_http_command_and_website_metadata_loads_with_their_grants() {
        let runtime = test_runtime();
        let component = runtime.compile(ASYNC_GADGET_WASM).expect("compile");
        let (caps, _dir) = async_caps();
        validate(&component, runtime.engine(), &caps, "async")
            .expect("every gated import has its grant");
    }

    #[test]
    fn a_gadget_importing_http_without_its_grant_is_refused_at_load() {
        let message = missing_for(|caps| caps.http = None);
        assert!(
            message.contains("without matching permissions"),
            "{message}"
        );
        assert!(message.contains("[http]"), "{message}");
    }

    #[test]
    fn a_gadget_importing_command_without_rules_is_refused_at_load() {
        let message = missing_for(|caps| caps.command = None);
        assert!(
            message.contains("without matching permissions"),
            "{message}"
        );
        assert!(message.contains("[command]"), "{message}");
    }

    #[test]
    fn a_gadget_importing_website_metadata_without_the_grant_is_refused_at_load() {
        let message = missing_for(|caps| caps.website_metadata = None);
        assert!(message.contains("[website-metadata]"), "{message}");
    }

    /// The opener-http fixture imports `opener` and `path-resolver`.
    /// With full caps (which includes both), it passes.
    #[test]
    fn validate_passes_when_gated_imports_are_provisioned() {
        let runtime = test_runtime();
        let component = runtime.compile(OPENER_HTTP_GADGET_WASM).expect("compile");
        let (caps, _dir) = full_caps();
        validate(&component, runtime.engine(), &caps, "opener-http")
            .expect("should pass when opener+path-resolver are provisioned");
    }

    /// The opener-http fixture imports `opener` and `path-resolver`.
    /// With empty caps, both should be reported as missing.
    #[test]
    fn validate_rejects_missing_gated_imports() {
        let runtime = test_runtime();
        let component = runtime.compile(OPENER_HTTP_GADGET_WASM).expect("compile");
        let err = validate(&component, runtime.engine(), &empty_caps(), "test-gadget")
            .expect_err("should fail with empty caps");
        let msg = format!("{err}");
        assert!(
            msg.contains("test-gadget"),
            "error should name the gadget: {msg}",
        );
        assert!(
            msg.contains("imports interfaces without matching permissions"),
            "error should describe the problem: {msg}",
        );
        assert!(msg.contains("opener"), "should list opener: {msg}");
        assert!(
            msg.contains("path-resolver"),
            "should list path-resolver: {msg}"
        );
    }

    /// Removing only one cap should list only that one.
    #[test]
    fn validate_lists_only_missing_interfaces() {
        let runtime = test_runtime();
        let component = runtime.compile(OPENER_HTTP_GADGET_WASM).expect("compile");
        let (mut caps, _dir) = full_caps();
        caps.opener = None;
        let err = validate(&component, runtime.engine(), &caps, "test")
            .expect_err("should fail for missing opener");
        let msg = format!("{err}");
        assert!(msg.contains("opener"), "should list opener: {msg}");
        assert!(
            !msg.contains("path-resolver"),
            "should NOT list provisioned path-resolver: {msg}"
        );
    }

    /// The error message lists missing interfaces in sorted order.
    #[test]
    fn validate_error_is_sorted() {
        let runtime = test_runtime();
        let component = runtime.compile(OPENER_HTTP_GADGET_WASM).expect("compile");
        let err =
            validate(&component, runtime.engine(), &empty_caps(), "test").expect_err("should fail");
        let msg = format!("{err}");
        let start = msg.find('[').expect("has [") + 1;
        let end = msg.find(']').expect("has ]");
        let interfaces: Vec<&str> = msg[start..end].split(", ").collect();
        let mut sorted = interfaces.clone();
        sorted.sort();
        assert_eq!(interfaces, sorted, "missing interfaces should be sorted");
    }

    // =====================================================
    // classify
    // =====================================================

    #[test]
    fn classify_skips_wasi_and_judges_the_rest_by_package_and_interface() {
        assert_eq!(classify("wasi:cli/stdout@0.2.9"), Import::Wasi);
        for ungated in [
            "torchsnap:host/logging@TRACK.0",
            "torchsnap:host/requests@TRACK.0",
            "torchsnap:gadget/ui-types@TRACK.0",
            "torchsnap:gadget/tree@TRACK.0",
            "torchsnap:gadget/catalog@TRACK.0",
            "torchsnap:gadget/ui-host@TRACK.0",
        ] {
            assert_eq!(classify(&versioned(ungated)), Import::Ungated, "{ungated}");
        }
        assert!(
            matches!(
                classify("torchsnap:gadget/catalog@0.6.0"),
                Import::Mismatch(_)
            ),
            "a catalog of another track is the API mismatch"
        );
        assert_eq!(
            classify(&versioned("torchsnap:host/opener@TRACK.0")),
            Import::Gated("opener".to_owned())
        );
        assert_eq!(
            classify("torchsnap:host/opener"),
            Import::Gated("opener".to_owned())
        );
    }

    #[test]
    fn classify_refuses_every_name_it_does_not_know() {
        for name in [
            "torchsnap:gadget/search@TRACK.0",
            "torchsnap:gadget/telepathy@TRACK.0",
            "torchsnap:gadget/clipboard@TRACK.0",
            "torchsnap:host/types@TRACK.0",
            "torchsnap:gadget/requests@TRACK.0",
            "torchsnap:gadget/gadget-events@TRACK.0",
            "torchsnap:other/clipboard@TRACK.0",
            "torchsnap:host",
            "foo:bar/clipboard@TRACK.0",
            "clipboard",
            "",
        ] {
            let name = versioned(name);
            assert_eq!(classify(&name), Import::Unknown(name.clone()), "{name}");
        }
    }

    #[test]
    fn classify_reports_another_gadget_api_as_a_mismatch_before_judging_the_name() {
        let older = classify("torchsnap:gadget/clipboard@0.1.0");
        assert!(
            matches!(&older, Import::Mismatch(m) if m.to_string().contains("API 0.1")),
            "{older:?}"
        );
        let previous = classify("torchsnap:gadget/logging@0.3.0");
        assert!(
            matches!(&previous, Import::Mismatch(m) if m.to_string().contains("rebuild")),
            "{previous:?}"
        );
        let newer = classify(&versioned("torchsnap:gadget/no-such-interface@NEWER.0"));
        assert!(
            matches!(&newer, Import::Mismatch(m) if m.to_string().contains("update Torchsnap")),
            "{newer:?}"
        );
        let host_package = classify(&versioned("torchsnap:host/clipboard@NEWER.0"));
        assert!(
            matches!(&host_package, Import::Mismatch(m) if m.to_string().contains("update Torchsnap")),
            "{host_package:?}"
        );
    }

    #[test]
    fn classify_reads_a_version_only_from_the_two_torchsnap_packages() {
        for name in [
            "xtorchsnap:host/a@NEWER.0",
            "xtorchsnap:gadget/a@0.1.0",
            "other:torchsnap:host/a@NEWER.0",
            "foo/torchsnap:gadget/a@NEWER.0",
            "torchsnap:hosts/a@NEWER.0",
            "torchsnap:host2/a@NEWER.0",
            "Torchsnap:Gadget/a@NEWER.0",
            "wasix:cli/stdout@0.2.9",
            "torchsnap:gadget/a/b@NEWER.0",
        ] {
            let name = versioned(name);
            assert_eq!(classify(&name), Import::Unknown(name.clone()), "{name}");
        }
    }

    #[test]
    fn classify_reads_the_track_of_a_prerelease_or_a_build_version() {
        for name in [
            "torchsnap:host/clipboard@TRACK.0-rc.1",
            "torchsnap:host/clipboard@TRACK.0+build.7",
            "torchsnap:host/clipboard@TRACK.0-rc.1+build.7",
        ] {
            assert_eq!(
                classify(&versioned(name)),
                Import::Gated("clipboard".to_owned()),
                "{name}"
            );
        }
        for name in [
            "torchsnap:host/clipboard@NEWER.0-rc.1",
            "torchsnap:gadget/types@0.3.0+build.7",
        ] {
            assert!(
                matches!(classify(&versioned(name)), Import::Mismatch(_)),
                "{name}"
            );
        }
    }

    #[test]
    fn classify_judges_a_patch_release_of_the_hosts_track_by_its_name() {
        assert_eq!(
            classify(&versioned("torchsnap:host/clipboard@TRACK.1")),
            Import::Gated("clipboard".to_owned())
        );
    }

    // ----- the interfaces the API no longer has --------------

    /// The interfaces of the gadget package that the API no longer has.
    /// Their cases reach a gadget through `gadget-events`, except `search`,
    /// which is `query` from 0.11.
    const REMOVED_INTERFACES: [&str; 6] = [
        "types",
        "setting-events",
        "shortcuts",
        "messaging",
        "tasks",
        "search",
    ];

    #[test]
    fn the_gate_refuses_an_import_of_the_removed_types_interface() {
        let name = versioned("torchsnap:gadget/types@TRACK.0");
        assert_eq!(classify(&name), Import::Unknown(name.clone()));
    }

    /// The convention that makes an extension skippable is told where an
    /// author meets an extension: its record.
    #[test]
    fn the_extension_record_documents_the_optional_flag() {
        let wit = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../gadgets/gadget-sdk/wit/torchsnap-gadget.wit"),
        )
        .expect("the gadget WIT exists");
        let at = wit.find("record extension {").expect("the record exists");
        let doc = &wit[..at];
        let doc = &doc[doc.rfind("\n\n").unwrap_or(0)..];
        let doc = doc.replace("///", " ");
        let doc = doc.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(doc.contains("optional: flag(true)"), "{doc}");
    }

    #[test]
    fn no_wit_file_declares_a_removed_interface() {
        let mut resolve = wit_parser::Resolve::default();
        let wit_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../gadgets/gadget-sdk/wit");
        let (package, _) = resolve.push_dir(wit_dir).expect("the WIT files parse");
        let interfaces = &resolve.packages[package].interfaces;
        for removed in REMOVED_INTERFACES {
            assert!(!interfaces.contains_key(removed), "{removed} is declared");
        }
        let query = interfaces.get("query").expect("the query interface exists");
        assert!(
            !resolve.interfaces[*query].functions.contains_key("execute"),
            "query declares execute"
        );
    }

    /// The `.rs` files below `dir`, build output left out.
    fn rust_sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("the directory reads") {
            let path = entry.expect("the entry reads").path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "target") {
                    rust_sources(&path, found);
                }
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                found.push(path);
            }
        }
    }

    #[test]
    fn no_gadget_or_fixture_source_names_a_removed_interface() {
        // The generated module paths and guest traits of the removed
        // interfaces, the SDK module that served `messaging`, and the
        // names `search` and the `_async` calls had before 0.11.
        const NAMES: [&str; 31] = [
            "gadget::types",
            "gadget::setting_events",
            "gadget::shortcuts",
            "gadget::messaging",
            "gadget::tasks",
            "SettingEventsGuest",
            "ShortcutsGuest",
            "MessagingGuest",
            "TasksGuest",
            "sdk::messaging",
            "mod messaging",
            "gadget::search",
            "SearchGuest",
            "wit_search",
            "refresh_search",
            "RefreshSearch",
            "fetch_async",
            "run_async",
            "invoke_async",
            "lookup_async",
            "Cmd::close()",
            "http_types",
            "command_types",
            "start_http",
            "start_command",
            "start_metadata",
            "take_http",
            "take_command",
            "take_metadata",
            "filesystem::read_file",
            "filesystem::file_exists",
        ];
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut sources = Vec::new();
        rust_sources(&root.join("../../gadgets"), &mut sources);
        rust_sources(&root.join("tests/fixtures"), &mut sources);
        assert!(sources.len() > 50, "only {} sources found", sources.len());

        let mut named = Vec::new();
        for path in &sources {
            let text = std::fs::read_to_string(path).expect("the source reads");
            for name in NAMES {
                if text.contains(name) {
                    named.push(format!("{}: {name}", path.display()));
                }
            }
        }
        assert!(named.is_empty(), "{named:#?}");
    }

    /// Every import of the world, read from the WIT files: closes the
    /// hand-synced lists of old. A new import the gate does not
    /// classify, or a gated one without a capability arm, fails here.
    #[test]
    fn every_import_of_the_world_is_classified() {
        let mut resolve = wit_parser::Resolve::default();
        let wit_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../gadgets/gadget-sdk/wit");
        let (package, _) = resolve.push_dir(wit_dir).expect("the WIT files parse");
        let world = resolve
            .select_world(&[package], Some("gadget"))
            .expect("the gadget world exists");
        let mut imports = Vec::new();
        for (key, item) in &resolve.worlds[world].imports {
            if let wit_parser::WorldItem::Interface { id, .. } = item {
                let name = resolve.id_of(*id).expect("a named interface");
                imports.push((key.clone(), name));
            }
        }
        assert!(imports.len() >= 17, "{imports:?}");
        let mut gated = Vec::new();
        for (_, name) in &imports {
            match classify(name) {
                Import::Ungated => {}
                Import::Gated(interface) => gated.push(interface),
                other => panic!("{name} is {other:?}"),
            }
        }
        gated.sort();
        let mut table = GATED.to_vec();
        table.sort();
        assert_eq!(gated, table);
    }

    #[test]
    fn every_gated_interface_has_a_capability_arm() {
        let full = full_caps().0;
        for interface in GATED {
            // `full_caps` leaves this capability unprovisioned.
            if *interface != "website-metadata" {
                assert!(is_provisioned(interface, &full), "{interface}");
            }
            assert!(!is_provisioned(interface, &empty_caps()), "{interface}");
        }
    }

    #[test]
    fn validate_imports_refuses_unknown_names_and_lists_them_sorted() {
        let zzz = versioned("torchsnap:gadget/zzz@TRACK.0");
        let imports = ["wasi:cli/stdout@0.2.9", zzz.as_str(), "foo:bar/x@1.0.0"];
        let error = validate_imports(imports.into_iter(), &empty_caps(), "g").expect_err("unknown");
        assert_eq!(
            error.to_string(),
            format!(
                "gadget `g` imports interfaces this Torchsnap does not provide: \
                 [foo:bar/x@1.0.0, {zzz}]"
            )
        );
    }

    #[test]
    fn validate_imports_returns_the_mismatch_as_a_typed_error() {
        let imports = ["torchsnap:gadget/clipboard@0.1.0"];
        let error = validate_imports(imports.into_iter(), &empty_caps(), "g").expect_err("old api");
        let mismatch = error.downcast_ref::<api::ApiMismatch>().expect("typed");
        assert!(
            mismatch.user_message("G").contains("older version"),
            "{mismatch}"
        );
    }

    // =====================================================
    // Committed and built components
    // =====================================================

    /// The `.wasm` file the manifest in `dir` names, if `dir` holds a gadget.
    fn wasm_of(dir: &std::path::Path) -> Option<std::path::PathBuf> {
        let manifest = std::fs::read_to_string(dir.join("manifest.toml")).ok()?;
        let manifest: toml::Value = toml::from_str(&manifest).expect("the manifest parses");
        let wasm = manifest.get("gadget")?.get("wasm")?.as_str()?;
        Some(dir.join(wasm))
    }

    /// Every import of the component at `path` that names the gadget API.
    fn api_imports(runtime: &WasmRuntime, path: &std::path::Path) -> Vec<String> {
        let wasm = std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let component = runtime.compile(&wasm).expect("the component compiles");
        component
            .component_type()
            .imports(runtime.engine())
            .map(|(name, _)| name.to_owned())
            .filter(|name| name.starts_with("torchsnap:"))
            .collect()
    }

    /// The version part every import of the host's own track holds: the
    /// imports are of the host package, so its row says which.
    fn hosts_track() -> String {
        format!("@{}.", api::HOST_PACKAGE_API.track())
    }

    /// The fixtures that are made for an API other than the host's and are
    /// never rebuilt: the refusals they stand for need that.
    const FROZEN_FIXTURES: [&str; 2] = ["old-api-gadget", "previous-api-gadget"];

    /// A fixture built before the last WIT change would load as a
    /// refusal and hide behind a test that expects one.
    #[test]
    fn every_committed_fixture_but_the_frozen_ones_imports_only_the_hosts_track() {
        let runtime = test_runtime();
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let mut checked = 0;
        for entry in std::fs::read_dir(&fixtures).expect("the fixtures directory exists") {
            let dir = entry.expect("a directory entry").path();
            let Some(wasm) = wasm_of(&dir) else { continue };
            if FROZEN_FIXTURES.iter().any(|frozen| dir.ends_with(frozen)) {
                continue;
            }
            for import in api_imports(&runtime, &wasm) {
                assert!(
                    import.contains(&hosts_track()),
                    "{}: {import}",
                    dir.display()
                );
            }
            checked += 1;
        }
        assert!(checked >= 25, "only {checked} fixtures found");
    }

    /// `http` and `command` start work on a capability, so a component that
    /// imports one needs its grant.
    #[test]
    fn http_and_command_are_gated() {
        for interface in ["http", "command"] {
            let import = versioned(&format!("torchsnap:host/{interface}@TRACK.0"));
            assert_eq!(classify(&import), Import::Gated(interface.to_owned()));
        }
    }

    /// The type-only interfaces that held the records of the requests are
    /// gone: their records are in `http` and `command`.
    #[test]
    fn the_type_only_interfaces_of_the_requests_are_unknown_to_the_gate() {
        for interface in ["http-types", "command-types"] {
            let import = versioned(&format!("torchsnap:host/{interface}@TRACK.0"));
            assert_eq!(classify(&import), Import::Unknown(import.clone()));
        }
    }

    #[test]
    fn the_wit_declares_none_of_the_removed_request_calls_and_no_lookup_mode() {
        let wit = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../gadgets/gadget-sdk/wit/deps/host/host.wit"),
        )
        .expect("the host WIT exists");
        for removed in [
            "lookup-mode",
            "start-http:",
            "start-command:",
            "start-metadata:",
            "take-http:",
            "take-command:",
            "take-metadata:",
            "interface http-types",
            "interface command-types",
        ] {
            assert!(!wit.contains(removed), "host.wit still has `{removed}`");
        }
        let world = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../gadgets/gadget-sdk/wit/torchsnap-gadget.wit"),
        )
        .expect("the gadget WIT exists");
        for removed in [
            "torchsnap:host/http-types@",
            "torchsnap:host/command-types@",
        ] {
            assert!(
                !world.contains(removed),
                "the world still imports `{removed}`"
            );
        }
    }

    #[test]
    fn the_old_api_fixture_stays_on_the_old_api() {
        let runtime = test_runtime();
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/old-api-gadget");
        let wasm = wasm_of(&dir).expect("the fixture has a manifest");
        let imports = api_imports(&runtime, &wasm);
        assert!(!imports.is_empty());
        assert!(
            imports
                .iter()
                .all(|import| !import.contains(&hosts_track())),
            "{imports:?}"
        );
    }

    /// Enable-ready check of every gadget of the `gadgets/` workspace as
    /// `just build-gadgets` builds it: every import is one the gate knows, it imports only the host's
    /// track, and the host loads every export it has. A missing build is skipped
    /// unless `TORCHSNAP_REQUIRE_GADGET_BUILDS=1`, which turns it into a failure.
    #[test]
    fn every_built_workspace_gadget_loads_on_the_hosts_track() {
        let require = std::env::var("TORCHSNAP_REQUIRE_GADGET_BUILDS").as_deref() == Ok("1");
        let runtime = test_runtime();
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gadgets");
        let mut loaded = 0;
        for entry in std::fs::read_dir(&workspace).expect("the gadgets directory exists") {
            let dir = entry.expect("a directory entry").path();
            let Some(wasm_name) = wasm_of(&dir).and_then(|p| p.file_name().map(|n| n.to_owned()))
            else {
                continue;
            };
            let built = workspace
                .join("target/wasm32-wasip2/release")
                .join(wasm_name);
            if !built.exists() {
                assert!(
                    !require,
                    "{} is not built. Run `just build-gadgets`.",
                    built.display()
                );
                continue;
            }
            let imports = api_imports(&runtime, &built);
            for import in &imports {
                assert!(
                    import.contains(&hosts_track()),
                    "{}: {import}",
                    built.display()
                );
            }
            let wasm = std::fs::read(&built).expect("read the build");
            let component = runtime.compile(&wasm).expect("the component compiles");
            let (caps, _dir) = full_caps();
            let caps = Arc::new(caps);
            // `full_caps` leaves three capabilities out, so the gate's
            // verdict on each import stands in for `validate`.
            for import in &imports {
                assert!(
                    matches!(classify(import), Import::Ungated | Import::Gated(_)),
                    "{}: {import}",
                    built.display()
                );
            }
            runtime
                .instantiate(
                    "workspace-gadget",
                    &component,
                    &crate::wasm::logging::channel::LogContext::test_context(),
                    caps,
                )
                .unwrap_or_else(|e| panic!("{}: {e:#}", built.display()));
            loaded += 1;
        }
        assert!(!require || loaded >= 8, "only {loaded} gadgets were built");
    }
}
