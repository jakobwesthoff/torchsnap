// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Measures a full import of the real Ding word list into the dictionary
//! gadget through the real runtime: wasmtime, the host's SQL storage with
//! its limits, and the lane that serialises the calls of a gadget.
//!
//! The test is ignored by default. It needs
//!
//! - `TORCHSNAP_DING_FILE`: the path of `de-en.txt` or `de-en.txt.gz`. The
//!   test copies it to where the host keeps the copy of a picked file,
//!   writes the `data-file` record the host writes, and the gadget reads
//!   it through `filesystem::open_read`,
//! - a release build of the gadget: `cargo build --release -p
//!   dictionary-gadget` in `gadgets/`.
//!
//! and should run in release mode, which is how the app runs the host:
//! `cargo test --release -p torchsnap-gadget-runtime --test
//! dictionary_import_measurement -- --ignored --nocapture`. It prints
//! what it measured; nothing is asserted but that the import ends with
//! the data of the header and a search finds an entry.
//!
//! The launcher's view is open during the imports, as the launcher has it
//! open while the user types behind the prefix: every keystroke is a
//! `Query` event of the session and its latency is the time to the next
//! `Update` message. The gadget's import job runs as a task of the gadget
//! and ends with a log line, which the test waits for.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use torchsnap_base::paths::{GadgetPaths, PlatformPaths};
use torchsnap_caps::{
    CapRequest, ClipboardCap, FilesystemCap, HttpCap, PathResolverCap, ProvisionedCaps,
    SqlStorageCap,
};
use torchsnap_console::Collector;
use torchsnap_gadget_runtime::bridge::WasmGadgetBridge;
use torchsnap_gadget_runtime::manifest::Manifest;
use torchsnap_gadget_runtime::runtime::WasmRuntime;
use torchsnap_gadget_source::source::{DirectorySource, GadgetSource};
use torchsnap_host_api::gadget_contract::Gadget;
use torchsnap_host_api::views::{
    CollectionExcerpt, OpenView, SessionId, UiEvent, ViewMessage, ViewSessions,
};
use torchsnap_settings::{Durability, FileSettingsStore, GadgetSettings, SettingsStore};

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
    store: &Arc<dyn SettingsStore>,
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
            // No origin is permitted: the measurement imports a file and
            // never downloads.
            CapRequest::Http { .. } => {
                caps.http = Some(Arc::new(HttpCap::new(Vec::new())));
            }
            // The gadget names the copy of the picked file with it.
            CapRequest::PathResolver => {
                let paths = GadgetPaths {
                    platform: Arc::new(PlatformPaths {
                        home: data.join("home"),
                        xdg_config: data.join("xdg-config"),
                        xdg_data: data.join("xdg-data"),
                    }),
                    gadget_data: gadget_data.to_path_buf(),
                    gadget_archive: PathBuf::new(),
                };
                caps.path_resolver = Some(Arc::new(PathResolverCap::new(Arc::new(paths))));
            }
            CapRequest::Settings => {
                caps.settings = Some(Arc::new(GadgetSettings::new(
                    Arc::clone(store),
                    &torchsnap_gadget_manifest::test_support::gid("dictionary"),
                )));
            }
            // The other interfaces the gadget does not call.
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

/// The launcher's view of the gadget, open the way the launcher keeps it
/// while the user types behind the prefix.
struct Typing {
    sessions: Arc<dyn ViewSessions>,
    session: SessionId,
    messages: tokio::sync::mpsc::UnboundedReceiver<ViewMessage>,
}

impl Typing {
    fn open(bridge: &WasmGadgetBridge) -> Self {
        let sessions = Gadget::view_sessions(bridge).expect("an enabled gadget has sessions");
        let (sink, messages) = tokio::sync::mpsc::unbounded_channel();
        let session = sessions
            .open(
                OpenView {
                    view: "dictionary".to_owned(),
                    surface: Default::default(),
                    argument: None,
                    query: String::new(),
                    stamp: None,
                    rebuild: false,
                    remembered: None,
                },
                sink,
            )
            .expect("the view opens");
        let mut typing = Self {
            sessions,
            session,
            messages,
        };
        typing.next_update();
        typing
    }

