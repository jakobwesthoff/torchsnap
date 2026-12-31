// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bundled gadgets (calculator, emoji-picker, bangs, open-url, awake,
//! dictionary, calendar, clipboard and commands) as built `.wasm`, loaded
//! through the host's bridge.
//! `bundled_gadget_pages.rs` only reads their manifests; these tests also
//! run the component. The settings tests ask what the settings page asks
//! (`Gadget::stats` and `Gadget::settings_action` with the item's name),
//! so a gadget that stops answering `stats` or
//! `clear-history` fails here and not on a user's settings page.
//! The search tests pin what each gadget answers to a search, so a change
//! to how an answer travels from the component shows as a changed row.
//!
//! The component comes from one of two places, in this order:
//!
//! 1. `target/bundled-gadgets/<id>.torchsnap`, staged by
//!    `just stage-bundled-gadgets`.
//! 2. `gadgets/target/wasm32-wasip2/release/<crate>.wasm`, left by
//!    `cargo build --release` in `gadgets/`, combined with the gadget's
//!    own manifest, migrations and assets.
//!
//! Neither is built by `cargo test`. With neither present a test prints a
//! skip note and passes, so a plain `cargo test` stays runnable on a
//! checkout that never built a gadget. `just test` builds and stages the
//! gadgets first and sets `TORCHSNAP_REQUIRE_GADGET_BUILDS=1`, which turns
//! the skip into a failure that names the gadget. The test of the
//! downloaded bang list skips without `bang.json` either way, since the
//! download needs the network.
//!
//! Capabilities are provisioned as the host does, with these doubles:
//! frecency on a store in the test's temporary directory, a filesystem
//! and an HTTP cap that permit nothing, an opener that goes nowhere, a
//! clipboard that writes into a file of the test's temporary directory
//! ([`clipboard_writes`]), a clipboard watch and app commands that reach a
//! recording host.
//! Every domain a test searches is seeded into the website metadata cache
//! first, so no test opens a network connection.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use torchsnap_gadget_manifest::permissions::OpenerPermissionsDef;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::search_order::SearchOrder;

use torchsnap_base::console::Collector;
use torchsnap_base::paths::ParseTimeResolver;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_base::settings::page::SettingsPage;
use torchsnap_base::settings::{
    Durability, FileSettingsStore, GadgetSettings, SettingsInit, SettingsStore,
};
use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_runtime::bridge::WasmGadgetBridge;
use torchsnap_gadget_runtime::runtime::WasmRuntime;
use torchsnap_gadget_services::caps::{
    AppCommandsCap, CapRequest, ClipboardCap, ClipboardWatchCap, CommandCap, CommandProfile,
    DarkModeCap, FilesystemCap, HttpCap, LaunchablesCap, OpenerCap, PathResolverCap,
    ProvisionedCaps, SqlStorageCap, SystemActionsCap, WebsiteMetadataCap,
};
use torchsnap_gadget_services::clipboard_watch::ClipboardWatchService;
use torchsnap_gadget_services::gadget_source::source::{
    ArchiveSource, DirectorySource, GadgetSource,
};
use torchsnap_gadget_services::host_api::clipboard::ClipContent;
use torchsnap_gadget_services::host_api::frecency::{FrecencyStore, GadgetFrecency};
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, SettingsActionReply};
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;
use torchsnap_gadget_services::host_api::host::{HostError, OpenLimit};
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_gadget_ui_host::{Caps, FromWire, Root};
use torchsnap_ui_kit::Primitive;

// =========================================================
// Locating the built gadget
// =========================================================

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A gadget source for `id` and the directory that keeps its files alive,
/// or `None` when no build of it exists.
fn built_gadget(id: &str) -> Option<(Arc<dyn GadgetSource + Send + Sync>, tempfile::TempDir)> {
    let keep_alive = tempfile::tempdir().expect("a temporary directory is created");

    let staged = repository_root()
        .join("target/bundled-gadgets")
        .join(format!("{id}.torchsnap"));
    if staged.is_file() {
        let source = ArchiveSource::open(&staged).expect("the staged archive opens");
        // An archive staged for another gadget API would only fail when the
        // gadget starts, as a test that waits until it times out.
        if let Err(mismatch) = source.manifest().check_gadget_api() {
            panic!("the staged {id} is stale, {mismatch}. Run `just stage-bundled-gadgets`");
        }
        return Some((Arc::new(source), keep_alive));
    }

    let gadget_dir = repository_root().join("gadgets").join(id);
    let manifest = std::fs::read_to_string(gadget_dir.join("manifest.toml"))
        .expect("the gadget manifest reads");
    let wasm_name = Manifest::parse(&manifest)
        .expect("the gadget manifest parses")
        .gadget
        .wasm;
    // Cargo names the artifact after the crate, and the manifest names
    // the file the same way, so the file name finds the build output.
    let built = repository_root()
        .join("gadgets/target/wasm32-wasip2/release")
        .join(&wasm_name);
    if !built.is_file() {
        return None;
    }

    let root = keep_alive.path();
    std::fs::write(root.join("manifest.toml"), manifest).expect("the manifest copies");
    std::fs::copy(&built, root.join(&wasm_name)).expect("the component copies");
    // The staged archive carries both directories when the gadget has
    // them: a gadget without a database has no migrations, and one that
    // reads no bundled file has no assets.
    for directory in ["migrations", "assets"] {
        if gadget_dir.join(directory).is_dir() {
            copy_dir(&gadget_dir.join(directory), &root.join(directory));
        }
    }
    let source = DirectorySource::open(root).expect("the copied gadget opens");
    Some((Arc::new(source), keep_alive))
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir(to).expect("a directory is created");
    for entry in std::fs::read_dir(from).expect("a gadget directory reads") {
        let entry = entry.expect("a directory entry reads");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("a gadget file copies");
        }
    }
}

/// Whether a gadget without a build fails its tests instead of skipping
/// them, which `just test` asks for after building the gadgets.
fn builds_required() -> bool {
    std::env::var("TORCHSNAP_REQUIRE_GADGET_BUILDS").as_deref() == Ok("1")
}

/// Fails the test for `id`, which has no build, when builds are
/// `required`, and otherwise prints the note that it skips.
fn skip_unbuilt(id: &str, required: bool) {
    let build = "Run `just stage-bundled-gadgets` or `cargo build --release` in gadgets/";
    assert!(
        !required,
        "{id} has no build: neither target/bundled-gadgets/{id}.torchsnap nor its component \
         in gadgets/target/wasm32-wasip2/release/ exists. {build}."
    );
    eprintln!("skipping {id}: no build found. {build} to run this test.");
}

#[test]
#[should_panic(
    expected = "calculator has no build: neither target/bundled-gadgets/app-torchsnap-calculator.torchsnap"
)]
fn a_gadget_without_a_build_fails_when_builds_are_required() {
    skip_unbuilt("app-torchsnap-calculator", true);
}

#[test]
fn a_gadget_without_a_build_skips_when_builds_are_not_required() {
    skip_unbuilt("app-torchsnap-calculator", false);
}

/// Runs `body` with the enabled gadget `id`, or skips as [`skip_unbuilt`] says.
fn with_enabled_gadget(id: &str, body: impl FnOnce(&WasmGadgetBridge)) {
    with_enabled_gadget_in(id, |bridge, _data| body(bridge));
}

/// Like [`with_enabled_gadget`], and `body` also gets the data directory
/// the gadget's database lives under.
fn with_enabled_gadget_in(id: &str, body: impl FnOnce(&WasmGadgetBridge, &Path)) {
    let Some((source, _keep_alive)) = built_gadget(id) else {
        skip_unbuilt(id, builds_required());
        return;
    };
    if id == "app-torchsnap-bangs" {
        with_enabled_source(Arc::new(ShortBangList(source)), body);
    } else {
        with_enabled_source(source, body);
    }
}

/// Bangs with a bundled list of one bang. The gadget imports its list into
/// the empty database of each test, and the downloaded one, about 13 000
/// bangs, takes 4 MB of writes. Only
/// [`bangs_answers_from_the_bundled_bang_list`] is about that list.
struct ShortBangList(Arc<dyn GadgetSource + Send + Sync>);

