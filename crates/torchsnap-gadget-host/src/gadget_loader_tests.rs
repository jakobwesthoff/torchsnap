// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use super::*;
use crate::{GadgetHost, ProvisioningContext};
use torchsnap_base::console::testing::{collecting_console, quiet_console};
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_base::settings::{Durability, FileSettingsStore, SettingsStore};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_runtime::manifest::prefix_rules::PrefixContext;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::gadget_source::source_registry::new_registry;
use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, OnChange, WatchHandle, WriteMarks,
};
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;

const MINIMAL_FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../torchsnap-gadget-runtime/tests/fixtures/minimal-gadget"
);

/// Registration needs discoveries; these tests never search.
struct NoApps;

impl torchsnap_builtin_gadgets::ports::installed_apps::InstalledApps for NoApps {
    fn discover(
        &self,
    ) -> Result<
        Vec<torchsnap_builtin_gadgets::ports::installed_apps::DiscoveredApp>,
        torchsnap_builtin_gadgets::ports::installed_apps::InstalledAppsError,
    > {
        Ok(Vec::new())
    }

    fn icon(
        &self,
        _app: &torchsnap_builtin_gadgets::ports::installed_apps::DiscoveredApp,
    ) -> Result<
        Option<torchsnap_builtin_gadgets::ports::icon::SystemIcon>,
        torchsnap_builtin_gadgets::ports::installed_apps::InstalledAppsError,
    > {
        Ok(None)
    }

    fn launch(
        &self,
        _app_id: &str,
        _limit: &torchsnap_gadget_services::host_api::host::OpenLimit,
    ) -> Result<(), torchsnap_builtin_gadgets::ports::installed_apps::InstalledAppsError> {
        Ok(())
    }
}

/// Registration needs a clipboard and a script runner too.
struct NoSystem;

impl torchsnap_builtin_gadgets::ports::clipboard::SystemClipboard for NoSystem {
    fn watch(&self, _on_change: OnChange) -> anyhow::Result<WatchHandle> {
        Ok(WatchHandle::new(|| {}))
    }

    fn write(&self, contents: Vec<ClipContent>, _marks: &WriteMarks) -> anyhow::Result<()> {
        anyhow::bail!("no paste expected, got {contents:?}")
    }
}

impl torchsnap_builtin_gadgets::ports::system_actions::SystemActions for NoSystem {
    fn available(&self) -> Vec<torchsnap_builtin_gadgets::ports::system_actions::SystemAction> {
        Vec::new()
    }

    fn run(
        &self,
        action: torchsnap_builtin_gadgets::ports::system_actions::SystemAction,
    ) -> anyhow::Result<()> {
        anyhow::bail!("no system action expected, got {action:?}")
    }
}

struct NoPanes;

impl torchsnap_builtin_gadgets::ports::settings_discovery::SettingsDiscovery for NoPanes {
    fn discover(
        &self,
    ) -> Result<
        Vec<torchsnap_builtin_gadgets::ports::settings_discovery::SettingsPane>,
        torchsnap_builtin_gadgets::ports::settings_discovery::SettingsDiscoveryError,
    > {
        Ok(Vec::new())
    }

    fn icon(
        &self,
        _source: &Path,
    ) -> Result<
        Option<torchsnap_builtin_gadgets::ports::icon::SystemIcon>,
        torchsnap_builtin_gadgets::ports::settings_discovery::SettingsDiscoveryError,
    > {
        Ok(None)
    }