    /// The next update of the session, whatever caused it.
    fn next_update(&mut self) -> ViewMessage {
        torchsnap_base::runtime::block_on(async {
            tokio::time::timeout(Duration::from_secs(120), async {
                loop {
                    let message = self.messages.recv().await.expect("the session stays open");
                    if matches!(message, ViewMessage::Update { .. }) {
                        return message;
                    }
                }
            })
            .await
            .expect("an update comes")
        })
    }

    /// One keystroke the way the launcher handles it: the query becomes
    /// `text`, and once the update covers it the launcher wants the first
    /// rows of the list, which the gadget builds in a call of their own.
    /// Returns the time until the rows came, or until the update when the
    /// session held the rows already.
    fn type_query(&mut self, text: &str) -> Duration {
        let (searched, _) = self.type_and_see(text);
        let wanted = Instant::now();
        self.sessions.want_excerpt(
            self.session,
            CollectionExcerpt {
                key_path: "hits".to_owned(),
                start: 0,
                count: 20,
                selected: None,
                visible: 0..20,
            },
        );
        match self.update_within(Duration::from_millis(100)) {
            Some(_) => searched + wanted.elapsed(),
            None => searched,
        }
    }

    /// The next update, if one comes within `limit`.
    fn update_within(&mut self, limit: Duration) -> Option<ViewMessage> {
        torchsnap_base::runtime::block_on(async {
            tokio::time::timeout(limit, async {
                loop {
                    let message = self.messages.recv().await.expect("the session stays open");
                    if matches!(message, ViewMessage::Update { .. }) {
                        return message;
                    }
                }
            })
            .await
            .ok()
        })
    }

    /// The update that covers a keystroke, and the time to it.
    fn type_and_see(&mut self, text: &str) -> (Duration, ViewMessage) {
        let call = Instant::now();
        let seq = self
            .sessions
            .send(self.session, UiEvent::Query(text.to_owned()), None)
            .expect("the session is open");
        loop {
            let message = self.next_update();
            let ViewMessage::Update { covered, .. } = &message else {
                unreachable!("next_update returns updates");
            };
            if *covered >= seq {
                return (call.elapsed(), message);
            }
        }
    }
}

struct Measurement<'a> {
    bridge: &'a WasmGadgetBridge,
    collector: &'a Collector,
    database: &'a Path,
    store: &'a Arc<dyn SettingsStore>,
}

/// The log lines that end an import and a removal.
const IMPORT_ENDS: [&str; 2] = [
    "The dictionary import finished",
    "The dictionary import ended without data",
];
const REMOVAL_ENDS: [&str; 2] = [
    "The dictionary data was removed",
    "Removing the dictionary data failed",
];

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

    fn count_of(&self, prefixes: &[&str]) -> usize {
        prefixes
            .iter()
            .map(|prefix| self.messages(prefix).len())
            .sum()
    }

    /// Waits until the gadget logged `count` of the `ends` lines, typing
    /// the way a user does meanwhile (a keystroke every 25 ms, with the
    /// text growing and shrinking) and sending a settings action every
    /// fourth round. Returns the elapsed time, the latencies of the two
    /// calls and the largest store seen.
    fn wait_for(
        &self,
        typing: &mut Typing,
        ends: &[&str],
        count: usize,
    ) -> (Duration, Latencies, Latencies, u64) {
        let started = Instant::now();
        let (mut keystrokes, mut actions) = (Latencies::default(), Latencies::default());
        let mut round = 0_usize;
        let texts = ["h", "ha", "hau", "haus", "hau", "ha"];
        let finished = std::sync::atomic::AtomicBool::new(false);
        // A keystroke waits for the gadget's lane, so a loop that types
        // cannot watch the files while the gadget vacuums. The watcher
        // has its own thread.
        let peak = std::thread::scope(|scope| {
            let watcher = scope.spawn(|| {
                let (mut peak, mut traced) = (0, 0);
                while !finished.load(std::sync::atomic::Ordering::Relaxed) {
                    let size = store_bytes(self.database);
                    peak = peak.max(size);
                    if size.abs_diff(traced) >= 8 * 1_048_576 {
                        traced = size;
                        println!(
                            "-- store at {:?}: {}",
                            started.elapsed(),
                            store_files(self.database)
                        );
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                peak
            });
            while self.count_of(ends) < count {
                assert!(
                    started.elapsed() < Duration::from_secs(900),
                    "{ends:?} did not come within 15 minutes"
                );
                std::thread::sleep(Duration::from_millis(25));
                keystrokes.add(typing.type_query(texts[round % texts.len()]));
                if round.is_multiple_of(4) {
                    let call = Instant::now();
                    drop(Gadget::settings_action(self.bridge, "probe"));
                    actions.add(call.elapsed());
                }
                round += 1;
            }
            finished.store(true, std::sync::atomic::Ordering::Relaxed);
            watcher.join().expect("the watcher ends")
        });
        (started.elapsed(), keystrokes, actions, peak)
    }

    /// What the host does when the user picks a file: the copy is in
    /// place, the setting holds the record, the gadget hears the change.
    fn pick(&self, name: &str, size: u64, picked_at: i64) {
        let record = serde_json::json!({"name": name, "size": size, "picked_at": picked_at});
        self.store
            .set("gadgets.dictionary.data-file", record.clone());
        Gadget::setting_changed(self.bridge, "data-file", record);
    }

    fn remove_file(&self) {
        let record = serde_json::json!("");
        self.store
            .set("gadgets.dictionary.data-file", record.clone());
        Gadget::setting_changed(self.bridge, "data-file", record);
    }
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

/// The files of the database with their sizes, such as
/// `storage.sqlite3 96.1 MiB, storage.sqlite3-wal 0.0 MiB`.
fn store_files(database: &Path) -> String {
    let directory = database.parent().expect("the database has a directory");
    let stem = database
        .file_name()
        .expect("the database has a name")
        .to_string_lossy()
        .into_owned();
    let mut files: Vec<String> = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&stem))
        .filter_map(|entry| {
            let length = entry.metadata().ok()?.len();
            Some(format!(
                "{} {:.1} MiB",
                entry.file_name().to_string_lossy(),
                mib(length)
            ))
        })
        .collect();
    files.sort();
    files.join(", ")
}

