// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Measures a full import of the real Ding word list into the dictionary
//! gadget through the real runtime: wasmtime, the host's SQL storage with
//! its limits, and the lane that serialises the calls of a gadget.
//!
//! The test is ignored by default. It needs
//!
//! - `TORCHSNAP_DING_FILE`: the path of `de-en.txt.gz` (the gadget reads
//!   a whole file at most 16 MiB long, which the plain 28 MB file exceeds),
//! - a release build of the gadget: `cargo build --release -p
//!   dictionary-gadget` in `gadgets/`.
//!
//! and should run in release mode, which is how the app runs the host:
//! `cargo test --release -p torchsnap-gadget-runtime --test
//! dictionary_import_measurement -- --ignored --nocapture`. It prints
//! what it measured; nothing is asserted but that the import ends with
//! the data of the header and a search finds an entry.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use torchsnap_base::paths::{GadgetPaths, PlatformPaths};
use torchsnap_caps::{CapRequest, ClipboardCap, FilesystemCap, ProvisionedCaps, SqlStorageCap};
use torchsnap_console::Collector;
use torchsnap_gadget_runtime::bridge::WasmGadgetBridge;
use torchsnap_gadget_runtime::manifest::Manifest;
use torchsnap_gadget_runtime::runtime::WasmRuntime;
use torchsnap_gadget_source::source::{DirectorySource, GadgetSource};
use torchsnap_host_api::gadget_contract::{ErasedSearch, Gadget};

// =========================================================
// The gadget under test
// =========================================================

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The built gadget with its manifest and migrations, copied into `into`.
fn built_dictionary(into: &Path) -> Arc<dyn GadgetSource + Send + Sync> {
    let directory = repository_root().join("gadgets/dictionary");
    let manifest =
        std::fs::read_to_string(directory.join("manifest.toml")).expect("the manifest reads");
    let wasm_name = Manifest::parse(&manifest)
        .expect("the manifest parses")
        .gadget
        .wasm;
    let built = repository_root()
        .join("gadgets/target/wasm32-wasip2/release")
        .join(&wasm_name);
    assert!(
        built.is_file(),
        "no release build at {}: run `cargo build --release -p dictionary-gadget` in gadgets/",
        built.display()
    );
    std::fs::write(into.join("manifest.toml"), manifest).expect("the manifest copies");
    std::fs::copy(&built, into.join(&wasm_name)).expect("the component copies");
    let migrations = into.join("migrations");
    std::fs::create_dir(&migrations).expect("the migrations directory is made");
    for entry in std::fs::read_dir(directory.join("migrations")).expect("migrations read") {
        let entry = entry.expect("an entry reads");
        std::fs::copy(entry.path(), migrations.join(entry.file_name()))
            .expect("a migration copies");
    }
    Arc::new(DirectorySource::open(into).expect("the copied gadget opens"))
}

fn compile_cache(source: &Arc<dyn GadgetSource + Send + Sync>) -> PathBuf {
    let wasm = source.read_wasm().unwrap_or_default();
    torchsnap_test_support::compile_cache::dir_for(&wasm, |dir| {
        let mut cached = torchsnap_gadget_runtime::runtime::CachedComponent::new(
            WasmRuntime::new().expect("the runtime builds"),
            Collector::new(false).log(),
            Arc::clone(source),
            dir.to_path_buf(),
        );
        drop(cached.acquire());
    })
}

/// What the host provisions for the gadget's manifest: its SQL database
/// with the manifest's size bound, the files under its data directory,
/// and a clipboard that goes nowhere.
fn provision(
    source: &Arc<dyn GadgetSource + Send + Sync>,
    data: &Path,
    gadget_data: &Path,
) -> Arc<ProvisionedCaps> {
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
    let requests = WasmGadgetBridge::cap_requests_from_manifest(source.manifest(), source.as_ref())
        .expect("the capability requests resolve");
    for request in requests {
        match request {
            CapRequest::SqlStorage { config } => {
                let database = gadget_data.join("sql").join("storage.sqlite3");
                caps.sql_storage = Some(Arc::new(
                    SqlStorageCap::new(database, config.migrations, Duration::from_secs(60))
                        .with_database_bound(config.max_bytes),
                ));
            }
            CapRequest::Filesystem { permissions } => {
                let paths = GadgetPaths {
                    platform: Arc::new(PlatformPaths {
                        home: data.join("home"),
                        xdg_config: data.join("xdg-config"),
                        xdg_data: data.join("xdg-data"),
                    }),
                    gadget_data: gadget_data.to_path_buf(),
                    gadget_archive: PathBuf::new(),
                };
                caps.filesystem = Some(Arc::new(
                    FilesystemCap::new(&permissions.read, &paths)
                        .expect("the filesystem patterns compile"),
                ));
            }
            CapRequest::Clipboard => {
                caps.clipboard = Some(Arc::new(ClipboardCap::new(Box::new(|_| Ok(())))));
            }
            // The settings and the other interfaces the gadget does not call.
            _ => {}
        }
    }
    Arc::new(caps)
}

