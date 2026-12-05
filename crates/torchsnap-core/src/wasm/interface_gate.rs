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

const GADGET_PACKAGE_PREFIX: &str = "torchsnap:gadget/";

/// Core interfaces every gadget imports implicitly — no
/// manifest permission needed. This list is small and stable;
/// new host capabilities are gated by default.
const UNGATED: &[&str] = &["logging", "platform", "types", "assets"];

/// The interfaces that need the capability of the same name. Every one
/// has an arm in `is_provisioned`.
const GATED: &[&str] = &[
    "clipboard",
    "command",
    "filesystem",
    "frecency",
    "http",
    "opener",
    "path-resolver",
    "settings",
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
    if let Some(mismatch) = api::from_linker_error(import) {
        return Import::Mismatch(mismatch);
    }
    match extract_interface_name(import) {
        Some(interface) if is_ungated(interface) => Import::Ungated,
        Some(interface) if GATED.contains(&interface) => Import::Gated(interface.to_owned()),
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

/// Extract the bare interface name from a fully-qualified
/// WIT import name. Returns `None` for non-gadget imports
/// (WASI, other packages).
///
/// Handles both versioned (`torchsnap:gadget/sql-storage@0.1.0`)
/// and unversioned (`torchsnap:gadget/sql-storage`) forms.
fn extract_interface_name(import: &str) -> Option<&str> {
    let rest = import.strip_prefix(GADGET_PACKAGE_PREFIX)?;
    // Strip optional `@<version>` suffix.
    Some(rest.split('@').next().unwrap_or(rest))
}

fn is_ungated(interface: &str) -> bool {
    UNGATED.contains(&interface)
}

/// Check whether a gated interface has a matching provisioned
/// capability. The match arms correspond 1:1 to the gated WIT
/// interfaces in `torchsnap-gadget.wit` — after name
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
        "frecency" => caps.frecency.is_some(),
        "http" => caps.http.is_some(),
        "opener" => caps.opener.is_some(),
        "path-resolver" => caps.path_resolver.is_some(),
        "settings" => caps.settings.is_some(),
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

    /// The opener-http fixture imports `opener` and `http`
    /// (gated interfaces), making it suitable for testing
    /// validation rejections.
    const OPENER_HTTP_GADGET_WASM: &[u8] =
        include_bytes!("../../tests/fixtures/opener-http-gadget/opener_http_gadget.wasm");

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
                Box::new(|_| Ok(())),
                Box::new(|_| Ok(())),
                Box::new(|_| Ok(())),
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
            sql_storage: Some(Arc::new(SqlStorageCap::new(Arc::new(
                crate::storage::SqlStorage::open(
                    dir.path().join("gate.sqlite3"),
                    &["CREATE TABLE _gate_probe (id INTEGER PRIMARY KEY);"],
                )
                .expect("test db"),
            )))),
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: Some(Arc::new(PathResolverCap::new(paths))),
        };
        (caps, dir)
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

    // ----- extract_interface_name ----------------------------

    #[test]
    fn extract_versioned_name() {
        assert_eq!(
            extract_interface_name("torchsnap:gadget/sql-storage@0.1.0"),
            Some("sql-storage"),
        );
    }

    #[test]
    fn extract_unversioned_name() {
        assert_eq!(
            extract_interface_name("torchsnap:gadget/clipboard"),
            Some("clipboard"),
        );
    }

    #[test]
    fn extract_wasi_import_returns_none() {
        assert_eq!(extract_interface_name("wasi:cli/stdout@0.2.0"), None,);
    }

    #[test]
    fn extract_malformed_returns_none() {
        assert_eq!(extract_interface_name(""), None);
        assert_eq!(extract_interface_name("not-a-package"), None);
    }

    // ----- is_ungated ----------------------------------------

    #[test]
    fn ungated_interfaces_pass() {
        for name in UNGATED {
            assert!(is_ungated(name), "{name} should be ungated");
        }
    }

    #[test]
    fn gated_interfaces_fail_ungated_check() {
        for name in [
            "clipboard",
            "sql-storage",
            "filesystem",
            "http",
            "opener",
            "command",
            "path-resolver",
            "settings",
            "frecency",
            "website-metadata",
        ] {
            assert!(!is_ungated(name), "{name} should NOT be ungated");
        }
    }

    #[test]
    fn unknown_interface_is_not_ungated() {
        assert!(!is_ungated("invented-interface"));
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
            "http",
            "opener",
            "command",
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
            "http",
            "opener",
            "command",
            "path-resolver",
            "settings",
            "frecency",
            "website-metadata",
        ] {
            assert!(
                !is_provisioned(name, &caps),
                "{name} should NOT be provisioned with empty caps",
            );
        }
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

    /// The opener-http fixture imports `opener` and `http`.
    /// With full caps (which includes both), it passes.
    #[test]
    fn validate_passes_when_gated_imports_are_provisioned() {
        let runtime = test_runtime();
        let component = runtime.compile(OPENER_HTTP_GADGET_WASM).expect("compile");
        let (caps, _dir) = full_caps();
        validate(&component, runtime.engine(), &caps, "opener-http")
            .expect("should pass when opener+http are provisioned");
    }

    /// The opener-http fixture imports `opener` and `http`.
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
        assert!(msg.contains("http"), "should list http: {msg}");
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
            !msg.contains("http"),
            "should NOT list provisioned http: {msg}"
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
        assert_eq!(classify("torchsnap:gadget/logging@0.3.0"), Import::Ungated);
        assert_eq!(
            classify("torchsnap:gadget/opener@0.3.0"),
            Import::Gated("opener".to_owned())
        );
        assert_eq!(
            classify("torchsnap:gadget/opener"),
            Import::Gated("opener".to_owned())
        );
    }

    #[test]
    fn classify_refuses_every_name_it_does_not_know() {
        for name in [
            "torchsnap:gadget/search@0.3.0",
            "torchsnap:gadget/telepathy@0.3.0",
            "torchsnap:other/clipboard@0.3.0",
            "torchsnap:gadget",
            "foo:bar/clipboard@0.3.0",
            "clipboard",
            "",
        ] {
            assert_eq!(classify(name), Import::Unknown(name.to_owned()), "{name}");
        }
    }

    #[test]
    fn classify_reports_another_gadget_api_as_a_mismatch_before_judging_the_name() {
        let older = classify("torchsnap:gadget/clipboard@0.1.0");
        assert!(
            matches!(&older, Import::Mismatch(m) if m.to_string().contains("API 0.1")),
            "{older:?}"
        );
        let newer = classify("torchsnap:gadget/no-such-interface@0.9.0");
        assert!(
            matches!(&newer, Import::Mismatch(m) if m.to_string().contains("update Torchsnap")),
            "{newer:?}"
        );
        let host_package = classify("torchsnap:host/clipboard@0.9.1");
        assert!(
            matches!(host_package, Import::Mismatch(_)),
            "{host_package:?}"
        );
    }

    #[test]
    fn every_gated_interface_has_a_capability_arm() {
        let full = full_caps().0;
        for interface in GATED {
            // `full_caps` leaves these three capabilities unprovisioned.
            if !["website-metadata", "frecency", "settings"].contains(interface) {
                assert!(is_provisioned(interface, &full), "{interface}");
            }
            assert!(!is_provisioned(interface, &empty_caps()), "{interface}");
        }
    }

    #[test]
    fn validate_imports_refuses_unknown_names_and_lists_them_sorted() {
        let imports = [
            "wasi:cli/stdout@0.2.9",
            "torchsnap:gadget/zzz@0.3.0",
            "foo:bar/x@1.0.0",
        ];
        let error = validate_imports(imports.into_iter(), &empty_caps(), "g").expect_err("unknown");
        assert_eq!(
            error.to_string(),
            "gadget `g` imports interfaces this Torchsnap does not provide: \
             [foo:bar/x@1.0.0, torchsnap:gadget/zzz@0.3.0]"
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
}