impl GadgetSource for ShortBangList {
    fn manifest(&self) -> &Manifest {
        self.0.manifest()
    }

    fn read_file(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        if path == "assets/bang.json" {
            let list = r#"[{"t": "short", "s": "Short List", "u": "https://short.example/?q={{{s}}}", "d": "short.example"}]"#;
            return Ok(list.into());
        }
        self.0.read_file(path)
    }

    fn file_exists(&self, path: &str) -> anyhow::Result<bool> {
        self.0.file_exists(path)
    }

    fn root_path(&self) -> &Path {
        self.0.root_path()
    }
}

/// Runs `body` with the gadget `source` holds, enabled on an empty data
/// directory.
fn with_enabled_source(
    source: Arc<dyn GadgetSource + Send + Sync>,
    body: impl FnOnce(&WasmGadgetBridge, &Path),
) {
    let id = source.manifest().gadget.id.clone();
    // The website metadata service starts its worker on the host runtime.
    let _runtime = torchsnap_base::runtime::handle().enter();
    let data = tempfile::tempdir().expect("a data directory is created");
    let (bridge, crashes) = enabled_bridge(source, data.path());
    body(&bridge, data.path());
    // A crashed gadget answers every later search with `None`, the same
    // answer a silent one gives, so a crash fails the test on its own.
    let crashes = crashes
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(crashes.is_empty(), "{id} crashed: {crashes:?}");
    drop(crashes);
    Gadget::disable(&bridge);
}

// =========================================================
// Bridge construction
// =========================================================

type RefusingBackend = Box<dyn Fn(&str, &OpenLimit) -> Result<(), HostError> + Send + Sync>;

/// Provisions what the manifest asks for the way the host does, except
/// that the clipboard and the opener go nowhere and HTTP permits no
/// origin. Bangs downloads its list from DuckDuckGo when it enables on an
/// empty store; the refused request fails at once, so no test goes to
/// the network and no download replaces the rows a test put into bangs'
/// table.
fn provision(
    source: &Arc<dyn GadgetSource + Send + Sync>,
    data: &Path,
    store: &Arc<dyn SettingsStore>,
) -> Arc<ProvisionedCaps> {
    let manifest = source.manifest();
    let id = manifest.gadget.id.as_str();
    let mut caps = ProvisionedCaps::default();
    let requests = WasmGadgetBridge::cap_requests_from_manifest(manifest, source.as_ref())
        .expect("the manifest's capability requests resolve");
    for request in requests {
        match request {
            CapRequest::SqlStorage { config } => {
                let db = data
                    .join("gadget-home")
                    .join(id)
                    .join("sql")
                    .join("storage.sqlite3");
                caps.sql_storage = Some(Arc::new(SqlStorageCap::new(
                    db,
                    config.migrations,
                    std::time::Duration::from_secs(10),
                )));
            }
            CapRequest::Clipboard => {
                let log = data.join(CLIPBOARD_WRITES);
                caps.clipboard = Some(Arc::new(ClipboardCap::new(Box::new(
                    move |contents, _marks| {
                        use std::io::Write;
                        let mut file = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&log)
                            .expect("the clipboard log opens");
                        for content in contents {
                            match content {
                                ClipContent::Text(text) => writeln!(file, "{text}"),
                                other => writeln!(file, "{other:?}"),
                            }
                            .expect("the clipboard log writes");
                        }
                        Ok(())
                    },
                ))));
            }
            CapRequest::ClipboardWatch => {
                let service = ClipboardWatchService::new(Arc::new(RecordingHost::default()));
                caps.clipboard_watch = Some(Arc::new(ClipboardWatchCap::new(service, gid(id))));
            }
            CapRequest::Http { .. } => {
                caps.http = Some(Arc::new(HttpCap::new(Vec::new())));
            }
            CapRequest::Opener { permissions } => {
                let refuse = || -> RefusingBackend {
                    Box::new(|_, _| Err(HostError::OpenUrl("no opener in this test".into())))
                };
                caps.opener = Some(Arc::new(OpenerCap::from_closures(
                    OpenerPermissionsDef {
                        schemes: permissions.schemes,
                        open_path: permissions.open_path,
                        reveal_path: permissions.reveal_path,
                    },
                    refuse(),
                    refuse(),
                    refuse(),
                )));
            }
            CapRequest::WebsiteMetadata => {
                let notifier = SettingsNotifier::new();
                let service = WebsiteMetadataService::new(data.join("metadata"), &notifier, 30)
                    .expect("the metadata service starts");
                caps.website_metadata = Some(Arc::new(WebsiteMetadataCap::new(Arc::new(service))));
            }
            CapRequest::Settings => {
                caps.settings = Some(Arc::new(GadgetSettings::new(Arc::clone(store), &gid(id))));
            }
            CapRequest::Frecency => {
                let frecency = FrecencyStore::open(data, &SettingsNotifier::new(), store.as_ref())
                    .expect("the frecency store opens");
                caps.frecency = Some(Arc::new(GadgetFrecency::new(Arc::new(frecency), &gid(id))));
            }
            // Awake probes a fixed absolute path on the real disk, so the
            // manifest's pattern would let the test machine's
            // `/Applications` decide the answer, and with Amphetamine
            // installed the probe would run the real `osascript` against
            // the running app. An allowlist without patterns matches no
            // path.
            CapRequest::Filesystem { .. } => {
                caps.filesystem = Some(Arc::new(
                    FilesystemCap::new(&[], &ParseTimeResolver, &[])
                        .expect("an empty allowlist compiles"),
                ));
            }
            // Zerotier names its authtoken path with it.
            CapRequest::PathResolver => {
                let paths = torchsnap_base::paths::GadgetPaths {
                    platform: Arc::new(torchsnap_base::paths::PlatformPaths {
                        home: data.join("home"),
                        xdg_config: data.join("xdg-config"),
                        xdg_data: data.join("xdg-data"),
                    }),
                    gadget_data: data.join("gadget-home").join(id),
                    gadget_archive: PathBuf::new(),
                };
                caps.path_resolver = Some(Arc::new(PathResolverCap::new(Arc::new(paths))));
            }
            // Awake imports `command`, which the gate refuses without a
            // cap. A cap without a rule refuses every command, so the test
            // never runs the real `osascript`.
            CapRequest::Command { .. } => {
                let paths = torchsnap_base::paths::GadgetPaths {
                    platform: Arc::new(torchsnap_base::paths::PlatformPaths {
                        home: data.join("home"),
                        xdg_config: data.join("xdg-config"),
                        xdg_data: data.join("xdg-data"),
                    }),
                    gadget_data: data.join("gadget-home").join(id),
                    gadget_archive: PathBuf::new(),
                };
                caps.command = Some(Arc::new(
                    CommandCap::new(
                        &[],
                        &paths,
                        &[torchsnap_base::app_dirs::OwnDir::Data(data.to_path_buf())],
                        CommandProfile::macos(std::env::temp_dir()),
                    )
                    .expect("a cap without rules compiles"),
                ));
            }
            CapRequest::AppCommands { permissions } => {
                caps.app_commands = Some(Arc::new(AppCommandsCap::new(
                    APP_COMMANDS_HOST.with(|host| Arc::clone(host) as _),
                    permissions,
                )));
            }
            CapRequest::DarkMode => {
                caps.dark_mode = Some(Arc::new(DarkModeCap::new(Arc::new(
                    RecordingHost::default(),
                ))));
            }
            CapRequest::Launchables { permissions } => {
                caps.launchables = Some(Arc::new(LaunchablesCap::new(
                    Arc::new(RecordingHost::default()),
                    permissions,
                )));
            }
            CapRequest::SystemActions { permissions } => {
                caps.system_actions = Some(Arc::new(SystemActionsCap::new(
                    Arc::new(RecordingHost::default()),
                    permissions,
                )));
            }
            // The other interfaces of the host package a bundled gadget
            // imports are not gated, so it enables without a cap for them.
            _ => {}
        }
    }
    Arc::new(caps)
}

thread_local! {
    /// The host the app commands of the test on this thread reach.
    static APP_COMMANDS_HOST: Arc<RecordingHost> = Arc::default();
}

/// The file under a test's data directory that the clipboard double
/// writes to, one line per write.
const CLIPBOARD_WRITES: &str = "clipboard-writes.txt";