    fn open(
        &self,
        pane_id: &str,
        _limit: &torchsnap_gadget_services::host_api::host::OpenLimit,
    ) -> Result<(), torchsnap_builtin_gadgets::ports::settings_discovery::SettingsDiscoveryError>
    {
        Err(
            torchsnap_builtin_gadgets::ports::settings_discovery::SettingsDiscoveryError::Open(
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
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens settings"),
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
        migration_limit: crate::MIGRATION_TIMEOUT,
        command_profile: torchsnap_gadget_services::caps::CommandProfile::macos(
            std::env::temp_dir(),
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
        gadgets: bundled_ids.iter().map(|id| gid(id)).collect(),
        ..BundledGadgets::embedded()
    };
    GadgetLoadContext::new(
        bundled,
        torchsnap_gadget_runtime::runtime::WasmRuntime::new(
            torchsnap_gadget_runtime::runtime::Compiler::InProcess,
        )
        .expect("runtime"),
        &mut fixture.host,
        Box::leak(Box::new(quiet_console())),
        Box::leak(Box::new(new_registry())),
        fixture.dir.path(),
        &fixture.context,
    )
}

#[test]
fn the_embedded_bundled_list_has_the_prefixes_of_the_bundled_gadgets() {
    let bundled = BundledGadgets::embedded();

    assert_eq!(
        bundled
            .prefixes
            .get("app-torchsnap-calculator")
            .map(Vec::as_slice),
        Some(&["=".to_owned()][..])
    );
    assert_eq!(
        bundled
            .prefixes
            .get("app-torchsnap-emoji-picker")
            .map(Vec::as_slice),
        Some(&[":".to_owned()][..])
    );
    assert_eq!(
        bundled
            .prefixes
            .get("app-torchsnap-dictionary")
            .map(Vec::as_slice),
        Some(&["dict ".to_owned()][..])
    );
    assert_eq!(
        bundled
            .prefixes
            .get("app-torchsnap-calendar")
            .map(Vec::as_slice),
        Some(&["cal ".to_owned()][..])
    );
    for id in bundled.prefixes.keys() {
        assert!(bundled.gadgets.contains(id), "{id} is not a bundled gadget");
    }
    let mut all = bundled.all_prefixes().to_vec();
    all.sort();
    assert_eq!(all, [":", "=", "cal ", "dict "]);
}

#[test]
fn a_system_gadget_is_the_reference() {
    let mut fixture = fixture();
    let ctx = load_context(&mut fixture, &[]);

    let context = prefix_context_for(&ctx, GadgetSourceKind::System, &gid("calc"));

    assert!(matches!(context, PrefixContext::Bundled));
}

#[test]
fn a_user_gadget_is_checked_against_the_prefixes_of_every_bundled_gadget() {
    let mut fixture = fixture();
    let ctx = load_context(&mut fixture, &[]);

    let context = prefix_context_for(&ctx, GadgetSourceKind::User, &gid("mine"));

    let PrefixContext::Other(list) = context else {
        panic!("a user gadget is not bundled");
    };
    assert!(Arc::ptr_eq(&list, &ctx.bundled_prefixes));
    assert!(list.contains(&"=".to_owned()) && list.contains(&":".to_owned()));
}

#[test]
fn a_dev_gadget_listed_in_bundled_toml_is_bundled_and_an_unlisted_one_is_not() {
    let mut fixture = fixture();
    let ctx = load_context(&mut fixture, &["app-torchsnap-calculator"]);

    let listed = prefix_context_for(
        &ctx,
        GadgetSourceKind::Dev,
        &gid("app-torchsnap-calculator"),
    );
    let unlisted = prefix_context_for(
        &ctx,
        GadgetSourceKind::Dev,
        &gid("app-torchsnap-hello-world"),
    );

    assert!(matches!(listed, PrefixContext::Bundled));
    assert!(matches!(unlisted, PrefixContext::Other(_)));
}

#[test]
fn a_user_gadget_that_takes_a_bundled_id_is_not_bundled() {
    let mut fixture = fixture();
    let ctx = load_context(&mut fixture, &["app-torchsnap-calculator"]);

    let context = prefix_context_for(
        &ctx,
        GadgetSourceKind::User,
        &gid("app-torchsnap-calculator"),
    );

    assert!(matches!(context, PrefixContext::Other(_)));
}

#[test]
fn a_user_gadget_may_not_claim_a_prefix_under_a_bundled_one_while_the_bundled_gadget_is_off() {
    let mut fixture = fixture();
    let ctx = load_context(&mut fixture, &[]);
    // The calculator loads from the system root with a manifest that
    // names no prefix, and it never runs.
    prefix_context_for(
        &ctx,
        GadgetSourceKind::System,
        &gid("app-torchsnap-calculator"),
    );

    let PrefixContext::Other(bundled) =
        prefix_context_for(&ctx, GadgetSourceKind::User, &gid("mine"))
    else {
        panic!("a user gadget is not bundled");
    };

    let problem = torchsnap_gadget_runtime::manifest::prefix_rules::check_against_bundled(
        &["=x".to_owned()],
        &bundled,
    )
    .expect_err("`=x` sits under the calculator's `=`");
    assert!(problem.to_string().contains("`=`"), "{problem}");
}

#[test]
fn the_bundled_ids_are_the_ones_of_the_embedded_list() {
    let ids = BundledGadgets::embedded().gadgets;
    assert!(
        ids.iter().any(|id| id == "app-torchsnap-calculator"),
        "{ids:?}"
    );
    assert!(
        !ids.iter().any(|id| id == "app-torchsnap-hello-world"),
        "{ids:?}"
    );
}

/// The list is read into gadget ids, so an id that breaks the id rule
/// refuses the whole list instead of reserving a name no gadget can take.
#[test]
fn a_bundled_list_with_an_invalid_id_is_refused() {
    let refused = toml::from_str::<BundledGadgets>("gadgets = [\"calculator\", \"Not An Id\"]")
        .expect_err("an id with capitals and spaces");
    assert!(refused.to_string().contains("Not An Id"), "{refused}");
}

#[test]
fn the_native_gadgets_register_as_builtin() {
    let mut fixture = fixture();

    register_builtin_gadgets_on(
        &mut fixture.host,
        Some(GadgetPlatform::Macos),
        &fixture.context,
        NoApps,
        NoPanes,
        Arc::new(NoSystem),
        Arc::new(NoSystem),
    );

    let sources = fixture.host.gadget_sources();
    let mut ids: Vec<&str> = sources.keys().map(GadgetId::as_str).collect();
    ids.sort();
    assert_eq!(
        ids,
        [
            "app-torchsnap-builtin-commands",
            "app-torchsnap-clipboard-manager",
            "app-torchsnap-launcher",
            "app-torchsnap-system-commands",
            "app-torchsnap-system-preferences",
        ]
    );
    assert!(
        sources
            .values()
            .all(|kind| *kind == GadgetSourceKind::Builtin)
    );
}

/// Every gadget that ships with Torchsnap, native or bundled, carries
/// the new id of the rename, so the start moves its old state to it.
#[test]
fn the_gadgets_that_ship_carry_the_new_ids_of_the_rename() {
    use torchsnap_base::renamed_gadgets::RENAMED_GADGETS;

    let mut fixture = fixture();
    register_builtin_gadgets_on(
        &mut fixture.host,
        Some(GadgetPlatform::Macos),
        &fixture.context,
        NoApps,
        NoPanes,
        Arc::new(NoSystem),
        Arc::new(NoSystem),
    );
    let mut ids: Vec<GadgetId> = fixture.host.gadget_sources().keys().cloned().collect();
    ids.extend(bundled_gadget_ids());

    for id in ids {
        assert!(
            RENAMED_GADGETS.iter().any(|(_, new)| *new == id.as_str()),
            "{id} is no new id of the rename"
        );
    }
}

#[test]
fn clipboard_is_registered_on_macos_and_left_out_on_linux() {
    for (system, registered) in [
        (Some(GadgetPlatform::Macos), true),
        (Some(GadgetPlatform::Linux), false),
        (None, false),
    ] {
        let mut fixture = fixture();
        let (log, collector) = collecting_console();
        fixture.host.set_console(log);

        register_builtin_gadgets_on(
            &mut fixture.host,
            system,
            &fixture.context,
            NoApps,
            NoPanes,
            Arc::new(NoSystem),
            Arc::new(NoSystem),
        );

        let sources = fixture.host.gadget_sources();
        assert_eq!(
            sources.contains_key("app-torchsnap-clipboard-manager"),
            registered,
            "{system:?}"
        );
        assert!(
            sources.contains_key("app-torchsnap-builtin-commands"),
            "{system:?}"
        );
        assert!(fixture.host.load_failures().is_empty(), "{system:?}");
        let skipped: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|record| record.message.starts_with("Skipped the built-in gadget"))
            .collect();
        if registered {
            assert!(skipped.is_empty(), "{system:?}");
        } else {
            assert_eq!(skipped.len(), 1, "{system:?}");
            assert_eq!(skipped[0].level, torchsnap_base::console::Level::Info);
            assert_eq!(
                skipped[0].message,
                "Skipped the built-in gadget app-torchsnap-clipboard-manager: it runs on macOS only"
            );
        }
    }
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

    register_builtin_gadgets_on(
        &mut fixture.host,
        Some(GadgetPlatform::Macos),
        &context,
        NoApps,
        NoPanes,
        Arc::new(NoSystem),
        Arc::new(NoSystem),
    );

    let sources = fixture.host.gadget_sources();
    assert!(
        !sources.contains_key("app-torchsnap-clipboard-manager"),
        "the failing registration left no gadget behind"
    );
    assert!(
        sources.contains_key("app-torchsnap-builtin-commands"),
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
    let collector = torchsnap_base::console::Collector::new(true);
    fixture.host.set_console(collector.log());
    let services = Arc::new(RecordingHost::rooted_at(fixture.dir.path()));
    *services.directory_error.lock().expect("not poisoned") =
        Some("the profile directory is unknown".into());
    let context = ProvisioningContext {
        services,
        ..fixture.context
    };

    register_builtin_gadgets_on(
        &mut fixture.host,
        Some(GadgetPlatform::Macos),
        &context,
        NoApps,
        NoPanes,
        Arc::new(NoSystem),
        Arc::new(NoSystem),
    );

    let records: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.load")
        .collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Error);
    assert_eq!(
        records[0].fields,
        [(
            "source".to_owned(),
            torchsnap_base::console::Value::Text("Builtin".to_owned())
        )]
    );
    let message = &records[0].message;
    assert!(
        message.starts_with(
            "Could not register the built-in gadget app-torchsnap-clipboard-manager: "
        ),
        "{message}"
    );
    assert!(
        message.contains("provision the capabilities of `app-torchsnap-clipboard-manager`: "),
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

    register_builtin_gadgets_on(
        &mut fixture.host,
        Some(GadgetPlatform::Macos),
        &context,
        NoApps,
        NoPanes,
        Arc::new(NoSystem),
        Arc::new(NoSystem),
    );

    let failures = fixture.host.load_failures();
    let failure = failures
        .iter()
        .find(|failure| failure.name == "Clipboard")
        .expect("the clipboard failure is recorded");
    let chain = failure.error.to_string();
    assert!(
        chain.starts_with("provision the capabilities of `app-torchsnap-clipboard-manager`: "),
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
    let mut fixture = fixture();
    fixture.context.migration_limit = std::time::Duration::from_millis(200);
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
        format!(
            "[gadget]\nid = \"endless\"\nname = \"Endless\"\ndescription = \"d\"\n\
             version = \"0.0.0\"\nwasm = \"minimal_gadget.wasm\"\nicon = \"heroicons:beaker\"\n\
             api = \"{}\"\n\
             [storage.sql]\nmigrations = [\"migrations/001_endless.sql\"]\n",
            torchsnap_gadget_manifest::api::GADGET_PACKAGE_API.track()
        ),
    )
    .expect("write the manifest");

    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
    )
    .expect("scan succeeds");

    let ids = fixture.host.bundled_dev_ids();
    assert!(
        ids.iter().any(|id| id == "app-torchsnap-calculator"),
        "{ids:?}"
    );
}

// ---- platforms ------------------------------------------

/// Installs the minimal gadget in the User root as `folder`, with
/// `platforms` added to its `[gadget]` table.
fn install_minimal_for(root: &Path, folder: &str, platforms: &str) {
    install_minimal(root, folder);
    let manifest = root.join("gadgets").join(folder).join("manifest.toml");
    let text = std::fs::read_to_string(&manifest).expect("read manifest");
    std::fs::write(
        &manifest,
        text.replace("api = ", &format!("platforms = {platforms}\napi = ")),
    )
    .expect("write manifest");
}

/// Scans `<dir>/resources` (System) and `<dir>` (User) as if the app ran
/// on `system`, with `minimal-gadget` listed as a bundled id.
fn load_on(
    fixture: &mut Fixture,
    system: Option<GadgetPlatform>,
    console: &torchsnap_base::console::Log,
) {
    let resources = fixture.dir.path().join("resources");
    let registry = new_registry();
    let mut ctx = GadgetLoadContext::new(
        BundledGadgets {
            gadgets: vec![gid("minimal-gadget")],
            ..BundledGadgets::embedded()
        },
        torchsnap_gadget_runtime::runtime::WasmRuntime::new(
            torchsnap_gadget_runtime::runtime::Compiler::InProcess,
        )
        .expect("the runtime builds"),
        &mut fixture.host,
        console,
        &registry,
        fixture.dir.path(),
        &fixture.context,
    );
    ctx.system = system;
    load_wasm_gadgets_with(ctx, Some(&resources)).expect("scan succeeds");
}

#[test]
fn a_gadget_that_does_not_run_here_is_skipped_with_an_info_record_and_no_failure() {
    let mut fixture = fixture();
    install_minimal_for(
        &fixture.dir.path().join("resources"),
        "minimal-gadget",
        r#"["macos"]"#,
    );
    let (log, collector) = collecting_console();

    load_on(&mut fixture, Some(GadgetPlatform::Linux), &log);

    assert_eq!(fixture.host.gadget_sources().get("minimal-gadget"), None);
    assert!(fixture.host.load_failures().is_empty());
    let skipped: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.message.starts_with("Skipped minimal-gadget"))
        .collect();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].level, torchsnap_base::console::Level::Info);
    assert_eq!(
        skipped[0].message,
        "Skipped minimal-gadget 0.0.0: it runs on macOS only"
    );
}