/// What the database holds at one moment: the rows of every generation in
/// each table, the free pages and the size of the files. The connection
/// opens only once the gadget opened its stores, so the storage's memory
/// bound is installed already.
fn snapshot(database: &Path, label: &str) {
    let connection =
        rusqlite::Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("the database opens for reading");
    let pragma = |name: &str| -> i64 {
        connection
            .query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
            .expect("the pragma reads")
    };
    let mut generations = String::new();
    for table in ["entry", "term", "word"] {
        let mut statement = connection
            .prepare(&format!(
                "SELECT gen, COUNT(*) FROM {table} GROUP BY gen ORDER BY gen"
            ))
            .expect("the count prepares");
        let counts: Vec<String> = statement
            .query_map([], |row| {
                Ok(format!(
                    "gen {}: {}",
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?
                ))
            })
            .expect("the count runs")
            .map(|count| count.expect("a count reads"))
            .collect();
        generations.push_str(&format!("\n  {table}: [{}]", counts.join(", ")));
    }
    let page_size = pragma("page_size") as u64;
    println!(
        "-- snapshot {label}: files {:.1} MiB ({}), page_count {} ({:.1} MiB), freelist {} ({:.1} MiB){generations}",
        mib(store_bytes(database)),
        store_files(database),
        pragma("page_count"),
        mib(pragma("page_count") as u64 * page_size),
        pragma("freelist_count"),
        mib(pragma("freelist_count") as u64 * page_size),
    );
}