/// The texts the gadget wrote to the clipboard double under `data`, in
/// order. The tests write texts without line breaks.
fn clipboard_writes(data: &Path) -> Vec<String> {
    std::fs::read_to_string(data.join(CLIPBOARD_WRITES))
        .map(|log| log.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The compile cache of the gadget `source` holds, shared by every test
/// that builds a bridge over this content and compiled before the first of
/// them gets it, instead of a compiled file in every test's data directory.
fn shared_compile_cache(source: &Arc<dyn GadgetSource + Send + Sync>) -> PathBuf {
    let wasm = source.read_wasm().unwrap_or_default();
    torchsnap_test_support::compile_cache::dir_for(&wasm, |dir| {
        let mut cached = torchsnap_gadget_runtime::runtime::CachedComponent::new(
            WasmRuntime::new(torchsnap_gadget_runtime::runtime::Compiler::InProcess)
                .expect("the runtime builds"),
            Collector::new(false).log(),
            Arc::clone(source),
            dir.to_path_buf(),
        );
        // A gadget that does not compile fails in the test that enables it.
        drop(cached.acquire());
    })
}

/// The causes a gadget's crash hook was called with.
type Crashes = Arc<Mutex<Vec<String>>>;

fn enabled_bridge(
    source: Arc<dyn GadgetSource + Send + Sync>,
    data: &Path,
) -> (WasmGadgetBridge, Crashes) {
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(data.join("settings.json"), Durability::Synced)
            .expect("settings open"),
    );
    let caps = provision(&source, data, &store);
    let manifest = source.manifest().clone();
    let id = manifest.gadget.id.as_str().to_owned();

    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        WasmRuntime::new(torchsnap_gadget_runtime::runtime::Compiler::InProcess)
            .expect("the runtime builds"),
        Collector::new(false).log(),
        source,
        data,
        compile_cache,
        caps,
    )
    .expect("the bridge builds from the real component");

    // `true` is the host's answer: the crashed gadget is turned off.
    let crashes = Crashes::default();
    let recorder = Arc::clone(&crashes);
    Gadget::set_crash_hook(
        &bridge,
        Arc::new(move |cause, _op| {
            recorder
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(cause);
            true
        }),
    );

    // The host writes a gadget's manifest defaults into the store before
    // it enables the gadget.
    let prefix = format!("gadgets.{id}.");
    Gadget::initialize_settings(&bridge, SettingsInit::from_store(&store, &prefix))
        .apply(&store, &prefix);
    Gadget::enable(&bridge).expect("the real component enables");
    (bridge, crashes)
}

// =========================================================
// Settings page calls
// =========================================================

fn ask_stats(bridge: &WasmGadgetBridge, item: &str) -> anyhow::Result<TreeJson> {
    Gadget::stats(bridge, item)
}

fn ask_action(bridge: &WasmGadgetBridge, item: &str) -> anyhow::Result<SettingsActionReply> {
    Gadget::settings_action(bridge, item, None)
}

/// The label and value of each row the `stats` item answers. The host
/// takes a stats tree as a display-only tree, and the facts in rows that
/// `StatsReply` sends show label, value, label, … as their texts.
fn stats_of(bridge: &WasmGadgetBridge) -> Vec<(String, String)> {
    let tree = ask_stats(bridge, "stats").expect("stats answers");
    let tree = Primitive::<String>::from_wire(&tree, Root::Stats, &Caps::HOST)
        .expect("the stats are a display-only tree");
    let texts = texts(&tree);
    let (labels, values) = texts.split_at(texts.len() / 2);
    labels.iter().cloned().zip(values.iter().cloned()).collect()
}

fn declared_page(id: &str) -> SettingsPage {
    let manifest = std::fs::read_to_string(
        repository_root()
            .join("gadgets")
            .join(id)
            .join("manifest.toml"),
    )
    .expect("the gadget manifest reads");
    Manifest::parse(&manifest)
        .expect("the gadget manifest parses")
        .settings_page
        .expect("the gadget declares a settings page")
}

fn section_titles(page: &SettingsPage) -> Vec<Option<&str>> {
    page.sections
        .iter()
        .map(|section| section.title.as_deref())
        .collect()
}

// =========================================================
// Calculator
// =========================================================

#[test]
fn the_calculator_component_carries_the_page_its_manifest_declares() {
    with_enabled_gadget("app-torchsnap-calculator", |bridge| {
        let page = Gadget::settings_page(bridge).expect("the bridge reports the page");
        assert_eq!(page, declared_page("app-torchsnap-calculator"));
        assert_eq!(
            section_titles(&page),
            [None, None, Some("Retention"), Some("Statistics"), None]
        );
    });
}

#[test]
fn the_calculator_counts_no_history_entries_on_a_fresh_database() {
    with_enabled_gadget("app-torchsnap-calculator", |bridge| {
        assert_eq!(
            stats_of(bridge),
            [("History entries".to_owned(), "0".to_owned())]
        );
    });
}

#[test]
fn clearing_an_empty_calculator_history_answers_what_the_page_reads_as_done() {
    with_enabled_gadget("app-torchsnap-calculator", |bridge| {
        let reply = ask_action(bridge, "clear-history").expect("the clear answers");
        assert_eq!(reply, SettingsActionReply::default());

        assert_eq!(
            stats_of(bridge),
            [("History entries".to_owned(), "0".to_owned())],
            "the history is still empty after the clear"
        );
    });
}

#[test]
fn the_calculator_answers_an_unknown_settings_action_with_an_error() {
    with_enabled_gadget("app-torchsnap-calculator", |bridge| {
        let reply = ask_action(bridge, "refresh").expect("the call itself works");
        assert_eq!(
            reply.message.as_deref(),
            Some("unknown settings action: refresh"),
            "the gadget reports the refusal as a message"
        );
    });
}

#[test]
fn the_calculator_answers_an_unknown_statistics_item_with_an_error() {
    with_enabled_gadget("app-torchsnap-calculator", |bridge| {
        let error = ask_stats(bridge, "settings_nope").expect_err("no such item");
        assert!(
            format!("{error:#}").contains("gadget has no statistics: settings_nope"),
            "{error:#}"
        );
    });
}

// =========================================================
// Bangs
// =========================================================

#[test]
fn the_bangs_component_carries_the_page_its_manifest_declares() {
    with_enabled_gadget("app-torchsnap-bangs", |bridge| {
        let page = Gadget::settings_page(bridge).expect("the bridge reports the page");
        assert_eq!(page, declared_page("app-torchsnap-bangs"));
        assert_eq!(section_titles(&page)[0], Some("Database"));
    });
}

// =========================================================
// Dictionary
// =========================================================

#[test]
fn the_dictionary_component_carries_the_page_its_manifest_declares() {
    with_enabled_gadget("app-torchsnap-dictionary", |bridge| {
        let page = Gadget::settings_page(bridge).expect("the bridge reports the page");
        assert_eq!(page, declared_page("app-torchsnap-dictionary"));
        assert_eq!(
            section_titles(&page),
            [Some("Dictionary data"), Some("About the data")]
        );
    });
}

#[test]
fn the_dictionary_opens_its_view_behind_dict_and_one_for_its_settings_page() {
    with_enabled_gadget("app-torchsnap-dictionary", |bridge| {
        let views = Gadget::views(bridge);
        let prefixes: Vec<Option<&str>> = views.iter().map(|view| view.prefix.as_deref()).collect();
        assert_eq!(prefixes, [Some("dict "), None]);
        assert!(Gadget::search_prefixes(bridge).is_empty());
    });
}

#[test]
fn the_dictionary_answers_no_search() {
    with_enabled_gadget("app-torchsnap-dictionary", |bridge| {
        assert!(
            Search::search(
                bridge,
                "haus",
                Some("dict "),
                SearchOrder::of_a_first_search()
            )
            .is_none()
        );
        assert!(Search::search(bridge, "haus", None, SearchOrder::of_a_first_search()).is_none());
    });
}

#[test]
fn the_dictionary_leaves_the_root_search_and_the_calculator_stays_in_it() {
    with_enabled_gadget("app-torchsnap-dictionary", |bridge| {
        assert!(!Gadget::answers_root_query(bridge));
    });
    with_enabled_gadget("app-torchsnap-calculator", |bridge| {
        assert!(Gadget::answers_root_query(bridge));
    });
}