#[test]
fn a_gadget_that_runs_here_loads() {
    let mut fixture = fixture();
    install_minimal_for(
        &fixture.dir.path().join("resources"),
        "minimal-gadget",
        r#"["macos", "linux"]"#,
    );

    load_on(&mut fixture, Some(GadgetPlatform::Linux), &quiet_console());

    assert_eq!(
        fixture.host.gadget_sources().get("minimal-gadget"),
        Some(&GadgetSourceKind::System)
    );
}

#[test]
fn a_gadget_that_does_not_run_here_keeps_its_id_reserved_for_a_user_copy() {
    let mut fixture = fixture();
    install_minimal_for(
        &fixture.dir.path().join("resources"),
        "minimal-gadget",
        r#"["macos"]"#,
    );
    install_minimal(fixture.dir.path(), "minimal-gadget-copy");

    load_on(&mut fixture, Some(GadgetPlatform::Linux), &quiet_console());

    assert_eq!(fixture.host.gadget_sources().get("minimal-gadget"), None);
    assert!(failure_at(&fixture, "minimal-gadget").is_none());
    let refused = failure_at(&fixture, "minimal-gadget-copy").expect("the user copy is refused");
    assert!(
        refused.reason().contains("reserved"),
        "{}",
        refused.reason()
    );
}

