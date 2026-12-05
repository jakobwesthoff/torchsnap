// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The calculator and bangs gadgets as built `.wasm`, loaded through the
//! host's bridge. `bundled_gadget_pages.rs` only reads their manifests;
//! these tests also run the component, so a gadget that stops answering
//! `settings_stats` or `settings_clear_history` fails here and not on a
//! user's settings page. They send what the page sends: the item's
//! `message` as the method and `{"kind":"stats"}` or `{"kind":"action"}`
//! as the payload.
//!
//! The component comes from one of two places, in this order:
//!
//! 1. `target/bundled-gadgets/<id>.torchsnap`, staged by
//!    `just stage-bundled-gadgets`.
//! 2. `gadgets/target/wasm32-wasip2/release/<crate>.wasm`, left by
//!    `cargo build --release` in `gadgets/`, combined with the gadget's
//!    own manifest and migrations.
//!
//! Neither is built by `cargo test`. With neither present a test prints a
//! skip note and passes, so the host's gates stay runnable on a checkout
//! that never built a gadget.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use torchsnap_core::caps::{
    CapRequest, ClipboardCap, HttpCap, OpenerCap, OpenerPermissions, ProvisionedCaps,
    SqlStorageCap, WebsiteMetadataCap,
};
use torchsnap_core::gadgets::Gadget;
use torchsnap_core::host::HostError;
use torchsnap_core::network::website_metadata::WebsiteMetadataService;
use torchsnap_core::settings::notifier::SettingsNotifier;
use torchsnap_core::settings::page::SettingsPage;
use torchsnap_core::settings::{FileSettingsStore, GadgetSettings, SettingsInit, SettingsStore};
use torchsnap_core::sinks::{MessageSink, SinkClosed};
use torchsnap_core::storage::SqlStorage;
use torchsnap_core::wasm::bridge::WasmGadgetBridge;
use torchsnap_core::wasm::logging::channel::LoggingSystem;
use torchsnap_core::wasm::manifest::Manifest;
use torchsnap_core::wasm::runtime::WasmRuntime;
use torchsnap_core::wasm::source::{ArchiveSource, DirectorySource, GadgetSource};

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
    std::fs::create_dir(root.join("migrations")).expect("the migrations directory is created");
    for entry in std::fs::read_dir(gadget_dir.join("migrations")).expect("migrations read") {
        let entry = entry.expect("a migration entry reads");
        std::fs::copy(
            entry.path(),
            root.join("migrations").join(entry.file_name()),
        )
        .expect("a migration copies");
    }
    let source = DirectorySource::open(root).expect("the copied gadget opens");
    Some((Arc::new(source), keep_alive))
}

/// Runs `body` with the enabled gadget `id`, or prints why it did not.
fn with_enabled_gadget(id: &str, body: impl FnOnce(&WasmGadgetBridge)) {
    let Some((source, _keep_alive)) = built_gadget(id) else {
        eprintln!(
            "skipping {id}: no build found. Run `just stage-bundled-gadgets` or \
             `cargo build --release` in gadgets/ to run this test."
        );
        return;
    };
    // The website metadata service starts its worker on the host runtime.
    let _runtime = torchsnap_core::runtime::handle().enter();
    let data = tempfile::tempdir().expect("a data directory is created");
    let bridge = enabled_bridge(source, data.path());
    body(&bridge);
    Gadget::disable(&bridge);
}

// =========================================================
// Bridge construction
// =========================================================

type RefusingBackend = Box<dyn Fn(&str) -> Result<(), HostError> + Send + Sync>;