// =========================================================
// Measuring
// =========================================================

/// The database files of the gadget, summed: the main file and whatever
/// SQLite keeps beside it.
fn store_bytes(database: &Path) -> u64 {
    let directory = database.parent().expect("the database has a directory");
    let stem = database
        .file_name()
        .expect("the database has a name")
        .to_string_lossy()
        .into_owned();
    std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&stem))
        .filter_map(|entry| entry.metadata().ok())
        .map(|metadata| metadata.len())
        .sum()
}

#[derive(Default)]
struct Latencies(Vec<Duration>);

impl Latencies {
    fn add(&mut self, latency: Duration) {
        self.0.push(latency);
    }

    fn describe(&self) -> String {
        if self.0.is_empty() {
            return "no calls".to_owned();
        }
        let mut sorted = self.0.clone();
        sorted.sort();
        let at = |share: f64| sorted[((sorted.len() - 1) as f64 * share) as usize];
        format!(
            "{} calls, median {:?}, p95 {:?}, max {:?}",
            sorted.len(),
            at(0.5),
            at(0.95),
            sorted[sorted.len() - 1]
        )
    }
}

struct Measurement<'a> {
    bridge: &'a WasmGadgetBridge,
    collector: &'a Collector,
    database: &'a Path,
}

impl Measurement<'_> {
    /// The messages of the gadget's records that start with `prefix`.
    fn messages(&self, prefix: &str) -> Vec<String> {
        self.collector
            .records()
            .iter()
            .filter(|record| record.message.starts_with(prefix))
            .map(|record| record.message.clone())
            .collect()
    }

    /// Waits until the gadget logged `count` messages that start with
    /// `ended`, calling it the way the launcher does meanwhile: a search
    /// behind the prefix and a settings action, every 25 ms. Returns the
    /// elapsed time, the latencies of the two calls and the largest store
    /// seen.
    fn wait_for(&self, ended: &str, count: usize) -> (Duration, Latencies, Latencies, u64) {
        let started = Instant::now();
        let (mut searches, mut actions) = (Latencies::default(), Latencies::default());
        let mut peak = 0;
        let mut round = 0_u64;
        while self.messages(ended).len() < count {
            assert!(
                started.elapsed() < Duration::from_secs(900),
                "{ended} did not come within 15 minutes"
            );
            std::thread::sleep(Duration::from_millis(25));
            let call = Instant::now();
            let _ = ErasedSearch::search(self.bridge, "haus", Some("dict "));
            searches.add(call.elapsed());
            if round.is_multiple_of(4) {
                let call = Instant::now();
                drop(Gadget::settings_action(self.bridge, "probe"));
                actions.add(call.elapsed());
            }
            round += 1;
            peak = peak.max(store_bytes(self.database));
        }
        (started.elapsed(), searches, actions, peak)
    }

    fn set_data_file(&self, value: &str) {
        Gadget::setting_changed(self.bridge, "data-file", serde_json::json!(value));
    }

    /// One search the way the launcher asks, timed from outside, with the
    /// gadget's own record of it.
    fn search(&self, query: &str) -> (Duration, Option<String>) {
        let before = self.messages("dictionary search").len();
        let call = Instant::now();
        let _ = ErasedSearch::search(self.bridge, query, Some("dict "));
        let elapsed = call.elapsed();
        let records = self.messages("dictionary search");
        (elapsed, records.get(before).cloned())
    }
}