// =========================================================
// Clipboard
// =========================================================

#[test]
fn the_clipboard_lists_its_history_in_the_catalog_and_answers_no_search() {
    with_enabled_gadget("app-torchsnap-clipboard-manager", |bridge| {
        let entries = Search::entries(bridge);
        let rows: Vec<(&str, &str)> = entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry.title.as_str()))
            .collect();
        assert_eq!(rows, [("clipboard-history", "Clipboard History")]);
        assert!(!Gadget::answers_root_query(bridge));
        assert!(
            Search::search(bridge, "clipboard", None, SearchOrder::of_a_first_search()).is_none()
        );
    });
}

// =========================================================
// Calendar
// =========================================================

#[test]
fn the_calendar_component_carries_the_page_its_manifest_declares() {
    with_enabled_gadget("app-torchsnap-calendar", |bridge| {
        let page = Gadget::settings_page(bridge).expect("the bridge reports the page");
        assert_eq!(page, declared_page("app-torchsnap-calendar"));
    });
}

#[test]
fn the_calendar_opens_its_view_behind_cal_and_answers_no_search() {
    with_enabled_gadget("app-torchsnap-calendar", |bridge| {
        let views = Gadget::views(bridge);
        let prefixes: Vec<Option<&str>> = views.iter().map(|view| view.prefix.as_deref()).collect();
        assert_eq!(prefixes, [Some("cal ")]);
        assert!(Gadget::search_prefixes(bridge).is_empty());
        assert!(!Gadget::answers_root_query(bridge));
        assert!(
            Search::search(
                bridge,
                "2027-02",
                Some("cal "),
                SearchOrder::of_a_first_search()
            )
            .is_none()
        );
    });
}

#[test]
fn the_bangs_stats_answer_in_rows_of_label_and_value() {
    with_enabled_gadget("app-torchsnap-bangs", |bridge| {
        let mut rows = stats_of(bridge);
        let (label, imported) = rows.pop().expect("the stats item answers rows");

        assert_eq!(label, "Imported");
        assert!(!imported.is_empty(), "the import date shows");
        // The figures of `ShortBangList`.
        let expected = [
            ("Total bangs", "1"),
            ("Unique services", "1"),
            ("Source", "Built-in fallback"),
        ];
        assert_eq!(
            rows,
            expected.map(|(label, value)| (label.to_owned(), value.to_owned()))
        );
    });
}

/// `refresh` downloads the list from DuckDuckGo, so it is only
/// checked to be declared, never run.
#[test]
fn the_bangs_page_declares_the_refresh_action_without_running_it() {
    use torchsnap_base::settings::page::Item;

    let page = declared_page("app-torchsnap-bangs");
    let declared = page
        .sections
        .iter()
        .flat_map(|section| section.items.iter())
        .any(|item| matches!(item, Item::Action { action, .. } if action == "refresh"));
    assert!(declared);
}

/// Each gadget's own tests send `rescan`, so these two checks tie the
/// button of the manifest to the action the code answers.
#[test]
fn the_launchable_pages_declare_the_rescan_action() {
    use torchsnap_base::settings::page::Item;

    for id in ["app-torchsnap-launcher", "app-torchsnap-system-preferences"] {
        let page = declared_page(id);
        let declared = page
            .sections
            .iter()
            .flat_map(|section| section.items.iter())
            .any(|item| matches!(item, Item::Action { action, .. } if action == "rescan"));
        assert!(declared, "{id}");
    }
}

// =========================================================
// Search answers
//
// What the bundled gadgets answer to a search, as rows. The text of a row
// includes its commands, which the host hands back unchanged when the user
// runs an action, so a change to how an answer travels (the WIT's search
// response) must not change any of them.
// =========================================================

use torchsnap_gadget_services::host_api::commands::types::{GadgetResponse, ScoredEntry};
use torchsnap_gadget_services::host_api::gadget_contract::Search;

/// The bundled gadgets whose search this file pins. A gadget added to
/// `gadgets/bundled.toml` fails the guard below until it gets pins here.
/// The dictionary and the calendar have a view and no search, so their pin
/// is that they answer none ([`the_dictionary_answers_no_search`],
/// [`the_calendar_opens_its_view_behind_cal_and_answers_no_search`]). The
/// commands gadget has a catalog and no search
/// ([`each_row_of_the_commands_gadget_runs_its_command`]), and so have the
/// system commands, System Settings and App Launcher gadgets, whose own
/// tests pin their rows. The clipboard gadget's catalog and its missing
/// search are pinned by
/// [`the_clipboard_lists_its_history_in_the_catalog_and_answers_no_search`].
const SEARCH_PINNED: &[&str] = &[
    "app-torchsnap-calculator",
    "app-torchsnap-emoji-picker",
    "app-torchsnap-bangs",
    "app-torchsnap-open-url",
    "app-torchsnap-awake",
    "app-torchsnap-dictionary",
    "app-torchsnap-calendar",
    "app-torchsnap-builtin-commands",
    "app-torchsnap-system-commands",
    "app-torchsnap-system-preferences",
    "app-torchsnap-launcher",
    "app-torchsnap-clipboard-manager",
];

/// `gadgets/bundled.toml`: the ids of the bundled gadgets and the search
/// prefixes the host reserves for each of them.
#[derive(serde::Deserialize)]
struct BundledList {
    gadgets: Vec<String>,
    #[serde(default)]
    prefixes: std::collections::BTreeMap<String, Vec<String>>,
}

fn bundled_list() -> BundledList {
    let text = std::fs::read_to_string(repository_root().join("gadgets/bundled.toml"))
        .expect("the bundled gadget list reads");
    toml::from_str(&text).expect("the bundled gadget list parses")
}

#[test]
fn every_bundled_gadget_has_a_search_pin() {
    let mut bundled = bundled_list().gadgets;
    bundled.sort();
    let mut pinned: Vec<String> = SEARCH_PINNED.iter().map(|id| (*id).to_owned()).collect();
    pinned.sort();
    assert_eq!(bundled, pinned);
}

/// The host reserves the prefixes of `bundled.toml` before any bundled
/// gadget runs, and routes by the ones a gadget describes once it runs.
/// The two must be the same, or a third-party gadget could take a prefix
/// under one a bundled gadget answers to.
#[test]
fn the_bundled_prefix_table_equals_what_every_bundled_gadget_describes() {
    let list = bundled_list();
    for id in &list.gadgets {
        with_enabled_gadget(id, |bridge| {
            if let Some(mismatch) = prefix_mismatch(&list, id, bridge) {
                panic!("{mismatch}");
            }
        });
    }
}

/// What is wrong with the table's entry for `id` against what `bridge`
/// describes: its search prefixes and its views' prefixes together.
fn prefix_mismatch(list: &BundledList, id: &str, bridge: &WasmGadgetBridge) -> Option<String> {
    let listed: std::collections::BTreeSet<String> = list
        .prefixes
        .get(id)
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let views = Gadget::views(bridge);
    let described: std::collections::BTreeSet<String> = Gadget::search_prefixes(bridge)
        .iter()
        .cloned()
        .chain(views.iter().filter_map(|view| view.prefix.clone()))
        .collect();
    (described != listed).then(|| {
        format!(
            "{id} describes the prefixes {described:?}, gadgets/bundled.toml lists {listed:?} for it"
        )
    })
}

/// The comparison counts view prefixes, over a fixture with a view `v `
/// beside its search prefix `vs `.
#[test]
fn the_prefix_comparison_counts_the_prefixes_of_views() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/views-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture).expect("the fixture opens"));
    let _runtime = torchsnap_base::runtime::handle().enter();
    let data = tempfile::tempdir().expect("a data directory is created");
    let (bridge, _crashes) = enabled_bridge(source, data.path());
    let table = |prefixes: &[&str]| BundledList {
        gadgets: vec!["views-gadget".into()],
        prefixes: [(
            "views-gadget".to_owned(),
            prefixes.iter().map(|prefix| (*prefix).to_owned()).collect(),
        )]
        .into(),
    };

    let lacking = prefix_mismatch(&table(&["vs "]), "views-gadget", &bridge);
    assert_eq!(
        lacking.as_deref(),
        Some(
            "views-gadget describes the prefixes {\"v \", \"vs \"}, gadgets/bundled.toml lists {\"vs \"} for it"
        )
    );
    assert_eq!(
        prefix_mismatch(&table(&["v ", "vs "]), "views-gadget", &bridge),
        None
    );
    Gadget::disable(&bridge);
}