#[test]
fn a_gadget_in_the_user_root_is_registered_and_its_source_kept() {
    let mut fixture = fixture();
    install_minimal(fixture.dir.path(), "minimal-gadget");
    let registry = new_registry();

    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &registry,
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../torchsnap-gadget-runtime/tests/fixtures/under-bundled-gadget");
    for file in ["manifest.toml", "under_bundled_gadget.wasm"] {
        std::fs::copy(source.join(file), target.join(file)).expect("copy fixture file");
    }
    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
    )
    .expect("scan succeeds");
    fixture.context.store.set(
        "enabled.under-bundled-gadget",
        serde_json::Value::Bool(true),
    );

    fixture
        .host
        .retry_enable(&gid("under-bundled-gadget"))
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

/// The loader compiles with the compiler it is given: one without a
/// helper fails the gadget's start with the text that asks for a
/// reinstall.
#[test]
fn the_loader_compiles_with_the_compiler_it_is_given() {
    let mut fixture = fixture();
    install_minimal(fixture.dir.path(), "minimal-gadget");
    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::Helper(None),
    )
    .expect("scan succeeds");
    fixture
        .context
        .store
        .set("enabled.minimal-gadget", serde_json::Value::Bool(true));

    fixture
        .host
        .retry_enable(&gid("minimal-gadget"))
        .expect("the switch is on");

    let failures = fixture.host.enable_failures();
    let failure = failures
        .get("minimal-gadget")
        .expect("the gadget failed to start");
    assert!(failure.ends_with("please reinstall."), "{failure}");
}

