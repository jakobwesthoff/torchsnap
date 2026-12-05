// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use anyhow::Context as _;

// =========================================================
// Built-in gadgets
// =========================================================

/// Register the gadgets compiled into the binary. They are tagged
/// `Builtin`, which the Gadgets settings panel uses to suppress the
/// uninstall action. The app launcher and the system settings gadget
/// list what the embedding application's discoveries find.
///
/// A registration that fails is logged and recorded as a load failure,
/// like a WASM gadget that does not load, so the other gadgets still
/// start. It fails when the host cannot name a directory the gadget asks
/// for.
pub fn register_builtin_gadgets(
    host: &mut crate::gadget_host::GadgetHost,
    prov_ctx: &crate::gadget_host::ProvisioningContext,
    app_discovery: impl crate::platform::app_discovery::AppDiscovery + 'static,
    settings_discovery: impl crate::platform::settings_discovery::SettingsDiscovery + 'static,
) {
    // The name Settings lists, where the gadget has one.
    let mut outcomes = Vec::new();
    outcomes.push((
        "builtin-commands",
        "builtin-commands",
        host.register_with_caps::<crate::gadgets::commands::BuiltInCommandsGadget, _>(
            "builtin-commands",
            vec![],
            prov_ctx,
            None,
            |_caps| Ok(crate::gadgets::commands::BuiltInCommandsGadget),
            crate::wasm::source::GadgetSourceKind::Builtin,
        ),
    ));
    outcomes.push((
        "system-commands",
        "system-commands",
        host.register_with_caps::<crate::gadgets::system_commands::SystemCommandsGadget, _>(
            "system-commands",
            crate::gadgets::system_commands::SystemCommandsGadget::cap_requests(),
            prov_ctx,
            None,
            |caps| {
                Ok(crate::gadgets::system_commands::SystemCommandsGadget::new(
                    caps,
                ))
            },
            crate::wasm::source::GadgetSourceKind::Builtin,
        ),
    ));
    outcomes.push((
        "app-launcher",
        crate::gadgets::app_launcher::metadata().label,
        host.register_with_caps::<crate::gadgets::app_launcher::AppLauncherGadget, _>(
            "app-launcher",
            crate::gadgets::app_launcher::AppLauncherGadget::cap_requests(),
            prov_ctx,
            None,
            |caps| {
                Ok(crate::gadgets::app_launcher::AppLauncherGadget::new(
                    caps,
                    app_discovery,
                ))
            },
            crate::wasm::source::GadgetSourceKind::Builtin,
        ),
    ));
    outcomes.push((
        "system-preferences",
        crate::gadgets::system_preferences::metadata().label,
        host.register_with_caps::<crate::gadgets::system_preferences::SystemPreferencesGadget, _>(
            "system-preferences",
            crate::gadgets::system_preferences::SystemPreferencesGadget::cap_requests(),
            prov_ctx,
            None,
            |caps| {
                Ok(
                    crate::gadgets::system_preferences::SystemPreferencesGadget::new(
                        caps,
                        settings_discovery,
                    ),
                )
            },
            crate::wasm::source::GadgetSourceKind::Builtin,
        ),
    ));
    outcomes.push((
        "clipboard-manager",
        crate::gadgets::clipboard::metadata().label,
        host.register_with_caps::<crate::gadgets::clipboard::ClipboardGadget, _>(
            "clipboard-manager",
            crate::gadgets::clipboard::ClipboardGadget::cap_requests(),
            prov_ctx,
            None,
            |caps| {
                Ok(crate::gadgets::clipboard::ClipboardGadget::new(
                    caps,
                    crate::platform::PlatformClipboard,
                ))
            },
            crate::wasm::source::GadgetSourceKind::Builtin,
        ),
    ));

    for (id, name, outcome) in outcomes {
        if let Err(error) = outcome {
            crate::record!(
                host.console(),
                Error,
                "gadget.load",
                source = format!("{:?}", crate::wasm::source::GadgetSourceKind::Builtin);
                "Could not register the built-in gadget {id}: {error:#}"
            );
            host.record_load_failure(load_failure(name.to_owned(), None, error));
        }
    }
}

// =========================================================
// WASM Gadget Loader
//
// Scans every configured search root (see
// `crate::wasm::discovery`) for gadget archives and directory-form
// gadgets, instantiates each one once, and registers it with
// the `GadgetHost` tagged with its `GadgetSourceKind`.
//
// Cross-root collision rule: the first root that registers a
// given gadget id wins. Since `enumerate_search_roots` orders
// the roots System → Dev → User, a bundled gadget always
// shadows a user copy that happens to share its id. A
// warning is logged for the skipped copy so the user can see
// why their install did not take effect.
//
// Per-root precedence (archive-over-directory) is owned by
// `crate::wasm::discovery::scan_gadget_entries`.
// =========================================================