fn row_text(entry: &ScoredEntry) -> String {
    format!(
        "{} | {} | {:?} | {:?} | {} | {:?} {:?} | {:?}",
        entry.id,
        entry.title,
        entry.subtitle,
        entry.icon,
        entry.score,
        entry.title_positions,
        entry.subtitle_positions,
        entry.actions
    )
}

/// The rows a gadget answered, or `None` when it sent no batch at all.
fn answered_rows(
    bridge: &WasmGadgetBridge,
    query: &str,
    prefix: Option<&str>,
) -> Option<Vec<String>> {
    answered_entries(bridge, query, prefix).map(|entries| entries.iter().map(row_text).collect())
}

/// Like [`answered_rows`], with the entries themselves.
fn answered_entries(
    bridge: &WasmGadgetBridge,
    query: &str,
    prefix: Option<&str>,
) -> Option<Vec<ScoredEntry>> {
    match Search::search(bridge, query, prefix, SearchOrder::of_a_first_search())? {
        GadgetResponse::Results(entries)
        | GadgetResponse::WithInline {
            results: Some(entries),
            ..
        } => Some(entries),
        GadgetResponse::WithInline { results: None, .. } => None,
    }
}

/// The first tree of a session of `gadget`'s view `view` opened on
/// `query`.
fn first_view_tree(
    bridge: &WasmGadgetBridge,
    view: &str,
    query: &str,
) -> std::sync::Arc<torchsnap_gadget_services::host_api::views::ViewTree> {
    use torchsnap_gadget_services::host_api::views::{OpenView, ViewMessage};
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    Gadget::view_sessions(bridge)
        .expect("a running gadget with views has sessions")
        .open(
            OpenView {
                surface: Default::default(),
                view: view.to_owned(),
                argument: None,
                query: query.to_owned(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("the view opens");
    match messages.blocking_recv() {
        Some(ViewMessage::Update {
            tree: Some(tree), ..
        }) => tree,
        other => panic!("the first message of {view} is no tree: {other:?}"),
    }
}

/// Every text of `tree` in tree order.
fn texts(tree: &Primitive<String>) -> Vec<String> {
    let mut found = Vec::new();
    tree.walk(&mut |node| {
        if let Primitive::Text(text) = node {
            found.push(text.text.as_str().to_owned());
        }
    });
    found
}

/// The rows of the list or the cells of the grid keyed `key` in `tree`,
/// one line each: the key, the label and the texts of its actionable, and
/// its actions by slot with their labels and commands.
fn collection_lines(tree: &Primitive<String>, key: &str) -> Vec<String> {
    let mut lines = Vec::new();
    tree.walk(&mut |node| {
        let members = match node {
            Primitive::VirtualList(list) if list.key == key => list.rows.built(),
            Primitive::VirtualGrid(grid) if grid.key == key => grid.cells.built(),
            _ => return,
        };
        lines.extend(members.iter().map(member_line));
    });
    lines
}

fn member_line(member: &Primitive<String>) -> String {
    let Primitive::Actionable(entry) = member else {
        panic!("a member of a collection is no actionable: {member:?}");
    };
    let actions: Vec<String> = entry
        .actions
        .iter()
        .map(|(slot, action)| format!("{slot:?} {:?} {}", action.label, action.command))
        .collect();
    format!(
        "{} | {} | {:?} | {}",
        entry.key,
        entry.label.as_str(),
        texts(&entry.child),
        actions.join(" / ")
    )
}

/// The title of the inline view a gadget offered, if any.
fn offered_inline(bridge: &WasmGadgetBridge, query: &str) -> Option<String> {
    match Search::search(bridge, query, None, SearchOrder::of_a_first_search())? {
        GadgetResponse::WithInline {
            inline: torchsnap_gadget_services::host_api::commands::types::InlineAnswer::Offer(offer),
            ..
        } => Some(offer.title),
        _ => None,
    }
}

#[test]
fn the_calculator_answers_no_search_behind_equals_and_its_view_takes_it() {
    with_enabled_gadget("app-torchsnap-calculator", |bridge| {
        assert_eq!(answered_rows(bridge, "", Some("=")), None);
        assert!(Gadget::search_prefixes(bridge).is_empty());
        let views: Vec<(String, Option<String>)> = Gadget::views(bridge)
            .iter()
            .map(|view| (view.name.clone(), view.prefix.clone()))
            .collect();
        assert_eq!(
            views,
            [
                ("calc".to_owned(), Some("=".to_owned())),
                ("entry".to_owned(), None)
            ]
        );
    });
}

#[test]
fn the_calculator_without_a_prefix_answers_an_inline_view_and_no_batch() {
    with_enabled_gadget("app-torchsnap-calculator", |bridge| {
        assert_eq!(answered_rows(bridge, "6*7", None), None);
        assert_eq!(offered_inline(bridge, "6*7").as_deref(), Some("42"));
        assert_eq!(offered_inline(bridge, "hello"), None);
    });
}

#[test]
fn the_calculator_view_lists_the_history_newest_first_with_its_actions() {
    with_enabled_gadget_in("app-torchsnap-calculator", |bridge, data| {
        let db = rusqlite::Connection::open(
            data.join("gadget-home/app-torchsnap-calculator/sql/storage.sqlite3"),
        )
        .expect("the gadget's database opens");
        for (id, expression, result, hash, at) in [
            (
                "01H0000000000000000000000A",
                "2+2",
                "4",
                "h1",
                "2024-01-01T00:00:01.000Z",
            ),
            (
                "01H0000000000000000000000B",
                "6*7",
                "42",
                "h2",
                "2024-01-01T00:00:02.000Z",
            ),
        ] {
            db.execute(
                "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
                 VALUES (?1, ?2, ?3, 'number', ?4, ?5)",
                (id, expression, result, at, hash),
            )
            .expect("a history row inserts");
        }
        drop(db);

        let tree = first_view_tree(bridge, "calc", "");
        assert_eq!(
            collection_lines(&tree.tree, "history"),
            vec![
                r#"01H0000000000000000000000B | 6*7 | ["6*7", "42"] | Primary Some("Copy to Clipboard") {"Copy":{"expression":"6*7","result":"42","kind":"Number"}} / Secondary Some("Show Details") {"ShowEntry":"01H0000000000000000000000B"} / Copy None {"Copy":{"expression":"6*7","result":"42","kind":"Number"}}"#.to_owned(),
                r#"01H0000000000000000000000A | 2+2 | ["2+2", "4"] | Primary Some("Copy to Clipboard") {"Copy":{"expression":"2+2","result":"4","kind":"Number"}} / Secondary Some("Show Details") {"ShowEntry":"01H0000000000000000000000A"} / Copy None {"Copy":{"expression":"2+2","result":"4","kind":"Number"}}"#.to_owned(),
            ]
        );
    });
}

// ---------------------------------------------------------
// Emoji picker
// ---------------------------------------------------------

/// Records a use of each `(item, age_ms)` for `gadget` in the host's
/// frecency store, as if the user had picked it `age_ms` ago. Distinct
/// ages keep the events apart: the store's key is gadget, item and
/// timestamp, so two uses in one millisecond would be one.
fn seed_frecency(data: &Path, gadget: &str, uses: &[(&str, i64)]) {
    let now_unix_ms = torchsnap_base::time::now_unix_ms();
    let db = rusqlite::Connection::open(data.join("frecency.sqlite3"))
        .expect("the frecency database opens");
    for (item, age_ms) in uses {
        db.execute(
            "INSERT INTO frecency_events (gadget_id, item_id, timestamp) VALUES (?1, ?2, ?3)",
            (gadget, item, now_unix_ms - age_ms),
        )
        .expect("a frecency event inserts");
    }
}

#[test]
fn the_emoji_picker_answers_no_search_behind_the_colon_and_its_view_takes_it() {
    with_enabled_gadget("app-torchsnap-emoji-picker", |bridge| {
        assert_eq!(answered_rows(bridge, "pizza", Some(":")), None);
        assert!(Gadget::search_prefixes(bridge).is_empty());
        let views: Vec<(String, Option<String>)> = Gadget::views(bridge)
            .iter()
            .map(|view| (view.name.clone(), view.prefix.clone()))
            .collect();
        assert_eq!(views, [("picker".to_owned(), Some(":".to_owned()))]);
    });
}

#[test]
fn the_emoji_picker_view_shows_pizza_first_in_a_grid() {
    with_enabled_gadget("app-torchsnap-emoji-picker", |bridge| {
        let tree = first_view_tree(bridge, "picker", "pizza");
        let mut grids = Vec::new();
        tree.tree.walk(&mut |node| {
            if let Primitive::VirtualGrid(grid) = node {
                grids.push((grid.key.clone(), grid.min_cell_width, grid.aspect));
            }
        });
        assert_eq!(grids, [("emoji".to_owned(), 64.0, 1.0)], "square cells");
        let cells = collection_lines(&tree.tree, "emoji");
        assert_eq!(
            cells[0],
            r#"🍕 | :pizza: | [] | Primary Some("Copy to Clipboard") {"Copy":"🍕"} / Copy None {"Copy":"🍕"}"#
        );
        // The caption under the grid names the selected cell, which is the
        // first while nothing is selected.
        assert_eq!(texts(&tree.tree), [":pizza:", "pizza"]);
    });
}

/// The host records a copy from the grid under `view:picker:<emoji>`
/// (`RECORD_FRECENCY`); a copy from the search rows the picker answered
/// before it had a view stands under the bare emoji. Both count.
#[test]
fn the_emoji_picker_view_lists_the_recent_emoji_in_frecency_order() {
    with_enabled_gadget_in("app-torchsnap-emoji-picker", |bridge, data| {
        // Every use is younger than four hours and weighs 100, so 🍕
        // scores 200 against 😀's 100.
        seed_frecency(
            data,
            "app-torchsnap-emoji-picker",
            &[
                ("view:picker:🍕", 1_000),
                ("view:picker:🍕", 2_000),
                ("😀", 3_000),
            ],
        );

        let tree = first_view_tree(bridge, "picker", "");
        let keys: Vec<String> = torchsnap_gadget_ui_host::index::index(&tree.tree)
            .actionables
            .iter()
            .filter(|actionable| actionable.item)
            .map(|actionable| actionable.key.to_owned())
            .collect();
        assert_eq!(keys, ["🍕", "😀"]);
    });
}

/// Enter runs the selected cell's primary action in the launcher; here
/// the session runs it as the launcher asks for it.
#[test]
fn the_primary_action_of_an_emoji_cell_copies_the_emoji_and_dismisses() {
    use torchsnap_gadget_services::host_api::commands::types::Effect;
    use torchsnap_gadget_services::host_api::gadget_contract::UserStamp;
    use torchsnap_gadget_services::host_api::views::{OpenView, ViewMessage};
    use torchsnap_ui_kit::Slot;

    with_enabled_gadget_in("app-torchsnap-emoji-picker", |bridge, data| {
        let sessions = Gadget::view_sessions(bridge).expect("the picker has sessions");
        let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
        let session = sessions
            .open(
                OpenView {
                    surface: Default::default(),
                    view: "picker".to_owned(),
                    argument: None,
                    query: "pizza".to_owned(),
                    stamp: None,
                    rebuild: false,
                    remembered: None,
                },
                sink,
            )
            .expect("the picker opens");
        let (version, path) = match messages.blocking_recv() {
            Some(ViewMessage::Update {
                version,
                tree: Some(tree),
                ..
            }) => {
                let index = torchsnap_gadget_ui_host::index::index(&tree.tree);
                let first = index
                    .actionables
                    .iter()
                    .find(|actionable| actionable.item)
                    .expect("a shown cell");
                assert_eq!(first.key, "🍕");
                (version, first.path.clone())
            }
            other => panic!("the picker's first message is no tree: {other:?}"),
        };

        let stamp = UserStamp {
            value: 1,
            user_event_at: std::time::Instant::now(),
        };
        let activated = sessions
            .activate(session, version, &path, Slot::Primary, stamp)
            .expect("the cell's primary action runs");
        assert_eq!(activated.item_key.as_deref(), Some("🍕"));

        match messages.blocking_recv() {
            Some(ViewMessage::Update { effects, .. }) => {
                assert!(matches!(effects[..], [Effect::Dismiss]), "{effects:?}")
            }
            other => panic!("the action's answer is no update: {other:?}"),
        }
        assert_eq!(clipboard_writes(data), ["🍕"]);
        sessions.close(session);
    });
}

// ---------------------------------------------------------
// Awake
// ---------------------------------------------------------

/// The path without a keep-awake backend: the filesystem cap permits
/// nothing, so awake never sees Amphetamine and stays silent. The status
/// row, with a backend, is pinned in `awake_with_a_backend` below.
#[test]
fn awake_enables_without_a_keep_awake_backend_and_says_so_when_asked_to_start() {
    use torchsnap_gadget_services::host_api::commands::types::Effect;

    with_enabled_gadget("app-torchsnap-awake", |bridge| {
        assert_eq!(answered_rows(bridge, "awake", None), None);

        // With a backend the same command would answer dismiss, cancel
        // and a run of the start script, so the one message tells the two
        // paths apart.
        let outcome = Search::execute(
            bridge,
            r#"{"Start":{"minutes":null,"display_sleep_allowed":false}}"#,
            None,
        )
        .expect("the start command runs");
        assert_eq!(
            outcome.effects,
            [Effect::ShowMessage(
                "keep-awake backend not available".to_owned()
            )]
        );
    });
}

// ---------------------------------------------------------
// Open URL
// ---------------------------------------------------------

/// Puts `domain` into the host's website metadata cache with no
/// favicon, fetched now. A gadget asking about a cached domain gets the
/// answer at once and starts no lookup, so no test fetches a website.
fn seed_site(data: &Path, domain: &str, title: Option<&str>, reachable: bool) {
    let db = rusqlite::Connection::open(data.join("metadata/metadata.sqlite3"))
        .expect("the metadata cache opens");
    db.execute(
        "INSERT OR REPLACE INTO website_metadata (domain, title, reachable) VALUES (?1, ?2, ?3)",
        (domain, title, reachable),
    )
    .expect("a cache row inserts");
}

#[test]
fn open_url_answers_a_known_site_with_its_title() {
    with_enabled_gadget_in("app-torchsnap-open-url", |bridge, data| {
        seed_site(data, "example.com", Some("Example Domain"), true);

        assert_eq!(
            answered_rows(bridge, "example.com", None),
            Some(vec![
                r#"example.com | Example Domain | Some("Open https://example.com") | Some(Hero("globe-alt")) | 500 | Utf16Positions([]) Utf16Positions([]) | Actions { primary: Some(Action { label: Some("Open in Browser"), command: "{\"OpenUrl\":\"https://example.com\"}", destructive: false }), secondary: None, copy: Some(Action { label: Some("Copy URL"), command: "{\"CopyUrl\":\"https://example.com\"}", destructive: false }), reveal: None, delete: None, open_settings: None }"#.to_owned(),
            ])
        );
    });
}

#[test]
fn open_url_hides_an_unreachable_bare_domain_and_keeps_a_typed_one() {
    with_enabled_gadget_in("app-torchsnap-open-url", |bridge, data| {
        seed_site(data, "example.org", None, false);

        assert_eq!(answered_rows(bridge, "example.org", None), None);
        // A typed scheme keeps the row, titled by the domain. The URL the
        // user typed comes back parsed, with the root path.
        assert_eq!(
            answered_rows(bridge, "https://example.org", None),
            Some(vec![
                r#"example.org | example.org | Some("Open https://example.org/") | Some(Hero("globe-alt")) | 500 | Utf16Positions([]) Utf16Positions([]) | Actions { primary: Some(Action { label: Some("Open in Browser"), command: "{\"OpenUrl\":\"https://example.org/\"}", destructive: false }), secondary: None, copy: Some(Action { label: Some("Copy URL"), command: "{\"CopyUrl\":\"https://example.org/\"}", destructive: false }), reveal: None, delete: None, open_settings: None }"#.to_owned(),
            ])
        );
    });
}

// ---------------------------------------------------------
// Bangs
// ---------------------------------------------------------

/// Adds a bang to bangs' own database, next to whatever the gadget
/// imported when it enabled.
fn seed_bang(data: &Path, trigger: &str, service: &str, template: &str, domain: &str) {
    let db = rusqlite::Connection::open(
        data.join("gadget-home/app-torchsnap-bangs/sql/storage.sqlite3"),
    )
    .expect("the bangs database opens");
    db.execute(
        "INSERT OR REPLACE INTO bangs (trigger, service_name, url_template, domain) \
         VALUES (?1, ?2, ?3, ?4)",
        (trigger, service, template, domain),
    )
    .expect("a bang inserts");
}

#[test]
fn bangs_answers_a_bang_from_its_database() {
    with_enabled_gadget_in("app-torchsnap-bangs", |bridge, data| {
        seed_bang(
            data,
            "tsfixture",
            "Fixture Search",
            "https://fixture.example/?q={{{s}}}",
            "fixture.example",
        );
        seed_site(data, "fixture.example", None, false);

        // The title highlights the service name; the cache knows the
        // domain without a favicon, so the row keeps the generic icon.
        assert_eq!(
            answered_rows(bridge, "!tsfixture rust", None),
            Some(vec![
                r#"!tsfixture | Open 'rust' in Fixture Search | Some("https://fixture.example/?q=rust") | Some(Hero("arrow-top-right-on-square")) | 1000 | Utf16Positions([15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28]) Utf16Positions([]) | Actions { primary: Some(Action { label: Some("Open in Browser"), command: "{\"OpenUrl\":\"https://fixture.example/?q=rust\"}", destructive: false }), secondary: None, copy: Some(Action { label: Some("Copy URL"), command: "{\"CopyUrl\":\"https://fixture.example/?q=rust\"}", destructive: false }), reveal: None, delete: None, open_settings: None }"#.to_owned(),
            ])
        );
    });
}

#[test]
fn bangs_answers_from_the_bundled_bang_list() {
    // `bang.json` is downloaded by `just ensure-bang-data` and not kept in
    // the repository, so a checkout can have the component without it.
    if !repository_root()
        .join("gadgets/app-torchsnap-bangs/assets/bang.json")
        .is_file()
    {
        eprintln!(
            "skipping bangs bundled list: gadgets/app-torchsnap-bangs/assets/bang.json is missing. \
             Run `just ensure-bang-data` to run this test."
        );
        return;
    }
    let Some((source, _keep_alive)) = built_gadget("app-torchsnap-bangs") else {
        skip_unbuilt("app-torchsnap-bangs", builds_required());
        return;
    };
    with_enabled_source(source, |bridge, data| {
        seed_site(data, "duckduckgo.com", None, false);

        let entries = answered_entries(bridge, "!ddg rust", None).expect("a batch");
        let [entry] = entries.as_slice() else {
            panic!("one row for !ddg, got {entries:?}");
        };
        assert_eq!(entry.id, "!ddg");

        // Scheme and service name come from the downloaded list, which
        // DuckDuckGo changes, so only where the row leads is fixed.
        let command = &entry
            .actions
            .primary
            .as_ref()
            .expect("the row opens something")
            .command;
        let command: serde_json::Value =
            serde_json::from_str(command).expect("the command is JSON");
        let url = url::Url::parse(command["OpenUrl"].as_str().expect("an OpenUrl command"))
            .expect("the bang's URL parses");
        assert_eq!(url.host_str(), Some("duckduckgo.com"));
        assert_eq!(url.query(), Some("q=rust"));
    });
}

// ---------------------------------------------------------
// Awake with a keep-awake backend
// ---------------------------------------------------------

/// Awake with Amphetamine as its backend. Amphetamine's bundle exists
/// below a test root (`FilesystemCap::below_root`) and a fake `osascript`
/// is the only program on the command cap's search path
/// (`CommandCap::with_search_path`), so neither the test machine's
/// `/Applications` nor its running Amphetamine decides anything. Both
/// seams exist only with the `test-support` feature of
/// `torchsnap-gadget-services`, which this crate's dev-dependency turns
/// on, and awake looks for a backend on macOS only.
///
/// The icon cache stays unprovisioned. The host resolves awake's
/// `app-icon` through the system's application lookup, which answers
/// differently on a machine with Amphetamine installed, so the row
/// carries no icon and the test pins the bridge's warning that names the
/// bundle identifier the component sent.
#[cfg(target_os = "macos")]
mod awake_with_a_backend {
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::mpsc::{Receiver, Sender};
    use std::time::Duration;

    use torchsnap_base::console::{Collector, Level, Log};
    use torchsnap_base::paths::{GadgetPaths, PlatformPaths};
    use torchsnap_gadget_manifest::GadgetId;
    use torchsnap_gadget_services::caps::CommandCap;
    use torchsnap_gadget_services::host_api::commands::types::Effect;
    use torchsnap_gadget_services::host_api::gadget_contract::{GadgetEffectSink, UserStamp};

    use super::*;

    /// How long the test waits for the gadget's background work.
    const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

    /// The status script of `gadgets/app-torchsnap-awake/src/backend/amphetamine.rs`.
    const STATUS_SCRIPT: &str = "\
if application \"Amphetamine\" is running then\n\
tell application \"Amphetamine\"\n\
set isActive to session is active\n\
set remaining to session time remaining\n\
set displayAllowed to display sleep allowed\n\
end tell\n\
return isActive as text & \"|\" & remaining as text & \"|\" & displayAllowed as text\n\
else\n\
return \"not-running\"\n\
end if";

    /// Puts an executable `osascript` into `dir` that hands the test each
    /// call's first two arguments, one per line, and answers that
    /// Amphetamine is not running. The calls arrive on the returned
    /// channel in the order the gadget made them.
    fn fake_osascript(dir: &Path) -> Receiver<String> {
        let calls = dir.join("calls");
        let made = std::process::Command::new("mkfifo")
            .arg(&calls)
            .status()
            .expect("mkfifo runs");
        assert!(made.success(), "the FIFO is made");
        let calls_text = calls.to_str().expect("a UTF-8 temporary path");
        assert!(!calls_text.contains('\''), "the path can be single-quoted");

        // The FIFO lets the test wait for a call without polling: each
        // write blocks until the reader below has opened it.
        let script = format!(
            "#!/bin/sh\n\
             # Stands in for osascript: hands each call to the test through the FIFO\n\
             # and answers that Amphetamine is not running.\n\
             printf '%s\\n%s' \"$1\" \"$2\" > '{calls_text}'\n\
             echo not-running\n"
        );
        let program = dir.join("osascript");
        std::fs::write(&program, script).expect("the fake osascript writes");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("the fake osascript becomes executable");

        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // Opening blocks until the fake opens the FIFO for a call, and
            // the read ends when that call closes it. The thread stays
            // parked in the next open once the test is over.
            while let Ok(call) = std::fs::read_to_string(&calls) {
                if sender.send(call).is_err() {
                    return;
                }
            }
        });
        receiver
    }

    /// A gadget id and the effects of one background call.
    type Applied = (String, Vec<Effect>);

    struct RecordingSink(Mutex<Sender<Applied>>);

    impl GadgetEffectSink for RecordingSink {
        fn apply(&self, gadget_id: &GadgetId, _stamp: Option<UserStamp>, effects: Vec<Effect>) {
            torchsnap_base::best_effort::discard(
                self.0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .send((gadget_id.to_string(), effects)),
                "a test that failed has stopped listening",
            );
        }

        fn catalog_changed(&self) {}
    }

    /// The caps [`provision`] builds, with awake's filesystem cap below
    /// `root` and its command cap finding programs in `programs` only.
    fn caps_with_a_backend(
        source: &Arc<dyn GadgetSource + Send + Sync>,
        data: &Path,
        store: &Arc<dyn SettingsStore>,
        root: &Path,
        programs: &Path,
    ) -> Arc<ProvisionedCaps> {
        let mut caps =
            Arc::into_inner(provision(source, data, store)).expect("nothing else holds the caps");
        let paths = GadgetPaths {
            platform: Arc::new(PlatformPaths {
                home: data.join("home"),
                xdg_config: data.join("xdg-config"),
                xdg_data: data.join("xdg-data"),
            }),
            gadget_data: data.join("gadget-home/app-torchsnap-awake"),
            gadget_archive: PathBuf::new(),
        };
        let requests =
            WasmGadgetBridge::cap_requests_from_manifest(source.manifest(), source.as_ref())
                .expect("the manifest's capability requests resolve");
        for request in requests {
            match request {
                CapRequest::Filesystem { permissions } => {
                    caps.filesystem = Some(Arc::new(
                        FilesystemCap::below_root(&permissions.read, &paths, root)
                            .expect("the manifest's patterns compile below the root"),
                    ));
                }
                CapRequest::Command { permissions } => {
                    caps.command = Some(Arc::new(
                        CommandCap::new(
                            &permissions,
                            &paths,
                            &[torchsnap_base::app_dirs::OwnDir::Data(data.to_path_buf())],
                            CommandProfile::macos(std::env::temp_dir()),
                        )
                        .expect("the manifest's command rule compiles")
                        .with_search_path(programs.to_str().expect("a UTF-8 temporary path")),
                    ));
                }
                _ => {}
            }
        }
        Arc::new(caps)
    }

    /// Enables awake as [`enabled_bridge`] does, with `caps`, the console
    /// `log`, and `sink` for the effects of its background calls.
    fn enabled_awake(
        source: Arc<dyn GadgetSource + Send + Sync>,
        data: &Path,
        store: &Arc<dyn SettingsStore>,
        caps: Arc<ProvisionedCaps>,
        log: Log,
        sink: Arc<dyn GadgetEffectSink>,
    ) -> (WasmGadgetBridge, Crashes) {
        let manifest = source.manifest().clone();
        let compile_cache = shared_compile_cache(&source);
        let bridge = WasmGadgetBridge::new(
            manifest,
            WasmRuntime::new(torchsnap_gadget_runtime::runtime::Compiler::InProcess)
                .expect("the runtime builds"),
            log,
            source,
            data,
            compile_cache,
            caps,
        )
        .expect("the bridge builds from the real component");

        let crashes = Crashes::default();
        let recorder = Arc::clone(&crashes);
        Gadget::set_crash_hook(
            &bridge,
            Arc::new(move |cause, _op| {
                recorder
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(cause);
                true
            }),
        );
        Gadget::set_effect_sink(&bridge, sink);
        let prefix = "gadgets.app-torchsnap-awake.";
        Gadget::initialize_settings(&bridge, SettingsInit::from_store(store, prefix))
            .apply(store, prefix);
        Gadget::enable(&bridge).expect("the real component enables");
        (bridge, crashes)
    }

    #[test]
    fn awake_answers_its_status_row_once_the_probe_is_in_and_starts_a_session() {
        let Some((source, _keep_alive)) = built_gadget("app-torchsnap-awake") else {
            skip_unbuilt("app-torchsnap-awake", builds_required());
            return;
        };
        let _runtime = torchsnap_base::runtime::handle().enter();
        let data = tempfile::tempdir().expect("a data directory is created");
        let root = tempfile::tempdir().expect("a filesystem root is created");
        let programs = tempfile::tempdir().expect("a program directory is created");
        let plist = root
            .path()
            .join("Applications/Amphetamine.app/Contents/Info.plist");
        std::fs::create_dir_all(plist.parent().expect("the plist has a folder"))
            .expect("the bundle's folders are created");
        std::fs::write(&plist, "<plist/>").expect("the plist writes");
        let calls = fake_osascript(programs.path());

        let store: Arc<dyn SettingsStore> = Arc::new(
            FileSettingsStore::open(data.path().join("settings.json"), Durability::Synced)
                .expect("settings open"),
        );
        let caps = caps_with_a_backend(&source, data.path(), &store, root.path(), programs.path());
        let console = Collector::new(true);
        let log = console.log();
        let (sender, applied) = std::sync::mpsc::channel();
        let (bridge, crashes) = enabled_awake(
            source,
            data.path(),
            &store,
            caps,
            log,
            Arc::new(RecordingSink(Mutex::new(sender))),
        );

        // The first search has no status yet: it answers nothing and
        // starts the probe, whose answer asks for a new search.
        assert_eq!(answered_rows(&bridge, "awake", None), None);
        assert_eq!(
            calls
                .recv_timeout(WAIT_TIMEOUT)
                .expect("the probe runs osascript"),
            format!("-e\n{STATUS_SCRIPT}")
        );
        assert_eq!(
            applied
                .recv_timeout(WAIT_TIMEOUT)
                .expect("the probe's answer arrives"),
            ("app-torchsnap-awake".to_owned(), vec![Effect::RerunQuery])
        );

        // The icon is `None` because the bridge dropped the app icon it
        // could not resolve without an icon cache; the warning shows which.
        let entries = answered_entries(&bridge, "awake", None).expect("a batch");
        assert_eq!(
            entries.iter().map(row_text).collect::<Vec<_>>(),
            vec![r#"awake:start | Keep Mac awake | Some("No active session · starts an infinite session") | None | 500 | Utf16Positions([]) Utf16Positions([]) | Actions { primary: Some(Action { label: Some("Start"), command: "{\"Start\":{\"minutes\":null,\"display_sleep_allowed\":false}}", destructive: false }), secondary: None, copy: None, reveal: None, delete: None, open_settings: None }"#.to_owned()]
        );
        let dropped_icon = console.records().iter().any(|record| {
            record.level == Level::Warn
                && record.message
                    == "App icon `com.if.Amphetamine` requires the `app-icons` permission; \
                        dropping icon."
        });
        assert!(dropped_icon, "the row's app icon names Amphetamine");

        // The row's own command starts the session: the launcher closes
        // and the start script runs in the background.
        let start = &entries[0]
            .actions
            .primary
            .as_ref()
            .expect("the row starts a session")
            .command;
        let outcome = Search::execute(&bridge, start, None).expect("the start command runs");
        assert_eq!(outcome.effects, [Effect::Dismiss]);
        assert_eq!(
            calls
                .recv_timeout(WAIT_TIMEOUT)
                .expect("the start runs osascript"),
            "-e\ntell application \"Amphetamine\" to start new session with options \
             {duration:0, interval:0, displaySleepAllowed:false}"
        );

        let crashes = crashes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(crashes.is_empty(), "awake crashed: {crashes:?}");
        drop(crashes);
        Gadget::disable(&bridge);
    }
}

// =========================================================
// Commands
// =========================================================

/// The four rows in their order, and what each asks of the app for a key
/// press. Without one the row asks for nothing and says why.
#[test]
fn each_row_of_the_commands_gadget_runs_its_command() {
    use torchsnap_gadget_services::host_api::commands::types::Effect;
    use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

    with_enabled_gadget("app-torchsnap-builtin-commands", |bridge| {
        let entries = Search::entries(bridge);
        let rows: Vec<(&str, &str)> = entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry.title.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("quit", "Quit Torchsnap"),
                ("settings", "Settings"),
                ("check-for-updates", "Check for Updates"),
                ("devtools", "Developer Tools"),
            ]
        );

        let calls = [
            "quit",
            "show_settings None",
            "check_for_updates",
            "show_devtools",
        ];
        let host = APP_COMMANDS_HOST.with(Arc::clone);
        for (entry, call) in entries.iter().zip(calls) {
            let (_, action) = entry.actions.iter().next().expect("the row has an action");
            let stamp = UserStamp {
                value: 1,
                user_event_at: std::time::Instant::now(),
            };

            let outcome =
                Search::execute(bridge, &action.command, Some(stamp)).expect("the command runs");
            assert_eq!(outcome.effects, [Effect::Dismiss], "{call}");
            assert_eq!(host.calls().last().map(String::as_str), Some(call));

            let asked = host.calls().len();
            let refused =
                Search::execute(bridge, &action.command, None).expect("the gadget answers");
            assert!(
                matches!(&refused.effects[..], [Effect::ShowMessage(why)]
                    if why.starts_with("not permitted: ")),
                "{:?}",
                refused.effects
            );
            assert_eq!(host.calls().len(), asked, "{call}");
        }
    });
}