/// The loader hands the bridge the gadget's compile cache in the app
/// cache directory, so the compiled file of an enabled gadget lands where
/// the app keeps it and the gadget's home holds no regenerable files.
#[test]
fn an_enabled_gadget_keeps_its_compiled_file_in_the_app_cache_directory() {
    let mut fixture = fixture();
    install_minimal(fixture.dir.path(), "minimal-gadget");
    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
    )
    .expect("scan succeeds");
    fixture
        .context
        .store
        .set("enabled.minimal-gadget", serde_json::Value::Bool(true));

    fixture
        .host
        .retry_enable(&gid("minimal-gadget"))
        .expect("the switch is on");

    let cache = torchsnap_base::app_dirs::compile_cache_dir(
        &fixture
            .context
            .services
            .app_cache_dir()
            .expect("the test host has a cache directory"),
        &gid("minimal-gadget"),
    );
    let compiled: Vec<_> = std::fs::read_dir(&cache)
        .unwrap_or_else(|error| panic!("{}: {error}", cache.display()))
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(compiled.len(), 1, "{compiled:?}");
    assert!(
        compiled[0].to_string_lossy().ends_with(".cwasm"),
        "{compiled:?}"
    );
    assert!(
        !fixture
            .dir
            .path()
            .join("gadget-home/minimal-gadget/compile-cache")
            .exists()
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
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        Some(&resources),
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
    )
    .expect("scan succeeds");

    assert_eq!(
        fixture.host.gadget_sources().get("minimal-gadget"),
        Some(&GadgetSourceKind::System)
    );
}

// ---- reserved bundled ids -------------------------------

/// Loads from `<dir>/resources` (System) and `<dir>` (User) with
/// `minimal-gadget` listed as a bundled id.
fn load_with_minimal_gadget_bundled(
    fixture: &mut Fixture,
    console: &torchsnap_base::console::Log,
) -> anyhow::Result<usize> {
    let resources = fixture.dir.path().join("resources");
    let bundled = BundledGadgets {
        gadgets: vec![gid("minimal-gadget")],
        ..BundledGadgets::embedded()
    };
    let runtime = torchsnap_gadget_runtime::runtime::WasmRuntime::new(
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
    )
    .expect("the runtime builds");
    let registry = new_registry();
    load_wasm_gadgets_with(
        GadgetLoadContext::new(
            bundled,
            runtime,
            &mut fixture.host,
            console,
            &registry,
            fixture.dir.path(),
            &fixture.context,
        ),
        Some(&resources),
    )
}

