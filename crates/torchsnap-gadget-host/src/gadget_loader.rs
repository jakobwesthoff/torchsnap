// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use anyhow::Context as _;
use torchsnap_gadget_manifest::{GadgetId, GadgetPlatform, in_words, runs_on};

/// The systems the Clipboard gadget runs on. Its backend exists for
/// macOS only.
const CLIPBOARD_PLATFORMS: [GadgetPlatform; 1] = [GadgetPlatform::Macos];

// =========================================================
// Built-in gadgets
// =========================================================

/// Register the gadgets compiled into the binary. They are tagged
/// `Builtin`, which the Gadgets settings panel uses to suppress the
/// uninstall action. The app launcher and the system settings gadget
/// list what the embedding application's discoveries find.
///
/// A built-in gadget names the systems it runs on at its registration,
/// with the type a manifest's `platforms` uses. One that does not run on
/// this system is left out with an Info record in the console.
///
/// A registration that fails is logged and recorded as a load failure,
/// like a WASM gadget that does not load, so the other gadgets still
/// start. It fails when the host cannot name a directory the gadget asks
/// for.
pub fn register_builtin_gadgets(
    host: &mut crate::GadgetHost,
    prov_ctx: &crate::ProvisioningContext,
    app_discovery: impl torchsnap_builtin_gadgets::ports::installed_apps::InstalledApps + 'static,
    settings_discovery: impl torchsnap_builtin_gadgets::ports::settings_discovery::SettingsDiscovery
    + 'static,
    clipboard: std::sync::Arc<dyn torchsnap_builtin_gadgets::ports::clipboard::SystemClipboard>,
    system_actions: std::sync::Arc<
        dyn torchsnap_builtin_gadgets::ports::system_actions::SystemActions,
    >,
) {
    register_builtin_gadgets_on(
        host,
        GadgetPlatform::current(),
        prov_ctx,
        app_discovery,
        settings_discovery,
        clipboard,
        system_actions,
    );
}