pub fn load_wasm_gadgets(
    host: &mut crate::gadget_host::GadgetHost,
    log_ctx: &crate::wasm::logging::channel::LogContext,
    source_registry: &crate::wasm::source_registry::GadgetSourceRegistry,
    app_data_dir: &std::path::Path,
    resource_dir: Option<&std::path::Path>,
    prov_ctx: &crate::gadget_host::ProvisioningContext,
) -> anyhow::Result<usize> {
    let runtime: Arc<crate::wasm::runtime::WasmRuntime> =
        crate::wasm::runtime::WasmRuntime::new().context("create the WASM runtime")?;
    let console = &log_ctx.console;

    let roots = crate::wasm::discovery::enumerate_search_roots(resource_dir, app_data_dir);

    let mut loaded_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut count: usize = 0;

    // Bundled gadgets load first, so their names are protected for the
    // user's gadgets by the time those are checked.
    let mut protected = crate::gadget_name::fixed_protected_names();
    let mut ctx = GadgetLoadContext::new(
        BundledGadgets::embedded(),
        runtime,
        host,
        log_ctx,
        source_registry,
        app_data_dir,
        prov_ctx,
    );

    for (source_kind, root) in roots {
        for path in crate::wasm::discovery::scan_gadget_entries(&root) {
            // Open the source once. On any error — corrupt
            // archive, missing manifest, failing path guard —
            // log and move on so one broken gadget does not
            // prevent the rest from loading.
            let source: Arc<dyn crate::wasm::source::GadgetSource + Send + Sync> =
                match open_gadget_source(&path) {
                    Ok(s) => s,
                    Err(e) => {
                        log_loader_error(console, &path, source_kind, &e);
                        let name = path.file_name().map_or_else(
                            || path.display().to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        );
                        ctx.host
                            .record_load_failure(load_failure(name, Some(&path), e));
                        continue;
                    }
                };

            let id = source.manifest().gadget.id.as_str();
            let display_name = source.manifest().gadget.name.as_str();
            if let Err(error) = crate::gadget_name::check_display_name(display_name, id, &protected)
            {
                let error = anyhow::Error::new(error).context("refuse the gadget's display name");
                log_loader_error(console, &path, source_kind, &error);
                ctx.host.record_load_failure(load_failure(
                    display_name.to_owned(),
                    Some(&path),
                    error,
                ));
                continue;
            }

            // Dedup across roots: the System/Dev/User ordering
            // means the first registration of a given id wins.
            // Subsequent appearances are skipped with a warning
            // so an install-time collision bug surfaces visibly
            // instead of silently.
            let gadget_id = source.manifest().gadget.id.as_str().to_string();
            if !loaded_ids.insert(gadget_id.clone()) {
                crate::record!(
                    console.for_gadget(&gadget_id),
                    Warn,
                    "gadget.load",
                    path = path,
                    source = format!("{source_kind:?}");
                    "Skipped {} at {}: already loaded from an earlier root",
                    gadget_id,
                    path.display()
                );
                continue;
            }

            // A key the host does not read is most likely a typo. The
            // gadget loads all the same; its console names each key, and
            // a database bound past the host's cap, which the host holds
            // to the cap.
            let manifest = source.manifest();
            for warning in manifest
                .unknown_key_warnings()
                .into_iter()
                .chain(manifest.max_size_warning())
            {
                crate::record!(
                    console.for_gadget(&gadget_id),
                    Warn,
                    "gadget.load",
                    path = path;
                    "{}",
                    warning
                );
            }

            let version = source.manifest().gadget.version.clone();
            let name = source.manifest().gadget.name.clone();
            match load_single_wasm_gadget(&mut ctx, source, source_kind) {
                Ok(gadget_id) => {
                    if source_kind.ships_with_app(&gadget_id, &ctx.bundled_ids) {
                        protected.push(crate::gadget_name::ProtectedName::new(
                            Some(&gadget_id),
                            &name,
                        ));
                    }
                    crate::record!(
                        console.for_gadget(&gadget_id),
                        Info,
                        "gadget.load",
                        version = version,
                        source = format!("{source_kind:?}"),
                        path = path;
                        "Loaded {gadget_id} {version} ({source_kind:?})"
                    );
                    count += 1;
                }
                Err(e) => {
                    // Removing from loaded_ids so a fallback
                    // copy in a later root could still get a
                    // chance. Nothing was registered: a failing
                    // cap provisioning or bridge construction
                    // (such as a WASM binary that does not
                    // compile) returns before the slot is added.
                    loaded_ids.remove(&gadget_id);
                    log_loader_error(console, &path, source_kind, &e);
                    ctx.host
                        .record_load_failure(load_failure(name, Some(&path), e));
                }
            }
        }
    }

    ctx.host.set_bundled_dev_ids(ctx.bundled_ids.clone());
    Ok(count)
}

/// How a gadget's prefixes relate to the bundled gadgets'.
fn prefix_context_for(
    ctx: &GadgetLoadContext,
    source_kind: crate::wasm::source::GadgetSourceKind,
    gadget_id: &str,
) -> crate::wasm::manifest::prefix_rules::PrefixContext {
    use crate::wasm::manifest::prefix_rules::PrefixContext;
    // The id list names gadgets of the repository. A gadget of the same
    // id in the user's directory is somebody else's.
    if source_kind.ships_with_app(gadget_id, &ctx.bundled_ids) {
        PrefixContext::Bundled
    } else {
        PrefixContext::Other(Arc::clone(&ctx.bundled_prefixes))
    }
}

/// `gadgets/bundled.toml`: the gadgets that ship with the app and the
/// search prefixes each of them describes. The file is compiled in, so a
/// release build, which has no repository, reads the same table. The ids
/// matter for a debug build, whose bundled gadgets load from the repository
/// (the Dev root) and not from a bundle. The prefixes are reserved for the
/// bundled gadgets before any of them runs, and whether or not the user
/// has them switched on; a test compares them with what each built gadget
/// describes.
#[derive(Debug, serde::Deserialize)]
struct BundledGadgets {
    gadgets: Vec<String>,
    #[serde(default)]
    prefixes: std::collections::BTreeMap<String, Vec<String>>,
}

const BUNDLED_TOML: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../gadgets/bundled.toml"
));

impl BundledGadgets {
    fn embedded() -> Self {
        toml::from_str(BUNDLED_TOML).expect("a test parses the embedded gadgets/bundled.toml")
    }

    /// The prefixes of every bundled gadget, in one list.
    fn all_prefixes(&self) -> crate::wasm::manifest::prefix_rules::BundledPrefixes {
        self.prefixes.values().flatten().cloned().collect()
    }
}