/// The failure the host recorded for the gadget at `gadgets/<folder>`.
fn failure_at(fixture: &Fixture, folder: &str) -> Option<crate::LoadFailure> {
    let suffix = format!("gadgets/{folder}");
    fixture
        .host
        .load_failures()
        .iter()
        .find(|failure| {
            failure
                .path
                .as_deref()
                .is_some_and(|path| path.ends_with(&suffix))
        })
        .cloned()
}

#[test]
fn a_bundled_copy_that_fails_to_load_keeps_its_id_from_a_user_copy() {
    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    install_minimal(&resources, "minimal-gadget");
    // The manifest asks for SQL storage but names a migration that the
    // folder lacks, so the host cannot build the gadget's caps. A broken
    // wasm file would not do: it compiles when the gadget is enabled.
    let manifest = resources.join("gadgets/minimal-gadget/manifest.toml");
    let mut text = std::fs::read_to_string(&manifest).expect("read manifest");
    text.push_str("\n[storage.sql]\nmigrations = [\"absent.sql\"]\n");
    std::fs::write(&manifest, text).expect("write manifest");
    install_minimal(fixture.dir.path(), "minimal-gadget-copy");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert_eq!(fixture.host.gadget_sources().get("minimal-gadget"), None);
    assert!(failure_at(&fixture, "minimal-gadget").is_some());
    let refused = failure_at(&fixture, "minimal-gadget-copy").expect("the user copy is refused");
    assert!(
        refused.reason().contains("reserved"),
        "{}",
        refused.reason()
    );
}

#[test]
fn a_bundled_copy_that_cannot_be_opened_keeps_its_id_from_a_user_copy() {
    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    let broken = resources.join("gadgets/minimal-gadget");
    std::fs::create_dir_all(&broken).expect("create broken dir");
    std::fs::write(broken.join("manifest.toml"), "this is not a manifest").expect("write manifest");
    install_minimal(fixture.dir.path(), "minimal-gadget-copy");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert_eq!(fixture.host.gadget_sources().get("minimal-gadget"), None);
    assert!(failure_at(&fixture, "minimal-gadget").is_some());
    assert!(failure_at(&fixture, "minimal-gadget-copy").is_some());
}

#[test]
fn a_bundled_copy_with_a_refused_name_keeps_its_id_from_a_user_copy() {
    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    install_minimal(&resources, "minimal-gadget");
    let manifest = resources.join("gadgets/minimal-gadget/manifest.toml");
    let text = std::fs::read_to_string(&manifest).expect("read manifest");
    std::fs::write(&manifest, text.replace("Minimal Test Gadget", "Torchsnap"))
        .expect("write manifest");
    install_minimal(fixture.dir.path(), "minimal-gadget-copy");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert_eq!(fixture.host.gadget_sources().get("minimal-gadget"), None);
    assert!(failure_at(&fixture, "minimal-gadget").is_some());
    assert!(failure_at(&fixture, "minimal-gadget-copy").is_some());
}

#[test]
fn a_user_copy_of_a_bundled_id_does_not_load_when_the_bundled_copy_is_missing() {
    let mut fixture = fixture();
    install_minimal(fixture.dir.path(), "minimal-gadget-copy");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert_eq!(fixture.host.gadget_sources().get("minimal-gadget"), None);
    let refused = failure_at(&fixture, "minimal-gadget-copy").expect("the user copy is refused");
    assert!(
        refused.reason().contains("reserved"),
        "{}",
        refused.reason()
    );
}

#[test]
fn a_user_copy_of_a_bundled_id_is_recorded_as_refused_beside_the_loaded_bundled_copy() {
    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    install_minimal(&resources, "minimal-gadget");
    install_minimal(fixture.dir.path(), "minimal-gadget-copy");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert_eq!(
        fixture.host.gadget_sources().get("minimal-gadget"),
        Some(&GadgetSourceKind::System)
    );
    assert!(failure_at(&fixture, "minimal-gadget").is_none());
    assert!(failure_at(&fixture, "minimal-gadget-copy").is_some());
}

// ---- reserved bundled names -----------------------------

/// Installs the minimal gadget in the User root as `folder` under the
/// id `own_id`, keeping the display name the fixture carries.
fn install_user_gadget_under_id(fixture: &Fixture, folder: &str, own_id: &str) {
    install_minimal(fixture.dir.path(), folder);
    let manifest = fixture
        .dir
        .path()
        .join("gadgets")
        .join(folder)
        .join("manifest.toml");
    let text = std::fs::read_to_string(&manifest).expect("read manifest");
    std::fs::write(
        &manifest,
        text.replace("id = \"minimal-gadget\"", &format!("id = \"{own_id}\"")),
    )
    .expect("write manifest");
}