#[test]
#[ignore = "needs TORCHSNAP_DING_FILE (the .gz) and a release build of the dictionary gadget"]
fn measure_a_full_import_of_the_real_word_list() {
    let file = std::env::var("TORCHSNAP_DING_FILE").expect("TORCHSNAP_DING_FILE names the .gz");
    assert!(
        file.ends_with(".gz"),
        "the gadget reads a whole file of at most 16 MiB, so name the .gz, not {file}"
    );
    let _runtime = torchsnap_base::runtime::handle().enter();
    let data = tempfile::tempdir().expect("a data directory is made");
    let gadget_data = data.path().join("gadget-home").join("dictionary");
    let files = gadget_data.join("files");
    std::fs::create_dir_all(&files).expect("the files directory is made");
    let word_list = files.join("de-en.txt.gz");
    std::fs::copy(&file, &word_list).expect("the word list copies");

    let source_directory = tempfile::tempdir().expect("a source directory is made");
    let source = built_dictionary(source_directory.path());
    let caps = provision(&source, data.path(), &gadget_data);
    let collector = Collector::new(true);
    let manifest = source.manifest().clone();
    let compile_cache = compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        WasmRuntime::new().expect("the runtime builds"),
        collector.log(),
        source,
        data.path(),
        compile_cache,
        caps,
    )
    .expect("the bridge builds from the real component");
    Gadget::enable(&bridge).expect("the gadget enables");

    let database = gadget_data.join("sql").join("storage.sqlite3");
    let measurement = Measurement {
        bridge: &bridge,
        collector: &collector,
        database: &database,
    };

    // ---- first import ---------------------------------------
    let path = word_list.to_string_lossy().into_owned();
    measurement.set_data_file(&path);
    let (wall, searches, actions, peak) = measurement.wait_for("dictionary import ended", 1);
    let first = measurement.messages("dictionary import ended")[0].clone();
    let steady = store_bytes(&database);
    println!("== first import\nwall {wall:?}\n{first}");
    println!("searches during it: {}", searches.describe());
    println!("settings actions during it: {}", actions.describe());
    println!(
        "store: {:.1} MiB after, {:.1} MiB at the peak",
        steady as f64 / 1_048_576.0,
        peak as f64 / 1_048_576.0
    );
    assert!(first.contains("Ok("), "the import failed: {first}");

    // ---- searches on the imported data ----------------------
    println!("== searches on the imported data (end to end, then the gadget's own record)");
    for query in ["s", "a", "sc", "be", "sch", "ein", "run", "laufen"] {
        let mut times = Vec::new();
        let mut record = None;
        for _ in 0..7 {
            let (elapsed, logged) = measurement.search(query);
            times.push(elapsed);
            record = logged.or(record);
        }
        times.sort();
        println!(
            "{query:>8}: min {:?}, median {:?}, max {:?}\n          {}",
            times[0],
            times[times.len() / 2],
            times[times.len() - 1],
            record.unwrap_or_default()
        );
    }
    let (_, found) = measurement.search("laufen");
    assert!(
        found.is_some_and(|record| !record.contains(": 0 hits")),
        "a search finds an entry"
    );

    // ---- re-import over the existing data -------------------
    let before = measurement.messages("dictionary import ended").len();
    measurement.set_data_file(&path);
    let (wall, searches, actions, peak) =
        measurement.wait_for("dictionary import ended", before + 1);
    let second = measurement.messages("dictionary import ended")[before].clone();
    let after = store_bytes(&database);
    println!("== re-import over existing data\nwall {wall:?}\n{second}");
    println!(
        "searches during it (the old data answers): {}",
        searches.describe()
    );
    println!("settings actions during it: {}", actions.describe());
    println!(
        "store: {:.1} MiB after, {:.1} MiB at the peak",
        after as f64 / 1_048_576.0,
        peak as f64 / 1_048_576.0
    );
    assert!(second.contains("Ok("), "the re-import failed: {second}");

    // ---- removal and vacuum ---------------------------------
    measurement.set_data_file("");
    let (wall, _, _, _) = measurement.wait_for("dictionary removal ended", 1);
    let removal = measurement.messages("dictionary removal ended")[0].clone();
    println!(
        "== removal\nwall {wall:?}\n{removal}\nstore after the vacuum: {:.1} MiB",
        store_bytes(&database) as f64 / 1_048_576.0
    );

    Gadget::disable(&bridge);
}