/// Open a gadget source from a filesystem path, choosing
/// `DirectorySource` vs `ArchiveSource` by directory-ness.
/// Split out of `load_wasm_gadgets` so the collision check
/// can run against the manifest id *before* the expensive
/// WASM compile in `WasmGadgetBridge::new`.
fn open_gadget_source(
    path: &std::path::Path,
) -> anyhow::Result<Arc<dyn crate::wasm::source::GadgetSource + Send + Sync>> {
    if path.is_dir() {
        Ok(Arc::new(
            crate::wasm::source::DirectorySource::open(path)
                .context("open the gadget directory")?,
        ))
    } else {
        Ok(Arc::new(
            crate::wasm::source::ArchiveSource::open(path).context("open the gadget archive")?,
        ))
    }
}

/// What the host keeps about a skipped gadget.
fn load_failure(
    name: String,
    path: Option<&std::path::Path>,
    error: anyhow::Error,
) -> crate::gadget_host::LoadFailure {
    crate::gadget_host::LoadFailure::new(name, path.map(std::path::Path::to_path_buf), error)
}

/// Write the load-failure record. Used for both source-open and
/// bridge-construction failures so the two surface identically in the
/// console.
fn log_loader_error(
    console: &crate::console::Log,
    path: &std::path::Path,
    source_kind: crate::wasm::source::GadgetSourceKind,
    error: &anyhow::Error,
) {
    crate::record!(
        console,
        Error,
        "gadget.load",
        path = path,
        source = format!("{source_kind:?}");
        "Could not load {}: {error:#}",
        path.display()
    );
}

/// Host state shared across every gadget discovered during a
/// `load_wasm_gadgets` scan, as opposed to the per-gadget
/// `source`/`source_kind` pair passed alongside it to
/// `load_single_wasm_gadget`.
struct GadgetLoadContext<'a> {
    /// The prefixes of the bundled gadgets, which no other gadget may
    /// claim a prefix under.
    bundled_prefixes: crate::wasm::manifest::prefix_rules::BundledPrefixes,
    /// Ids of the gadgets that ship with the app but load from the repository
    /// in a debug build, where no bundle exists.
    bundled_ids: Vec<String>,
    runtime: Arc<crate::wasm::runtime::WasmRuntime>,
    host: &'a mut crate::gadget_host::GadgetHost,
    log_ctx: &'a crate::wasm::logging::channel::LogContext,
    source_registry: &'a crate::wasm::source_registry::GadgetSourceRegistry,
    app_data_dir: &'a std::path::Path,
    prov_ctx: &'a crate::gadget_host::ProvisioningContext,
}

impl<'a> GadgetLoadContext<'a> {
    fn new(
        bundled: BundledGadgets,
        runtime: Arc<crate::wasm::runtime::WasmRuntime>,
        host: &'a mut crate::gadget_host::GadgetHost,
        log_ctx: &'a crate::wasm::logging::channel::LogContext,
        source_registry: &'a crate::wasm::source_registry::GadgetSourceRegistry,
        app_data_dir: &'a std::path::Path,
        prov_ctx: &'a crate::gadget_host::ProvisioningContext,
    ) -> Self {
        Self {
            bundled_prefixes: bundled.all_prefixes(),
            bundled_ids: bundled.gadgets,
            runtime,
            host,
            log_ctx,
            source_registry,
            app_data_dir,
            prov_ctx,
        }
    }
}