/// Makes the bundled copy of `minimal-gadget` fail while the host builds
/// its caps: the manifest names a migration that the folder lacks.
fn break_bundled_minimal_gadget(resources: &Path) {
    let manifest = resources.join("gadgets/minimal-gadget/manifest.toml");
    let mut text = std::fs::read_to_string(&manifest).expect("read manifest");
    text.push_str("\n[storage.sql]\nmigrations = [\"absent.sql\"]\n");
    std::fs::write(&manifest, text).expect("write manifest");
}

#[test]
fn a_bundled_copy_that_fails_to_load_keeps_its_name_from_a_user_gadget() {
    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    install_minimal(&resources, "minimal-gadget");
    break_bundled_minimal_gadget(&resources);
    install_user_gadget_under_id(&fixture, "lookalike", "lookalike");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert!(failure_at(&fixture, "minimal-gadget").is_some());
    assert_eq!(fixture.host.gadget_sources().get("lookalike"), None);
    let refused = failure_at(&fixture, "lookalike").expect("the user gadget is refused");
    assert_eq!(refused.name, "Minimal Test Gadget");
    assert!(
        refused.reason().contains("the name looks like"),
        "{}",
        refused.reason()
    );
    assert!(
        refused.reason().contains("Minimal Test Gadget"),
        "{}",
        refused.reason()
    );
}

/// The start moves what a profile keeps under an old id to the new id,
/// so a user gadget under an old id would hand its state to Torchsnap's
/// gadget.
#[test]
fn a_user_gadget_under_the_old_id_of_a_renamed_gadget_is_refused() {
    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    install_minimal(&resources, "minimal-gadget");
    install_user_gadget_under_id(&fixture, "hello-world", "hello-world");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert_eq!(fixture.host.gadget_sources().get("hello-world"), None);
    let refused = failure_at(&fixture, "hello-world").expect("the user gadget is refused");
    assert!(
        refused.reason().contains("app-torchsnap-hello-world"),
        "{}",
        refused.reason()
    );
}

#[test]
fn the_host_keeps_the_names_reserved_for_bundled_gadgets_loaded_or_not() {
    use torchsnap_gadget_services::host_api::gadget_name::ProtectedName;

    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    install_minimal(&resources, "minimal-gadget");
    break_bundled_minimal_gadget(&resources);
    install_user_gadget_under_id(&fixture, "lookalike", "lookalike");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert_eq!(
        fixture.host.bundled_names(),
        [ProtectedName::new(
            Some(&gid("minimal-gadget")),
            "Minimal Test Gadget"
        )]
    );
}

#[test]
fn a_bundled_copy_that_loads_keeps_its_name_from_a_user_gadget() {
    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    install_minimal(&resources, "minimal-gadget");
    install_user_gadget_under_id(&fixture, "lookalike", "lookalike");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert_eq!(
        fixture.host.gadget_sources().get("minimal-gadget"),
        Some(&GadgetSourceKind::System)
    );
    assert!(failure_at(&fixture, "minimal-gadget").is_none());
    let refused = failure_at(&fixture, "lookalike").expect("the user gadget is refused");
    assert!(
        refused.reason().contains("the name looks like"),
        "{}",
        refused.reason()
    );
}

#[test]
fn a_bundled_copy_that_fails_to_load_still_passes_its_own_name_check() {
    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    install_minimal(&resources, "minimal-gadget");
    break_bundled_minimal_gadget(&resources);

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    let failure = failure_at(&fixture, "minimal-gadget").expect("the bundled copy fails");
    assert!(
        !failure.reason().contains("the name looks like"),
        "{}",
        failure.reason()
    );
}

#[test]
fn a_user_gadget_with_another_name_loads_beside_a_failed_bundled_copy() {
    let mut fixture = fixture();
    let resources = fixture.dir.path().join("resources");
    install_minimal(&resources, "minimal-gadget");
    break_bundled_minimal_gadget(&resources);
    install_user_gadget_under_id(&fixture, "other", "other");
    let manifest = fixture.dir.path().join("gadgets/other/manifest.toml");
    let text = std::fs::read_to_string(&manifest).expect("read manifest");
    std::fs::write(
        &manifest,
        text.replace("Minimal Test Gadget", "Weather & Time"),
    )
    .expect("write manifest");

    load_with_minimal_gadget_bundled(&mut fixture, &quiet_console()).expect("scan succeeds");

    assert_eq!(
        fixture.host.gadget_sources().get("other"),
        Some(&GadgetSourceKind::User)
    );
    assert!(failure_at(&fixture, "other").is_none());
}

#[test]
fn the_listed_ids_are_the_ones_the_loader_reserves() {
    assert_eq!(bundled_gadget_ids(), BundledGadgets::embedded().gadgets);
}