#[test]
#[ignore = "needs TORCHSNAP_DING_FILE and a release build of the dictionary gadget"]
fn measure_a_full_import_of_the_real_word_list() {
    let file = std::env::var("TORCHSNAP_DING_FILE").expect("TORCHSNAP_DING_FILE names the file");
    let _runtime = torchsnap_base::runtime::handle().enter();
    let data = tempfile::tempdir().expect("a data directory is made");
    let gadget_data = data.path().join("gadget-home").join("dictionary");
    let files = gadget_data.join("files");
    std::fs::create_dir_all(&files).expect("the files directory is made");
    let copy = files.join("data-file");
    std::fs::copy(&file, &copy).expect("the word list copies");
    let size = std::fs::metadata(&copy).expect("the copy exists").len();
    let name = Path::new(&file)
        .file_name()
        .expect("the file has a name")
        .to_string_lossy()
        .into_owned();

    let source_directory = tempfile::tempdir().expect("a source directory is made");
    let source = built_dictionary(source_directory.path());
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(data.path().join("settings.json"), Durability::Synced)
            .expect("settings open"),
    );
    let caps = provision(&source, data.path(), &gadget_data, &store);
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
        store: &store,
    };
    let mut typing = Typing::open(&bridge);

    // ---- first import ---------------------------------------
    measurement.pick(&name, size, 1);
    let (wall, keystrokes, actions, peak) = measurement.wait_for(&mut typing, &IMPORT_ENDS, 1);
    let steady = store_bytes(&database);
    snapshot(&database, "after the first import");
    println!("== first import\nwall {wall:?}");
    for line in measurement.messages("The dictionary import took") {
        println!("{line}");
    }
    println!("keystrokes during it: {}", keystrokes.describe());
    println!("settings actions during it: {}", actions.describe());
    println!(
        "store: {:.1} MiB after, {:.1} MiB at the peak",
        mib(steady),
        mib(peak)
    );
    assert_eq!(
        measurement.messages("The dictionary import finished").len(),
        1,
        "the import failed: {:?}",
        measurement.messages("The dictionary import ended")
    );

    // ---- keystrokes on the imported data --------------------
    println!("== keystrokes on the imported data (the whole round trip through the view)");
    for query in ["s", "a", "sc", "be", "sch", "ein", "run", "laufen"] {
        let mut times: Vec<Duration> = (0..7).map(|_| typing.type_query(query)).collect();
        times.sort();
        println!(
            "{query:>8}: min {:?}, median {:?}, max {:?}",
            times[0],
            times[times.len() / 2],
            times[times.len() - 1],
        );
    }

    // A new session shows the hits of the data in its first tree.
    typing.sessions.close(typing.session);
    let mut typing = Typing::open(&bridge);
    let (_, shown) = typing.type_and_see("laufen");
    assert!(
        format!("{shown:?}").contains("to run"),
        "a view opened after the import shows the hits of laufen"
    );

    // ---- re-import over the existing data -------------------
    let before = measurement.count_of(&IMPORT_ENDS);
    measurement.pick(&name, size, 2);
    let (wall, keystrokes, actions, peak) =
        measurement.wait_for(&mut typing, &IMPORT_ENDS, before + 1);
    let after = store_bytes(&database);
    snapshot(&database, "right after the re-import's end line");
    println!("== re-import over existing data\nwall {wall:?}");
    for line in measurement
        .messages("The dictionary import took")
        .iter()
        .skip(1)
    {
        println!("{line}");
    }
    println!(
        "keystrokes during it (the old data answers while the card shows): {}",
        keystrokes.describe()
    );
    println!("settings actions during it: {}", actions.describe());
    println!(
        "store: {:.1} MiB after, {:.1} MiB at the peak",
        mib(after),
        mib(peak)
    );
    assert_eq!(
        measurement.messages("The dictionary import finished").len(),
        2,
        "the re-import failed"
    );

    // ---- the gadget's own vacuum after the re-import --------
    // The gadget vacuums in a task of its own once the import ended; the
    // size is read after that task logged.
    let waited = Instant::now();
    while measurement.count_of(&["The dictionary file shrank", "Shrinking the dictionary"]) == 0 {
        assert!(
            waited.elapsed() < Duration::from_secs(60),
            "the gadget's vacuum did not end"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    println!(
        "== the gadget's vacuum ended {:?} after the import's end line",
        waited.elapsed()
    );
    snapshot(&database, "after the gadget's vacuum");
    typing.sessions.close(typing.session);
    Gadget::disable(&bridge);

    // ---- removal and its vacuum -----------------------------
    Gadget::enable(&bridge).expect("the gadget enables again");
    let mut typing = Typing::open(&bridge);
    measurement.remove_file();
    let (wall, _, _, _) = measurement.wait_for(&mut typing, &REMOVAL_ENDS, 1);
    println!(
        "== removal\nwall {wall:?}\nstore after the vacuum: {:.1} MiB",
        mib(store_bytes(&database))
    );
    for line in measurement.messages("The dictionary removal in detail") {
        println!("{line}");
    }
    Gadget::disable(&bridge);
}