fn load_single_wasm_gadget(
    ctx: &mut GadgetLoadContext,
    source: Arc<dyn crate::wasm::source::GadgetSource + Send + Sync>,
    source_kind: crate::wasm::source::GadgetSourceKind,
) -> anyhow::Result<String> {
    let gadget_id = source.manifest().gadget.id.as_str().to_string();
    let manifest = source.manifest().clone();
    let source_path = source.root_path().to_path_buf();

    let cap_requests =
        crate::wasm::bridge::WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source)
            .with_context(|| format!("read the capability requests of `{gadget_id}`"))?;

    let runtime = Arc::clone(&ctx.runtime);
    let log_ctx = ctx.log_ctx.clone();
    let app_data_dir = ctx.app_data_dir;

    let prefix_context = prefix_context_for(ctx, source_kind, &gadget_id);

    ctx.host
        .register_with_caps::<crate::wasm::bridge::WasmGadgetBridge, _>(
            &gadget_id,
            cap_requests,
            ctx.prov_ctx,
            Some(&source_path),
            |caps| {
                crate::wasm::bridge::WasmGadgetBridge::new(
                    manifest,
                    runtime,
                    log_ctx,
                    Arc::clone(&source),
                    app_data_dir,
                    caps,
                )
                .map(|bridge| bridge.with_prefix_context(prefix_context))
            },
            source_kind,
        )
        .with_context(|| format!("register `{gadget_id}`"))?;

    // Retain the source in the registry so icon files can be
    // read from it.
    ctx.source_registry
        .write()
        .expect("source registry not poisoned")
        .insert(gadget_id.clone(), source);

    Ok(gadget_id)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::frecency::FrecencyStore;
    use crate::gadget_host::{GadgetHost, ProvisioningContext};
    use crate::host::testing::RecordingHost;
    use crate::icons::IconCache;
    use crate::network::website_metadata::WebsiteMetadataService;
    use crate::settings::notifier::SettingsNotifier;
    use crate::settings::{FileSettingsStore, SettingsStore};
    use crate::wasm::logging::channel::LogContext;
    use crate::wasm::manifest::prefix_rules::PrefixContext;
    use crate::wasm::source::GadgetSourceKind;
    use crate::wasm::source_registry::new_registry;

    const MINIMAL_FIXTURE: &str =
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/minimal-gadget");

    /// Registration needs discoveries; these tests never search.
    struct NoApps;

    impl crate::platform::app_discovery::AppDiscovery for NoApps {
        fn discover(
            &self,
        ) -> Result<
            Vec<crate::platform::app_discovery::DiscoveredApp>,
            crate::platform::app_discovery::AppDiscoveryError,
        > {
            Ok(Vec::new())
        }

        fn icon(
            &self,
            _app: &crate::platform::app_discovery::DiscoveredApp,
        ) -> Result<Option<image::DynamicImage>, crate::platform::app_discovery::AppDiscoveryError>
        {
            Ok(None)
        }
    }

    struct NoPanes;

    impl crate::platform::settings_discovery::SettingsDiscovery for NoPanes {
        fn discover(
            &self,
        ) -> Result<
            Vec<crate::platform::settings_discovery::SettingsPane>,
            crate::platform::settings_discovery::SettingsDiscoveryError,
        > {
            Ok(Vec::new())
        }

        fn icon(
            &self,
            _source: &Path,
        ) -> Result<
            Option<image::DynamicImage>,
            crate::platform::settings_discovery::SettingsDiscoveryError,
        > {
            Ok(None)
        }

        fn pane_url(
            &self,
            pane_id: &str,
        ) -> Result<String, crate::platform::settings_discovery::SettingsDiscoveryError> {
            Err(
                crate::platform::settings_discovery::SettingsDiscoveryError::PaneUrl(
                    format!("no pane {pane_id}").into(),
                ),
            )
        }
    }

    struct Fixture {
        dir: tempfile::TempDir,
        host: GadgetHost,
        context: ProvisioningContext,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let store: Arc<dyn SettingsStore> = Arc::new(
            FileSettingsStore::open(dir.path().join("settings.json")).expect("opens settings"),
        );
        let notifier = SettingsNotifier::new();
        let frecency = Arc::new(
            FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("opens frecency"),
        );
        let context = ProvisioningContext {
            services: Arc::new(RecordingHost::rooted_at(dir.path())),
            store: Arc::clone(&store),
            frecency: Arc::clone(&frecency),
            icon_cache: Arc::new(IconCache::new(dir.path().join("icons"))),
            metadata_service: Arc::new(
                WebsiteMetadataService::new(dir.path().join("metadata"), &notifier, 30)
                    .expect("metadata service"),
            ),
        };
        Fixture {
            host: GadgetHost::new(store, frecency),
            dir,
            context,
        }
    }

    /// Copy the committed minimal gadget into `<root>/gadgets/<name>`.
    fn install_minimal(root: &Path, name: &str) {
        let target = root.join("gadgets").join(name);
        std::fs::create_dir_all(&target).expect("create gadget dir");
        for file in ["manifest.toml", "minimal_gadget.wasm"] {
            std::fs::copy(Path::new(MINIMAL_FIXTURE).join(file), target.join(file))
                .expect("copy fixture file");
        }
    }

    // ---- prefix context ------------------------------------

    /// The loader's context over the embedded bundled list, with
    /// `bundled_ids` as the ids of the bundled gadgets.
    fn load_context<'a>(fixture: &'a mut Fixture, bundled_ids: &[&str]) -> GadgetLoadContext<'a> {
        let bundled = BundledGadgets {
            gadgets: bundled_ids.iter().map(|id| (*id).to_owned()).collect(),
            ..BundledGadgets::embedded()
        };
        GadgetLoadContext::new(
            bundled,
            crate::wasm::runtime::WasmRuntime::new().expect("runtime"),
            &mut fixture.host,
            Box::leak(Box::new(LogContext::test_context())),
            Box::leak(Box::new(new_registry())),
            fixture.dir.path(),
            &fixture.context,
        )
    }

    #[test]
    fn the_embedded_bundled_list_has_the_prefixes_of_the_bundled_gadgets() {
        let bundled = BundledGadgets::embedded();

        assert_eq!(
            bundled.prefixes.get("calculator").map(Vec::as_slice),
            Some(&["=".to_owned()][..])
        );
        assert_eq!(
            bundled.prefixes.get("emoji-picker").map(Vec::as_slice),
            Some(&[":".to_owned()][..])
        );
        for id in bundled.prefixes.keys() {
            assert!(bundled.gadgets.contains(id), "{id} is not a bundled gadget");
        }
        let mut all = bundled.all_prefixes().to_vec();
        all.sort();
        assert_eq!(all, [":", "="]);
    }

    #[test]
    fn a_system_gadget_is_the_reference() {
        let mut fixture = fixture();
        let ctx = load_context(&mut fixture, &[]);

        let context = prefix_context_for(&ctx, GadgetSourceKind::System, "calc");

        assert!(matches!(context, PrefixContext::Bundled));
    }

    #[test]
    fn a_user_gadget_is_checked_against_the_prefixes_of_every_bundled_gadget() {
        let mut fixture = fixture();
        let ctx = load_context(&mut fixture, &[]);

        let context = prefix_context_for(&ctx, GadgetSourceKind::User, "mine");

        let PrefixContext::Other(list) = context else {
            panic!("a user gadget is not bundled");
        };
        assert!(Arc::ptr_eq(&list, &ctx.bundled_prefixes));
        assert!(list.contains(&"=".to_owned()) && list.contains(&":".to_owned()));
    }

    #[test]
    fn a_dev_gadget_listed_in_bundled_toml_is_bundled_and_an_unlisted_one_is_not() {
        let mut fixture = fixture();
        let ctx = load_context(&mut fixture, &["calculator"]);

        let listed = prefix_context_for(&ctx, GadgetSourceKind::Dev, "calculator");
        let unlisted = prefix_context_for(&ctx, GadgetSourceKind::Dev, "hello-world");

        assert!(matches!(listed, PrefixContext::Bundled));
        assert!(matches!(unlisted, PrefixContext::Other(_)));
    }

    #[test]
    fn a_user_gadget_that_takes_a_bundled_id_is_not_bundled() {
        let mut fixture = fixture();
        let ctx = load_context(&mut fixture, &["calculator"]);

        let context = prefix_context_for(&ctx, GadgetSourceKind::User, "calculator");

        assert!(matches!(context, PrefixContext::Other(_)));
    }

    #[test]
    fn a_user_gadget_may_not_claim_a_prefix_under_a_bundled_one_while_the_bundled_gadget_is_off() {
        let mut fixture = fixture();
        let ctx = load_context(&mut fixture, &[]);
        // The calculator loads from the system root with a manifest that
        // names no prefix, and it never runs.
        prefix_context_for(&ctx, GadgetSourceKind::System, "calculator");

        let PrefixContext::Other(bundled) =
            prefix_context_for(&ctx, GadgetSourceKind::User, "mine")
        else {
            panic!("a user gadget is not bundled");
        };

        let problem = crate::wasm::manifest::prefix_rules::check_against_bundled(
            &["=x".to_owned()],
            &bundled,
        )
        .expect_err("`=x` sits under the calculator's `=`");
        assert!(problem.to_string().contains("`=`"), "{problem}");
    }

    #[test]
    fn the_bundled_ids_are_the_ones_of_the_embedded_list() {
        let ids = BundledGadgets::embedded().gadgets;
        assert!(ids.iter().any(|id| id == "calculator"), "{ids:?}");
        assert!(!ids.iter().any(|id| id == "hello-world"), "{ids:?}");
    }

    #[test]
    fn the_native_gadgets_register_as_builtin() {
        let mut fixture = fixture();

        register_builtin_gadgets(&mut fixture.host, &fixture.context, NoApps, NoPanes);

        let sources = fixture.host.gadget_sources();
        let mut ids: Vec<&str> = sources.keys().map(String::as_str).collect();
        ids.sort();
        assert_eq!(
            ids,
            [
                "app-launcher",
                "builtin-commands",
                "clipboard-manager",
                "system-commands",
                "system-preferences",
            ]
        );
        assert!(
            sources
                .values()
                .all(|kind| *kind == GadgetSourceKind::Builtin)
        );
    }

    /// The clipboard gadget asks for the app's directories while it is
    /// registered, so a host that cannot name them fails that one
    /// registration. The start goes on without it and reports why.
    #[test]
    fn a_native_gadget_that_fails_to_register_is_reported_not_a_panic() {
        let mut fixture = fixture();
        let services = Arc::new(RecordingHost::rooted_at(fixture.dir.path()));
        *services.directory_error.lock().expect("not poisoned") =
            Some("the profile directory is unknown".into());
        let context = ProvisioningContext {
            services,
            ..fixture.context
        };

        register_builtin_gadgets(&mut fixture.host, &context, NoApps, NoPanes);

        let sources = fixture.host.gadget_sources();
        assert!(
            !sources.contains_key("clipboard-manager"),
            "the failing registration left no gadget behind"
        );
        assert!(
            sources.contains_key("builtin-commands"),
            "the gadgets that need no directory still register"
        );
        let failures = fixture.host.load_failures();
        let failure = failures
            .iter()
            .find(|failure| failure.name == "Clipboard")
            .expect("the clipboard failure is recorded under the name Settings lists");
        assert_eq!(failure.path, None);
        assert!(
            failure
                .reason()
                .contains("the profile directory is unknown"),
            "{}",
            failure.reason()
        );
    }

    /// The console shows the failure with the gadget's id, the step and
    /// the host's own message, so a missing built-in gadget has a visible
    /// reason there as well as in Settings.
    #[test]
    fn a_failed_native_registration_writes_one_error_record_with_its_chain() {
        let mut fixture = fixture();
        let collector = crate::console::Collector::new(true);
        fixture.host.set_console(collector.log());
        let services = Arc::new(RecordingHost::rooted_at(fixture.dir.path()));
        *services.directory_error.lock().expect("not poisoned") =
            Some("the profile directory is unknown".into());
        let context = ProvisioningContext {
            services,
            ..fixture.context
        };

        register_builtin_gadgets(&mut fixture.host, &context, NoApps, NoPanes);

        let records: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.load")
            .collect();
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, crate::console::Level::Error);
        assert_eq!(
            records[0].fields,
            [(
                "source".to_owned(),
                crate::console::Value::Text("Builtin".to_owned())
            )]
        );
        let message = &records[0].message;
        assert!(
            message.starts_with("Could not register the built-in gadget clipboard-manager: "),
            "{message}"
        );
        assert!(
            message.contains("provision the capabilities of `clipboard-manager`: "),
            "{message}"
        );
        assert!(
            message.ends_with("the profile directory is unknown"),
            "{message}"
        );
    }

    /// The error of a registration that failed names the gadget and the
    /// step, above the host's own message.
    #[test]
    fn a_failed_registration_names_the_gadget_and_the_provisioning_step() {
        let mut fixture = fixture();
        let services = Arc::new(RecordingHost::rooted_at(fixture.dir.path()));
        *services.directory_error.lock().expect("not poisoned") =
            Some("the profile directory is unknown".into());
        let context = ProvisioningContext {
            services,
            ..fixture.context
        };

        register_builtin_gadgets(&mut fixture.host, &context, NoApps, NoPanes);

        let failures = fixture.host.load_failures();
        let failure = failures
            .iter()
            .find(|failure| failure.name == "Clipboard")
            .expect("the clipboard failure is recorded");
        let chain = failure.error.to_string();
        assert!(
            chain.starts_with("provision the capabilities of `clipboard-manager`: "),
            "{chain}"
        );
        assert!(
            chain.ends_with("the profile directory is unknown"),
            "{chain}"
        );
    }

    /// A gadget that is off opens no database, so a migration that would
    /// never end costs the start nothing and does not fail the load.
    #[test]
    fn a_gadget_whose_migration_never_ends_loads_without_opening_its_database() {
        crate::gadget_host::MIGRATION_LIMIT
            .with(|limit| limit.set(Some(std::time::Duration::from_millis(200))));
        let mut fixture = fixture();
        let gadget = fixture.dir.path().join("gadgets").join("endless");
        std::fs::create_dir_all(gadget.join("migrations")).expect("create gadget dir");
        std::fs::copy(
            Path::new(MINIMAL_FIXTURE).join("minimal_gadget.wasm"),
            gadget.join("minimal_gadget.wasm"),
        )
        .expect("copy the component");
        std::fs::write(
            gadget.join("migrations/001_endless.sql"),
            "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
             (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;",
        )
        .expect("write the migration");
        std::fs::write(
            gadget.join("manifest.toml"),
            "[gadget]\nid = \"endless\"\nname = \"Endless\"\ndescription = \"d\"\n\
             version = \"0.0.0\"\nwasm = \"minimal_gadget.wasm\"\nicon = \"heroicons:beaker\"\n\
             [permissions]\nsql-storage = true\n\
             [storage.sql]\nmigrations = [\"migrations/001_endless.sql\"]\n",
        )
        .expect("write the manifest");

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        assert_eq!(
            fixture.host.gadget_sources().get("endless"),
            Some(&GadgetSourceKind::User),
            "{:?}",
            fixture.host.load_failures()
        );
        let database = fixture
            .context
            .services
            .app_data_dir()
            .expect("app data dir")
            .join("gadget-home/endless/sql/storage.sqlite3");
        assert!(!database.exists(), "{}", database.display());
    }

    #[test]
    fn the_loader_hands_the_bundled_ids_to_the_host() {
        let mut fixture = fixture();

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        let ids = fixture.host.bundled_dev_ids();
        assert!(ids.iter().any(|id| id == "calculator"), "{ids:?}");
    }

    #[test]
    fn a_gadget_in_the_user_root_is_registered_and_its_source_kept() {
        let mut fixture = fixture();
        install_minimal(fixture.dir.path(), "minimal-gadget");
        let registry = new_registry();

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &registry,
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        assert_eq!(
            fixture.host.gadget_sources().get("minimal-gadget"),
            Some(&GadgetSourceKind::User)
        );
        assert!(
            registry
                .read()
                .expect("not poisoned")
                .contains_key("minimal-gadget")
        );
    }

    #[test]
    fn a_user_gadget_that_describes_a_prefix_under_a_bundled_one_fails_to_enable() {
        let mut fixture = fixture();
        let target = fixture.dir.path().join("gadgets/under-bundled-gadget");
        std::fs::create_dir_all(&target).expect("create gadget dir");
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/under-bundled-gadget");
        for file in ["manifest.toml", "under_bundled_gadget.wasm"] {
            std::fs::copy(source.join(file), target.join(file)).expect("copy fixture file");
        }
        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");
        fixture.context.store.set(
            "enabled.under-bundled-gadget",
            serde_json::Value::Bool(true),
        );

        fixture
            .host
            .retry_enable("under-bundled-gadget")
            .expect("the switch is on");

        let failures = fixture.host.enable_failures();
        let failure = failures
            .get("under-bundled-gadget")
            .expect("the gadget failed to start");
        assert!(
            failure.contains("`=x`") && failure.contains("`=`"),
            "{failure}"
        );
    }

    #[test]
    fn the_bundled_copy_shadows_a_user_copy_of_the_same_id() {
        let mut fixture = fixture();
        let resources = fixture.dir.path().join("resources");
        install_minimal(&resources, "minimal-gadget");
        install_minimal(fixture.dir.path(), "minimal-gadget-copy");

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            Some(&resources),
            &fixture.context,
        )
        .expect("scan succeeds");

        assert_eq!(
            fixture.host.gadget_sources().get("minimal-gadget"),
            Some(&GadgetSourceKind::System)
        );
    }

    #[test]
    fn a_broken_gadget_does_not_stop_the_others() {
        let mut fixture = fixture();
        install_minimal(fixture.dir.path(), "minimal-gadget");
        let broken = fixture.dir.path().join("gadgets/broken");
        std::fs::create_dir_all(&broken).expect("create broken dir");
        std::fs::write(broken.join("manifest.toml"), "this is not a manifest")
            .expect("write manifest");

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        let sources = fixture.host.gadget_sources();
        assert!(sources.contains_key("minimal-gadget"));
        assert!(!sources.contains_key("broken"));
    }

    // ---- load failures -------------------------------------

    #[test]
    fn a_source_that_cannot_be_opened_is_recorded_under_its_file_name_with_a_one_line_reason() {
        let mut fixture = fixture();
        let broken = fixture.dir.path().join("gadgets/broken");
        std::fs::create_dir_all(&broken).expect("create broken dir");
        std::fs::write(broken.join("manifest.toml"), "this is not a manifest")
            .expect("write manifest");

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        let failures: Vec<_> = fixture
            .host
            .load_failures()
            .iter()
            .filter(|failure| {
                failure
                    .path
                    .as_deref()
                    .is_some_and(|path| path.ends_with("gadgets/broken"))
            })
            .collect();
        assert_eq!(failures.len(), 1, "{failures:#?}");
        assert_eq!(failures[0].name, "broken");
        assert!(!failures[0].reason().is_empty());
        assert!(
            !failures[0].reason().contains('\n'),
            "{}",
            failures[0].reason()
        );
    }

    #[test]
    fn a_source_that_cannot_be_opened_names_the_step_that_could_not_open_it() {
        let mut fixture = fixture();
        let broken = fixture.dir.path().join("gadgets/broken");
        std::fs::create_dir_all(&broken).expect("create broken dir");
        std::fs::write(broken.join("manifest.toml"), "this is not a manifest")
            .expect("write manifest");

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        let failures = fixture.host.load_failures();
        let failure = failures
            .iter()
            .find(|failure| failure.name == "broken")
            .expect("the broken gadget is recorded");
        let chain = failure.error.to_string();
        assert!(chain.starts_with("open the gadget directory: "), "{chain}");
    }

    #[test]
    fn a_gadget_the_host_cannot_register_is_recorded_under_its_manifest_name() {
        let mut fixture = fixture();
        install_minimal(fixture.dir.path(), "minimal-gadget");
        // The manifest asks for SQL storage but names a migration that
        // the folder lacks, so the host cannot build the gadget's caps.
        let manifest = fixture
            .dir
            .path()
            .join("gadgets/minimal-gadget/manifest.toml");
        let mut text = std::fs::read_to_string(&manifest).expect("read manifest");
        text.push_str(
            "\n[permissions]\nsql-storage = true\n\n[storage.sql]\nmigrations = [\"absent.sql\"]\n",
        );
        std::fs::write(&manifest, text).expect("write manifest");

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        let failures: Vec<_> = fixture
            .host
            .load_failures()
            .iter()
            .filter(|failure| {
                failure
                    .path
                    .as_deref()
                    .is_some_and(|path| path.ends_with("gadgets/minimal-gadget"))
            })
            .collect();
        assert_eq!(failures.len(), 1, "{failures:#?}");
        assert_eq!(failures[0].name, "Minimal Test Gadget");
        assert!(!failures[0].reason().contains('\n'));
    }

    /// Loads the minimal gadget with its display name replaced by `name`
    /// and returns the host's load failure for it, if any.
    fn failure_of_minimal_gadget_named(name: &str) -> Option<crate::gadget_host::LoadFailure> {
        failure_of_minimal_gadget_replacing("Minimal Test Gadget", name)
    }

    /// Loads the minimal gadget with `from` in its manifest replaced by
    /// `to`, and returns the first failure the host recorded.
    fn failure_of_minimal_gadget_replacing(
        from: &str,
        to: &str,
    ) -> Option<crate::gadget_host::LoadFailure> {
        let mut fixture = fixture();
        install_minimal(fixture.dir.path(), "minimal-gadget");
        let manifest = fixture
            .dir
            .path()
            .join("gadgets/minimal-gadget/manifest.toml");
        let text = std::fs::read_to_string(&manifest).expect("read manifest");
        assert!(text.contains(from), "the fixture no longer holds {from:?}");
        let text = text.replace(from, to);
        std::fs::write(&manifest, text).expect("write manifest");

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        fixture.host.load_failures().first().cloned()
    }

    /// A gadget installed before versions had to be semantic no longer
    /// loads, and its card says why.
    #[test]
    fn a_version_that_is_no_semantic_version_gives_the_version_as_the_reason() {
        let failure =
            failure_of_minimal_gadget_replacing("version = \"0.0.0\"", "version = \"nightly\"")
                .expect("the version is refused");
        assert_eq!(
            failure.reason(),
            "invalid `gadget.version`: `nightly` is not a semantic version such as `1.2.0`: \
             unexpected character 'n' while parsing major version number"
        );
    }

    #[test]
    fn a_gadget_named_like_torchsnap_or_a_native_gadget_does_not_load() {
        for name in [
            "Torchsnap",
            "TORCHSNAP",
            "Clipboard",
            "App Launcher",
            "System Settings",
            "Commands",
            "System Commands",
            "C0mmands",
        ] {
            let failure =
                failure_of_minimal_gadget_named(name).unwrap_or_else(|| panic!("{name} loaded"));
            assert_eq!(failure.name, name);
            assert!(
                failure.reason().contains("the name looks like"),
                "{}",
                failure.reason()
            );
        }
    }

    #[test]
    fn a_gadget_with_a_name_that_cleaning_changes_does_not_load() {
        let failure = failure_of_minimal_gadget_named("Mini\u{200b}mal")
            .expect("the name has an invisible character");
        assert!(
            failure.reason().contains("control, direction or invisible"),
            "{}",
            failure.reason()
        );
    }

    #[test]
    fn a_gadget_with_an_ordinary_name_still_loads() {
        assert!(failure_of_minimal_gadget_named("Weather & Time").is_none());
    }

    /// Loads the minimal gadget with `extra` appended to its manifest and
    /// returns the one failure the host recorded for it.
    fn failure_of_minimal_gadget_with(extra: &str) -> crate::gadget_host::LoadFailure {
        let mut fixture = fixture();
        install_minimal(fixture.dir.path(), "minimal-gadget");
        let manifest = fixture
            .dir
            .path()
            .join("gadgets/minimal-gadget/manifest.toml");
        let mut text = std::fs::read_to_string(&manifest).expect("read manifest");
        text.push_str(extra);
        std::fs::write(&manifest, text).expect("write manifest");

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        let failures = fixture.host.load_failures();
        assert_eq!(failures.len(), 1, "{failures:#?}");
        failures[0].clone()
    }

    #[test]
    fn a_bad_settings_page_gives_the_located_problem_as_the_reason() {
        let failure = failure_of_minimal_gadget_with(
            "\n[settings]\nflag = true\n\n[[settings-page.section]]\ntitle = \"Main\"\n\n\
             [[settings-page.section.item]]\ntype = \"chart\"\n",
        );

        assert_eq!(
            failure.reason(),
            "invalid settings page: section 1 \"Main\", item 1: unknown item type \"chart\""
        );
    }

    #[test]
    fn a_bad_command_rule_gives_the_rule_and_the_problem_as_the_reason() {
        let failure = failure_of_minimal_gadget_with("\n[[permissions.command]]\nbinary = \"\"\n");

        assert_eq!(
            failure.reason(),
            "`[[permissions.command]]` rule 0 has empty `binary`"
        );
    }

    #[test]
    fn loaded_and_shadowed_gadgets_are_no_load_failures() {
        let mut fixture = fixture();
        let resources = fixture.dir.path().join("resources");
        install_minimal(&resources, "minimal-gadget");
        install_minimal(fixture.dir.path(), "minimal-gadget-copy");

        load_wasm_gadgets(
            &mut fixture.host,
            &LogContext::test_context(),
            &new_registry(),
            fixture.dir.path(),
            Some(&resources),
            &fixture.context,
        )
        .expect("scan succeeds");

        assert!(
            fixture.host.load_failures().iter().all(|failure| !failure
                .path
                .as_deref()
                .is_some_and(|path| path.ends_with("minimal-gadget"))
                && !failure
                    .path
                    .as_deref()
                    .is_some_and(|path| path.ends_with("minimal-gadget-copy"))),
            "{:#?}",
            fixture.host.load_failures()
        );
    }

    // ---- console records -----------------------------------

    use crate::console::{Level, Origin, Record, Value};

    /// Everything the scan wrote, without the collector's start note.
    fn written(collector: &crate::console::Collector) -> Vec<Arc<Record>> {
        collector.records().into_iter().skip(1).collect()
    }

    #[test]
    fn loading_a_gadget_writes_one_host_record_about_it_with_version_source_and_path() {
        let mut fixture = fixture();
        install_minimal(fixture.dir.path(), "minimal-gadget");
        let (log_ctx, collector) = LogContext::test_context_collecting();

        load_wasm_gadgets(
            &mut fixture.host,
            &log_ctx,
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        // A debug build also scans the repository's own gadget directory,
        // so the records about other gadgets are not this test's.
        let loads: Vec<_> = written(&collector)
            .into_iter()
            .filter(|r| r.target == "gadget.load" && r.gadget.as_deref() == Some("minimal-gadget"))
            .collect();
        assert_eq!(loads.len(), 1, "{loads:#?}");
        let load = &loads[0];
        assert_eq!(load.origin, Origin::Host);
        assert_eq!(load.level, Level::Info);
        assert_eq!(load.gadget.as_deref(), Some("minimal-gadget"));
        assert!(
            load.message.starts_with("Loaded minimal-gadget "),
            "{}",
            load.message
        );
        let keys: Vec<_> = load.fields.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["version", "source", "path"]);
    }

    #[test]
    fn a_broken_gadget_writes_one_error_record_naming_its_path() {
        let mut fixture = fixture();
        let broken = fixture.dir.path().join("gadgets/broken");
        std::fs::create_dir_all(&broken).expect("create broken dir");
        std::fs::write(broken.join("manifest.toml"), "this is not a manifest")
            .expect("write manifest");
        let (log_ctx, collector) = LogContext::test_context_collecting();

        load_wasm_gadgets(
            &mut fixture.host,
            &log_ctx,
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        let records: Vec<_> = written(&collector)
            .into_iter()
            .filter(|r| r.message.contains("gadgets/broken"))
            .collect();
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, Level::Error);
        assert_eq!(records[0].target, "gadget.load");
        assert!(
            records[0].message.starts_with("Could not load "),
            "{}",
            records[0].message
        );
        assert!(records[0].message.contains("broken"));
        let path = records[0]
            .fields
            .iter()
            .find(|(k, _)| k == "path")
            .expect("path field");
        assert!(
            matches!(&path.1, Value::Text(p) if p.ends_with("gadgets/broken")),
            "{path:?}"
        );
    }

    /// A key the host does not read is a likely typo, so the gadget's
    /// console gets one warn record per key while the gadget loads.
    #[test]
    fn each_unknown_manifest_key_writes_one_warn_record_for_the_gadget() {
        let mut fixture = fixture();
        install_minimal(fixture.dir.path(), "minimal-gadget");
        let manifest = fixture
            .dir
            .path()
            .join("gadgets/minimal-gadget/manifest.toml");
        let text = std::fs::read_to_string(&manifest).expect("read manifest");
        let text = text.replace("[gadget]\n", "[gadget]\nauthor = \"Jane\"\n")
            + "\n[frontend]\nlauncher-bundle = \"x.js\"\n";
        std::fs::write(&manifest, text).expect("write manifest");
        let (log_ctx, collector) = LogContext::test_context_collecting();

        load_wasm_gadgets(
            &mut fixture.host,
            &log_ctx,
            &new_registry(),
            fixture.dir.path(),
            None,
            &fixture.context,
        )
        .expect("scan succeeds");

        let warnings: Vec<_> = written(&collector)
            .into_iter()
            .filter(|r| r.level == Level::Warn && r.gadget.as_deref() == Some("minimal-gadget"))
            .map(|r| (r.target.clone(), r.message.clone()))
            .collect();
        assert_eq!(
            warnings,
            [
                (
                    "gadget.load".to_owned(),
                    "manifest.toml has the key `frontend`, which this Torchsnap does not know \
                     and ignores"
                        .to_owned()
                ),
                (
                    "gadget.load".to_owned(),
                    "manifest.toml has the key `gadget.author`, which this Torchsnap does not \
                     know and ignores"
                        .to_owned()
                ),
            ]
        );
        assert!(
            fixture.host.gadget_sources().contains_key("minimal-gadget"),
            "the gadget loads all the same"
        );
    }

    #[test]
    fn a_gadget_shadowed_by_an_earlier_root_writes_one_warn_record_about_it() {
        let mut fixture = fixture();
        let resources = fixture.dir.path().join("resources");
        install_minimal(&resources, "minimal-gadget");
        install_minimal(fixture.dir.path(), "minimal-gadget-copy");
        let (log_ctx, collector) = LogContext::test_context_collecting();

        load_wasm_gadgets(
            &mut fixture.host,
            &log_ctx,
            &new_registry(),
            fixture.dir.path(),
            Some(&resources),
            &fixture.context,
        )
        .expect("scan succeeds");

        let skipped: Vec<_> = written(&collector)
            .into_iter()
            .filter(|r| r.level == Level::Warn)
            .collect();
        assert_eq!(skipped.len(), 1, "{skipped:#?}");
        assert_eq!(skipped[0].gadget.as_deref(), Some("minimal-gadget"));
        assert!(
            skipped[0]
                .message
                .contains("already loaded from an earlier root")
        );
    }
}