#[test]
fn a_broken_gadget_does_not_stop_the_others() {
    let mut fixture = fixture();
    install_minimal(fixture.dir.path(), "minimal-gadget");
    let broken = fixture.dir.path().join("gadgets/broken");
    std::fs::create_dir_all(&broken).expect("create broken dir");
    std::fs::write(broken.join("manifest.toml"), "this is not a manifest").expect("write manifest");

    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
    std::fs::write(broken.join("manifest.toml"), "this is not a manifest").expect("write manifest");

    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
    std::fs::write(broken.join("manifest.toml"), "this is not a manifest").expect("write manifest");

    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
    text.push_str("\n[storage.sql]\nmigrations = [\"absent.sql\"]\n");
    std::fs::write(&manifest, text).expect("write manifest");

    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
fn failure_of_minimal_gadget_named(name: &str) -> Option<crate::LoadFailure> {
    failure_of_minimal_gadget_replacing("Minimal Test Gadget", name)
}

/// Loads the minimal gadget with `from` in its manifest replaced by
/// `to`, and returns the first failure the host recorded.
fn failure_of_minimal_gadget_replacing(from: &str, to: &str) -> Option<crate::LoadFailure> {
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
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
fn failure_of_minimal_gadget_with(extra: &str) -> crate::LoadFailure {
    failure_of_minimal_gadget_extended(|_| extra.to_owned())
}

/// [`failure_of_minimal_gadget_with`], with the appended text made from
/// the fixture's root directory.
fn failure_of_minimal_gadget_extended(extra: impl FnOnce(&Path) -> String) -> crate::LoadFailure {
    let mut fixture = fixture();
    install_minimal(fixture.dir.path(), "minimal-gadget");
    let manifest = fixture
        .dir
        .path()
        .join("gadgets/minimal-gadget/manifest.toml");
    let mut text = std::fs::read_to_string(&manifest).expect("read manifest");
    text.push_str(&extra(fixture.dir.path()));
    std::fs::write(&manifest, text).expect("write manifest");

    load_wasm_gadgets(
        &mut fixture.host,
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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

/// The host's own directories come from its services, so a rule pointing
/// into the cache folder fails at load as one pointing into the data
/// folder does.
#[test]
fn a_command_rule_in_the_hosts_cache_folder_does_not_load() {
    let failure = failure_of_minimal_gadget_extended(|root| {
        format!(
            "\n[[permissions.command]]\nbinary = \"/bin/pwd\"\ncwd = \"{}\"\n",
            root.join("cache/app.torchsnap/icons").display()
        )
    });

    assert!(
        failure.reason().contains("Torchsnap's cache folder"),
        "{}",
        failure.reason()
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
        &quiet_console(),
        &new_registry(),
        fixture.dir.path(),
        Some(&resources),
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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

use torchsnap_base::console::{Level, Origin, Record, Value};

/// Everything the scan wrote, without the collector's start note.
fn written(collector: &torchsnap_base::console::Collector) -> Vec<Arc<Record>> {
    collector.records().into_iter().skip(1).collect()
}

#[test]
fn loading_a_gadget_writes_one_host_record_about_it_with_version_source_and_path() {
    let mut fixture = fixture();
    install_minimal(fixture.dir.path(), "minimal-gadget");
    let (log, collector) = collecting_console();

    load_wasm_gadgets(
        &mut fixture.host,
        &log,
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
    std::fs::write(broken.join("manifest.toml"), "this is not a manifest").expect("write manifest");
    let (log, collector) = collecting_console();

    load_wasm_gadgets(
        &mut fixture.host,
        &log,
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
    let (log, collector) = collecting_console();

    load_wasm_gadgets(
        &mut fixture.host,
        &log,
        &new_registry(),
        fixture.dir.path(),
        None,
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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
    let (log, collector) = collecting_console();

    load_wasm_gadgets(
        &mut fixture.host,
        &log,
        &new_registry(),
        fixture.dir.path(),
        Some(&resources),
        &fixture.context,
        torchsnap_gadget_runtime::runtime::Compiler::InProcess,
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

#[test]
fn the_protected_native_labels_are_the_labels_the_native_gadgets_report() {
    let reported = [
        torchsnap_builtin_gadgets::app_launcher::metadata().label,
        torchsnap_builtin_gadgets::clipboard::metadata().label,
        torchsnap_builtin_gadgets::system_preferences::metadata().label,
        torchsnap_builtin_gadgets::commands::LABEL,
        torchsnap_builtin_gadgets::system_commands::LABEL,
    ];
    assert_eq!(
        torchsnap_gadget_services::host_api::gadget_name::NATIVE_GADGET_LABELS,
        reported
    );
}