/// [`register_builtin_gadgets`] for `system`, so a test can register for
/// each system on one machine.
fn register_builtin_gadgets_on(
    host: &mut crate::GadgetHost,
    system: Option<GadgetPlatform>,
    prov_ctx: &crate::ProvisioningContext,
    app_discovery: impl torchsnap_builtin_gadgets::ports::installed_apps::InstalledApps + 'static,
    settings_discovery: impl torchsnap_builtin_gadgets::ports::settings_discovery::SettingsDiscovery
    + 'static,
    clipboard: std::sync::Arc<dyn torchsnap_builtin_gadgets::ports::clipboard::SystemClipboard>,
    system_actions: std::sync::Arc<
        dyn torchsnap_builtin_gadgets::ports::system_actions::SystemActions,
    >,
) {
    // The name Settings lists, where the gadget has one.
    let mut outcomes = Vec::new();
    outcomes.push((
        torchsnap_builtin_gadgets::commands::gadget_id(),
        "app-torchsnap-builtin-commands",
        host.register_with_caps::<torchsnap_builtin_gadgets::commands::BuiltInCommandsGadget, _>(
            torchsnap_builtin_gadgets::commands::gadget_id(),
            vec![],
            prov_ctx,
            None,
            |_caps| Ok(torchsnap_builtin_gadgets::commands::BuiltInCommandsGadget),
            torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::Builtin,
        ),
    ));
    outcomes.push((
        torchsnap_builtin_gadgets::system_commands::gadget_id(),
        "app-torchsnap-system-commands",
        host.register_with_caps::<torchsnap_builtin_gadgets::system_commands::SystemCommandsGadget, _>(
            torchsnap_builtin_gadgets::system_commands::gadget_id(),
            torchsnap_builtin_gadgets::system_commands::SystemCommandsGadget::cap_requests(),
            prov_ctx,
            None,
            |caps| {
                Ok(torchsnap_builtin_gadgets::system_commands::SystemCommandsGadget::new(
                    caps,
                    system_actions,
                ))
            },
            torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::Builtin,
        ),
    ));
    outcomes.push((
        torchsnap_builtin_gadgets::app_launcher::gadget_id(),
        torchsnap_builtin_gadgets::app_launcher::metadata().label,
        host.register_with_caps::<torchsnap_builtin_gadgets::app_launcher::AppLauncherGadget, _>(
            torchsnap_builtin_gadgets::app_launcher::gadget_id(),
            torchsnap_builtin_gadgets::app_launcher::AppLauncherGadget::cap_requests(),
            prov_ctx,
            None,
            |caps| {
                Ok(
                    torchsnap_builtin_gadgets::app_launcher::AppLauncherGadget::new(
                        caps,
                        app_discovery,
                    ),
                )
            },
            torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::Builtin,
        ),
    ));
    outcomes.push((
        torchsnap_builtin_gadgets::system_preferences::gadget_id(),
        torchsnap_builtin_gadgets::system_preferences::metadata().label,
        host.register_with_caps::<torchsnap_builtin_gadgets::system_preferences::SystemPreferencesGadget, _>(
            torchsnap_builtin_gadgets::system_preferences::gadget_id(),
            torchsnap_builtin_gadgets::system_preferences::SystemPreferencesGadget::cap_requests(),
            prov_ctx,
            None,
            |caps| {
                Ok(
                    torchsnap_builtin_gadgets::system_preferences::SystemPreferencesGadget::new(
                        caps,
                        settings_discovery,
                    ),
                )
            },
            torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::Builtin,
        ),
    ));
    if runs_on(&CLIPBOARD_PLATFORMS, system) {
        outcomes.push((
            torchsnap_builtin_gadgets::clipboard::gadget_id(),
            torchsnap_builtin_gadgets::clipboard::metadata().label,
            host.register_with_caps::<torchsnap_builtin_gadgets::clipboard::ClipboardGadget, _>(
                torchsnap_builtin_gadgets::clipboard::gadget_id(),
                torchsnap_builtin_gadgets::clipboard::ClipboardGadget::cap_requests(),
                prov_ctx,
                None,
                |caps| {
                    Ok(torchsnap_builtin_gadgets::clipboard::ClipboardGadget::new(
                        caps, clipboard,
                    ))
                },
                torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::Builtin,
            ),
        ));
    } else {
        let clipboard_id = torchsnap_builtin_gadgets::clipboard::gadget_id();
        torchsnap_base::record!(
            host.console(),
            Info,
            "gadget.load",
            source = format!("{:?}", torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::Builtin);
            "Skipped the built-in gadget {clipboard_id}: it runs on {} only",
            in_words(&CLIPBOARD_PLATFORMS)
        );
    }

    for (id, name, outcome) in outcomes {
        if let Err(error) = outcome {
            torchsnap_base::record!(
                host.console(),
                Error,
                "gadget.load",
                source = format!("{:?}", torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::Builtin);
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
// `torchsnap_gadget_services::gadget_source::discovery`) for gadget archives and directory-form
// gadgets, instantiates each one once, and registers it with
// the `GadgetHost` tagged with its `GadgetSourceKind`.
//
// Cross-root collision rule: the first root that offers a gadget
// id owns it, whether or not that copy loads. A copy that fails
// is shown as failed and no later root takes its place.
//
// The ids of `gadgets/bundled.toml` are reserved for the roots
// that ship with the app (System and Dev). A copy of the User root
// under such an id is refused even when no bundled copy exists or
// the bundled copy fails, because the id decides which home,
// database, settings and usage history a gadget runs on.
//
// The display name of a gadget that ships with the app is protected
// against later gadgets from the moment its source opens, whether or not
// the gadget then loads. A source that cannot be opened has no readable
// name to protect.
//
// Per-root precedence between an archive and a directory of the
// same name is owned by
// `torchsnap_gadget_services::gadget_source::discovery::scan_gadget_entries`.
// =========================================================

pub fn load_wasm_gadgets(
    host: &mut crate::GadgetHost,
    console: &torchsnap_base::console::Log,
    source_registry: &torchsnap_gadget_services::gadget_source::source_registry::GadgetSourceRegistry,
    app_data_dir: &std::path::Path,
    resource_dir: Option<&std::path::Path>,
    prov_ctx: &crate::ProvisioningContext,
    compiler: torchsnap_gadget_runtime::runtime::Compiler,
) -> anyhow::Result<usize> {
    let runtime = torchsnap_gadget_runtime::runtime::WasmRuntime::new(compiler)
        .context("create the WASM runtime")?;
    load_wasm_gadgets_with(
        GadgetLoadContext::new(
            BundledGadgets::embedded(),
            runtime,
            host,
            console,
            source_registry,
            app_data_dir,
            prov_ctx,
        ),
        resource_dir,
    )
}

/// [`load_wasm_gadgets`] in a given context, so a test can reserve the id
/// of a fixture gadget in the context's bundled list.
fn load_wasm_gadgets_with(
    mut ctx: GadgetLoadContext<'_>,
    resource_dir: Option<&std::path::Path>,
) -> anyhow::Result<usize> {
    let console = ctx.console;
    let roots = torchsnap_gadget_services::gadget_source::discovery::enumerate_search_roots(
        resource_dir,
        ctx.app_data_dir,
    );

    let mut loaded_ids: std::collections::HashSet<GadgetId> = std::collections::HashSet::new();
    let mut count: usize = 0;

    // The roots of bundled gadgets come before the User root, so their
    // names are protected by the time the user's gadgets are checked.
    let mut protected = torchsnap_gadget_services::host_api::gadget_name::fixed_protected_names();
    let fixed_name_count = protected.len();

    for (source_kind, root) in roots {
        for path in torchsnap_gadget_services::gadget_source::discovery::scan_gadget_entries(
            &root,
            source_kind,
        ) {
            // Open the source once. On any error — corrupt
            // archive, missing manifest, failing path guard —
            // log and move on so one broken gadget does not
            // prevent the rest from loading.
            let source: Arc<
                dyn torchsnap_gadget_services::gadget_source::source::GadgetSource + Send + Sync,
            > = match open_gadget_source(&path) {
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

            let id = &source.manifest().gadget.id;
            let display_name = source.manifest().gadget.name.as_str();
            if source_kind
                == torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::User
                && ctx.bundled_ids.contains(id)
            {
                let error = anyhow::anyhow!(
                    "the id `{id}` is reserved for the gadget of that id that ships with Torchsnap"
                );
                log_loader_error(console, &path, source_kind, &error);
                ctx.host.record_load_failure(load_failure(
                    display_name.to_owned(),
                    Some(&path),
                    error,
                ));
                continue;
            }
            // The start moves what a profile keeps under an old id to the
            // new id, so a user gadget under an old id would hand its
            // state to Torchsnap's gadget.
            if source_kind
                == torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::User
                && let Some(new_id) = torchsnap_base::renamed_gadgets::renamed_to(id.as_str())
            {
                let error = anyhow::anyhow!(
                    "the id `{id}` is reserved: it is the old id of the gadget `{new_id}` that ships with Torchsnap"
                );
                log_loader_error(console, &path, source_kind, &error);
                ctx.host.record_load_failure(load_failure(
                    display_name.to_owned(),
                    Some(&path),
                    error,
                ));
                continue;
            }
            if let Err(error) = torchsnap_gadget_services::host_api::gadget_name::check_display_name(
                display_name,
                id,
                &protected,
            ) {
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
            let gadget_id = source.manifest().gadget.id.clone();
            if !loaded_ids.insert(gadget_id.clone()) {
                torchsnap_base::record!(
                    console.for_gadget(gadget_id.as_str()),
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
                torchsnap_base::record!(
                    console.for_gadget(gadget_id.as_str()),
                    Warn,
                    "gadget.load",
                    path = path;
                    "{}",
                    warning
                );
            }

            let version = source.manifest().gadget.version.clone();
            let name = source.manifest().gadget.name.clone();

            // The name is protected from here on, before the gadget loads:
            // a bundled gadget that fails to load still owns its name, so
            // a user gadget cannot pass for it in its place.
            if source_kind.ships_with_app(&gadget_id, &ctx.bundled_ids) {
                protected.push(
                    torchsnap_gadget_services::host_api::gadget_name::ProtectedName::new(
                        Some(&gadget_id),
                        &name,
                    ),
                );
            }

            // Skipped, not failed: Settings lists no gadget that was never
            // meant to run here. Its id and name stay reserved above.
            let platforms = &source.manifest().gadget.platforms;
            if !runs_on(platforms, ctx.system) {
                torchsnap_base::record!(
                    console.for_gadget(gadget_id.as_str()),
                    Info,
                    "gadget.load",
                    version = version,
                    source = format!("{source_kind:?}"),
                    path = path;
                    "Skipped {gadget_id} {version}: it runs on {} only",
                    in_words(platforms)
                );
                continue;
            }
            match load_single_wasm_gadget(&mut ctx, source, source_kind) {
                Ok(gadget_id) => {
                    torchsnap_base::record!(
                        console.for_gadget(gadget_id.as_str()),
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
                    log_loader_error(console, &path, source_kind, &e);
                    ctx.host
                        .record_load_failure(load_failure(name, Some(&path), e));
                }
            }
        }
    }

    ctx.host.set_bundled_dev_ids(ctx.bundled_ids.clone());
    // What follows the fixed names are the bundled gadgets' own, which the
    // install review reserves as well.
    ctx.host
        .set_bundled_names(protected.split_off(fixed_name_count));
    Ok(count)
}

/// How a gadget's prefixes relate to the bundled gadgets'.
fn prefix_context_for(
    ctx: &GadgetLoadContext,
    source_kind: torchsnap_gadget_services::gadget_source::source::GadgetSourceKind,
    gadget_id: &GadgetId,
) -> torchsnap_gadget_runtime::manifest::prefix_rules::PrefixContext {
    use torchsnap_gadget_runtime::manifest::prefix_rules::PrefixContext;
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
    gadgets: Vec<GadgetId>,
    #[serde(default)]
    prefixes: std::collections::BTreeMap<GadgetId, Vec<String>>,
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
    fn all_prefixes(&self) -> torchsnap_gadget_runtime::manifest::prefix_rules::BundledPrefixes {
        self.prefixes.values().flatten().cloned().collect()
    }
}

/// The ids of `gadgets/bundled.toml`. They are reserved: no gadget of the
/// user's directory loads or installs under one of them.
pub fn bundled_gadget_ids() -> Vec<GadgetId> {
    BundledGadgets::embedded().gadgets
}

/// Open a gadget source from a filesystem path, choosing
/// `DirectorySource` vs `ArchiveSource` by directory-ness.
/// Split out of `load_wasm_gadgets` so the collision check
/// can run against the manifest id *before* the expensive
/// WASM compile in `WasmGadgetBridge::new`.
fn open_gadget_source(
    path: &std::path::Path,
) -> anyhow::Result<
    Arc<dyn torchsnap_gadget_services::gadget_source::source::GadgetSource + Send + Sync>,
> {
    if path.is_dir() {
        Ok(Arc::new(
            torchsnap_gadget_services::gadget_source::source::DirectorySource::open(path)
                .context("open the gadget directory")?,
        ))
    } else {
        Ok(Arc::new(
            torchsnap_gadget_services::gadget_source::source::ArchiveSource::open(path)
                .context("open the gadget archive")?,
        ))
    }
}

/// What the host keeps about a skipped gadget.
fn load_failure(
    name: String,
    path: Option<&std::path::Path>,
    error: anyhow::Error,
) -> crate::LoadFailure {
    crate::LoadFailure::new(name, path.map(std::path::Path::to_path_buf), error)
}

/// Write the load-failure record. Used for both source-open and
/// bridge-construction failures so the two surface identically in the
/// console.
fn log_loader_error(
    console: &torchsnap_base::console::Log,
    path: &std::path::Path,
    source_kind: torchsnap_gadget_services::gadget_source::source::GadgetSourceKind,
    error: &anyhow::Error,
) {
    torchsnap_base::record!(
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
    bundled_prefixes: torchsnap_gadget_runtime::manifest::prefix_rules::BundledPrefixes,
    /// Ids of the gadgets that ship with the app but load from the repository
    /// in a debug build, where no bundle exists.
    bundled_ids: Vec<GadgetId>,
    runtime: Arc<torchsnap_gadget_runtime::runtime::WasmRuntime>,
    host: &'a mut crate::GadgetHost,
    console: &'a torchsnap_base::console::Log,
    source_registry:
        &'a torchsnap_gadget_services::gadget_source::source_registry::GadgetSourceRegistry,
    app_data_dir: &'a std::path::Path,
    prov_ctx: &'a crate::ProvisioningContext,
    /// The system the app runs on; a gadget whose `platforms` leave it out
    /// does not load.
    system: Option<GadgetPlatform>,
}

impl<'a> GadgetLoadContext<'a> {
    fn new(
        bundled: BundledGadgets,
        runtime: Arc<torchsnap_gadget_runtime::runtime::WasmRuntime>,
        host: &'a mut crate::GadgetHost,
        console: &'a torchsnap_base::console::Log,
        source_registry: &'a torchsnap_gadget_services::gadget_source::source_registry::GadgetSourceRegistry,
        app_data_dir: &'a std::path::Path,
        prov_ctx: &'a crate::ProvisioningContext,
    ) -> Self {
        Self {
            bundled_prefixes: bundled.all_prefixes(),
            bundled_ids: bundled.gadgets,
            runtime,
            host,
            console,
            source_registry,
            app_data_dir,
            prov_ctx,
            system: GadgetPlatform::current(),
        }
    }
}

fn load_single_wasm_gadget(
    ctx: &mut GadgetLoadContext,
    source: Arc<dyn torchsnap_gadget_services::gadget_source::source::GadgetSource + Send + Sync>,
    source_kind: torchsnap_gadget_services::gadget_source::source::GadgetSourceKind,
) -> anyhow::Result<GadgetId> {
    let gadget_id = source.manifest().gadget.id.clone();
    let manifest = source.manifest().clone();
    let source_path = source.root_path().to_path_buf();

    let cap_requests =
        torchsnap_gadget_runtime::bridge::WasmGadgetBridge::cap_requests_from_manifest(
            &manifest, &*source,
        )
        .with_context(|| format!("read the capability requests of `{gadget_id}`"))?;

    let runtime = Arc::clone(&ctx.runtime);
    let console = ctx.console.clone();
    let app_data_dir = ctx.app_data_dir;
    let app_cache_dir = ctx
        .prov_ctx
        .services
        .app_cache_dir()
        .context("resolve the app cache directory")?;
    let compile_cache = torchsnap_base::app_dirs::compile_cache_dir(&app_cache_dir, &gadget_id);

    let prefix_context = prefix_context_for(ctx, source_kind, &gadget_id);

    ctx.host
        .register_with_caps::<torchsnap_gadget_runtime::bridge::WasmGadgetBridge, _>(
            &gadget_id,
            cap_requests,
            ctx.prov_ctx,
            Some(&source_path),
            |caps| {
                torchsnap_gadget_runtime::bridge::WasmGadgetBridge::new(
                    manifest,
                    runtime,
                    console,
                    Arc::clone(&source),
                    app_data_dir,
                    compile_cache,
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
#[path = "gadget_loader_tests.rs"]
mod tests;