/// Provisions what the manifest asks for the way the host does, except
/// that the clipboard and the opener go nowhere. The HTTP cap is built
/// but `settings_refresh`, the only message that uses it, is never sent.
fn provision(
    source: &Arc<dyn GadgetSource + Send + Sync>,
    data: &Path,
    store: &Arc<dyn SettingsStore>,
) -> Arc<ProvisionedCaps> {
    let manifest = source.manifest();
    let id = manifest.gadget.id.as_str();
    let mut caps = ProvisionedCaps {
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
    };
    let requests = WasmGadgetBridge::cap_requests_from_manifest(manifest, source.as_ref())
        .expect("the manifest's capability requests resolve");
    for request in requests {
        match request {
            CapRequest::SqlStorage { config } => {
                let migrations: Vec<&str> = config.migrations.iter().map(String::as_str).collect();
                let db = data
                    .join("gadget-home")
                    .join(id)
                    .join("sql")
                    .join("storage.sqlite3");
                let storage = SqlStorage::open(db, &migrations).expect("the database opens");
                caps.sql_storage = Some(Arc::new(SqlStorageCap::new(Arc::new(storage))));
            }
            CapRequest::Clipboard => {
                caps.clipboard = Some(Arc::new(ClipboardCap::new(Box::new(|_| Ok(())))));
            }
            CapRequest::Http { permissions } => {
                caps.http = Some(Arc::new(HttpCap::new(permissions.origins)));
            }
            CapRequest::Opener { permissions } => {
                let refuse = || -> RefusingBackend {
                    Box::new(|_| Err(HostError::OpenUrl("no opener in this test".into())))
                };
                caps.opener = Some(Arc::new(OpenerCap::from_closures(
                    OpenerPermissions {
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
                caps.settings = Some(Arc::new(GadgetSettings::new(Arc::clone(store), id)));
            }
            // The two gadgets never exercise these on the paths under test.
            _ => {}
        }
    }
    Arc::new(caps)
}

fn enabled_bridge(source: Arc<dyn GadgetSource + Send + Sync>, data: &Path) -> WasmGadgetBridge {
    let store: Arc<dyn SettingsStore> =
        Arc::new(FileSettingsStore::open(data.join("settings.json")).expect("settings open"));
    let caps = provision(&source, data, &store);
    let manifest = source.manifest().clone();
    let id = manifest.gadget.id.as_str().to_owned();

    let bridge = WasmGadgetBridge::new(
        manifest,
        WasmRuntime::new().expect("the runtime builds"),
        LoggingSystem::start().context(),
        source,
        data,
        caps,
    )
    .expect("the bridge builds from the real component");

    // The host writes a gadget's manifest defaults into the store before
    // it enables the gadget.
    let prefix = format!("gadgets.{id}.");
    Gadget::initialize_settings(&bridge, SettingsInit::from_store(&store, &prefix))
        .apply(&store, &prefix);
    Gadget::enable(&bridge).expect("the real component enables");
    bridge
}

// =========================================================
// The replies, as the settings window reads them
// =========================================================

/// The reader of `settings_stats` answers, as in the app crate's
/// `windows/settings/sources/gadget.rs`.
#[derive(Deserialize)]
struct StatsReply {
    rows: Vec<StatRow>,
}

#[derive(Deserialize)]
struct StatRow {
    label: String,
    value: String,
}

/// The reader of action answers: `{}` or `{"message": ".."}`.
#[derive(Deserialize)]
struct ActionReply {
    message: Option<String>,
}

struct DiscardingSink;

impl MessageSink for DiscardingSink {
    fn send(&self, _value: Value) -> Result<(), SinkClosed> {
        Ok(())
    }
}

/// A settings page call the way the page sends it: the item's `message`
/// as the method, and the kind of item as the payload.
fn ask(bridge: &WasmGadgetBridge, method: &str, kind: &str) -> anyhow::Result<Value> {
    Gadget::handle_message(
        bridge,
        method,
        json!({ "kind": kind }),
        Arc::new(DiscardingSink),
    )
}

fn ask_stats(bridge: &WasmGadgetBridge, method: &str) -> anyhow::Result<Value> {
    ask(bridge, method, "stats")
}

fn ask_action(bridge: &WasmGadgetBridge, method: &str) -> anyhow::Result<Value> {
    ask(bridge, method, "action")
}

fn stats_of(bridge: &WasmGadgetBridge) -> Vec<(String, String)> {
    let answer = ask_stats(bridge, "settings_stats").expect("settings_stats answers");
    let reply: StatsReply =
        serde_json::from_value(answer).expect("the answer has the shape the page reads");
    reply
        .rows
        .into_iter()
        .map(|row| (row.label, row.value))
        .collect()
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
    with_enabled_gadget("calculator", |bridge| {
        let page = Gadget::settings_page(bridge).expect("the bridge reports the page");
        assert_eq!(page, declared_page("calculator"));
        assert_eq!(
            section_titles(&page),
            [None, None, Some("Retention"), Some("Statistics"), None]
        );
    });
}

#[test]
fn the_calculator_counts_no_history_entries_on_a_fresh_database() {
    with_enabled_gadget("calculator", |bridge| {
        assert_eq!(
            stats_of(bridge),
            [("History entries".to_owned(), "0".to_owned())]
        );
    });
}

#[test]
fn clearing_an_empty_calculator_history_answers_what_the_page_reads_as_done() {
    with_enabled_gadget("calculator", |bridge| {
        let answer = ask_action(bridge, "settings_clear_history").expect("the clear answers");
        assert_eq!(answer, json!({}));
        let reply: Option<ActionReply> =
            serde_json::from_value(answer).expect("the answer has the shape the page reads");
        assert_eq!(reply.and_then(|reply| reply.message), None);

        assert_eq!(
            stats_of(bridge),
            [("History entries".to_owned(), "0".to_owned())],
            "the history is still empty after the clear"
        );
    });
}

#[test]
fn the_calculator_answers_an_unknown_settings_action_with_an_error() {
    with_enabled_gadget("calculator", |bridge| {
        let error =
            ask_action(bridge, "settings_refresh").expect_err("the calculator has no refresh");
        assert!(
            format!("{error:#}").contains("unknown settings action: settings_refresh"),
            "{error:#}"
        );
    });
}

#[test]
fn the_calculator_refuses_a_settings_call_that_names_no_kind() {
    with_enabled_gadget("calculator", |bridge| {
        let error = Gadget::handle_message(
            bridge,
            "settings_stats",
            json!({}),
            Arc::new(DiscardingSink),
        )
        .expect_err("the payload names no kind");
        assert!(
            format!("{error:#}").contains("names no `kind`"),
            "{error:#}"
        );
    });
}

#[test]
fn the_calculator_answers_an_unknown_statistics_item_with_an_error() {
    with_enabled_gadget("calculator", |bridge| {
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
    with_enabled_gadget("bangs", |bridge| {
        let page = Gadget::settings_page(bridge).expect("the bridge reports the page");
        assert_eq!(page, declared_page("bangs"));
        assert_eq!(section_titles(&page)[0], Some("Database"));
    });
}

#[test]
fn the_bangs_stats_answer_in_rows_of_label_and_value() {
    with_enabled_gadget("bangs", |bridge| {
        // The rows depend on whether the bundled list was imported at
        // enable, so only the shape and the labels the gadget may use
        // are fixed.
        let known = ["Total bangs", "Unique services", "Source", "Imported"];
        for (label, value) in stats_of(bridge) {
            assert!(known.contains(&label.as_str()), "unexpected row {label:?}");
            assert!(!value.is_empty(), "row {label:?} has a value");
        }
    });
}

/// `settings_refresh` downloads the list from DuckDuckGo, so it is only
/// checked to be declared, never run.
#[test]
fn the_bangs_page_declares_the_refresh_action_without_running_it() {
    use torchsnap_core::settings::page::Item;

    let page = declared_page("bangs");
    let declared = page
        .sections
        .iter()
        .flat_map(|section| section.items.iter())
        .any(|item| matches!(item, Item::Action { action, .. } if action == "settings_refresh"));
    assert!(declared);
}
