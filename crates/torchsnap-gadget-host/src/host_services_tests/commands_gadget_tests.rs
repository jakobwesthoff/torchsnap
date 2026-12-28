// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The built Torchsnap Commands gadget on a host: what running one of its
//! rows asks of the app, and a quit that reaches the gadget while its own
//! call still runs.
//!
//! The component comes from `target/bundled-gadgets/` or from
//! `cargo build --release` in `gadgets/`. With neither, a test skips
//! unless `TORCHSNAP_REQUIRE_GADGET_BUILDS=1`, which `just test` sets.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::super::*;
use super::support::*;
use torchsnap_base::console::Level;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_manifest::{EntryRef, ItemId};
use torchsnap_gadget_runtime::bridge::WasmGadgetBridge;
use torchsnap_gadget_runtime::runtime::{CachedComponent, Compiler, WasmRuntime};
use torchsnap_gadget_services::gadget_source::source::{
    ArchiveSource, DirectorySource, GadgetSource,
};
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

const ID: &str = "app-torchsnap-builtin-commands";

/// How long a test waits for what happens on another thread.
const WAIT: Duration = Duration::from_secs(60);

/// The built gadget, and the directory that keeps its files.
fn built_gadget() -> Option<(Arc<dyn GadgetSource + Send + Sync>, tempfile::TempDir)> {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files = tempfile::tempdir().expect("tempdir");
    let staged = repository.join(format!("target/bundled-gadgets/{ID}.torchsnap"));
    if staged.is_file() {
        let source = ArchiveSource::open(&staged).expect("the staged archive opens");
        return Some((Arc::new(source), files));
    }
    let wasm = repository.join("gadgets/target/wasm32-wasip2/release/commands_gadget.wasm");
    if !wasm.is_file() {
        assert!(
            std::env::var("TORCHSNAP_REQUIRE_GADGET_BUILDS").as_deref() != Ok("1"),
            "{ID} has no build. Run `just stage-bundled-gadgets`"
        );
        log::warn!("skipping a test that runs a gadget: {ID} has no build");
        return None;
    }
    std::fs::copy(
        repository.join(format!("gadgets/{ID}/manifest.toml")),
        files.path().join("manifest.toml"),
    )
    .expect("the manifest copies");
    std::fs::copy(&wasm, files.path().join("commands_gadget.wasm")).expect("the component copies");
    let source = DirectorySource::open(files.path()).expect("the gadget opens");
    Some((Arc::new(source), files))
}

struct Running {
    host: TestHost,
    services: Arc<torchsnap_gadget_services::host_api::host::testing::RecordingHost>,
    collector: torchsnap_base::console::Collector,
    store: Arc<dyn SettingsStore>,
    _files: tempfile::TempDir,
}

/// A started host that holds the gadget, registered as the loader
/// registers a WASM gadget.
fn running() -> Option<Running> {
    let (source, files) = built_gadget()?;
    let mut fixture = fixture();
    let (console, collector) = collecting_console();
    fixture.host.set_console(console.clone());
    let context = fixture.context();

    let manifest = source.manifest().clone();
    let requests = WasmGadgetBridge::cap_requests_from_manifest(&manifest, source.as_ref())
        .expect("the capability requests resolve");
    let runtime = Arc::new(WasmRuntime::new(Compiler::InProcess).expect("the runtime builds"));
    let wasm = source.read_wasm().expect("the component reads");
    let compile_cache = torchsnap_test_support::compile_cache::dir_for(&wasm, |dir| {
        let mut cached = CachedComponent::new(
            Arc::clone(&runtime),
            console.clone(),
            Arc::clone(&source),
            dir.to_path_buf(),
        );
        // A gadget that does not compile fails where it registers.
        drop(cached.acquire());
    });
    let data = fixture.dir.path().join("data");
    fixture
        .host
        .register_with_caps::<WasmGadgetBridge, _>(
            &gid(ID),
            requests,
            &context,
            Some(source.root_path()),
            |caps| {
                WasmGadgetBridge::new(
                    manifest,
                    Arc::clone(&runtime),
                    console,
                    Arc::clone(&source),
                    &data,
                    compile_cache,
                    caps,
                )
            },
            GadgetSourceKind::System,
        )
        .expect("the gadget registers");

    fixture.host.initialize_and_start();
    let services = Arc::clone(&fixture.services);
    let store = Arc::clone(&fixture.store);
    let host = TestHost {
        host: Arc::new(fixture.host),
        dir: fixture.dir,
    };
    host.start_gadgets();
    Some(Running {
        host,
        services,
        collector,
        store,
        _files: files,
    })
}

/// Searches until the gadget, which starts in the background, answers
/// with its row `item`.
fn row(host: &GadgetHost, query: &str, item: &str) -> EntryRef {
    let started = Instant::now();
    loop {
        let (sink, received, _arrived) = collecting_sink();
        torchsnap_base::runtime::block_on(host.search(query, sink));
        let found = received
            .lock()
            .expect("not poisoned")
            .iter()
            .any(|message| {
                matches!(message, SearchMessage::SearchResults { entries, .. }
                    if entries.iter().any(|entry| entry.inner.id.as_str() == item))
            });
        if found {
            return EntryRef::new(gid(ID), ItemId::new(item));
        }
        assert!(started.elapsed() < WAIT, "no row {item} for {query:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn run_row(host: &GadgetHost, entry: &EntryRef) -> Vec<Effect> {
    let stamp = UserStamp {
        value: 1,
        user_event_at: Instant::now(),
    };
    host.execute(entry, Slot::Primary, Some(stamp))
        .expect("the row runs")
}

fn errors(collector: &torchsnap_base::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| record.level == Level::Error)
        .map(|record| record.message.clone())
        .collect()
}

#[test]
fn each_row_of_the_built_gadget_asks_the_app_for_its_command_and_dismisses() {
    let Some(running) = running() else {
        return;
    };
    let rows = [
        ("settings", "settings", "show_settings None"),
        ("updates", "check-for-updates", "check_for_updates"),
        ("developer", "devtools", "show_devtools"),
        ("quit", "quit", "quit"),
    ];
    for (query, item, call) in rows {
        let entry = row(&running.host, query, item);

        assert_eq!(run_row(&running.host, &entry), [Effect::Dismiss], "{item}");

        assert_eq!(
            running.services.calls().last().map(String::as_str),
            Some(call),
            "{item}"
        );
    }
    assert_eq!(errors(&running.collector), Vec::<String>::new());
    running.host.disable_all();
}

#[test]
fn a_quit_that_arrives_while_the_quit_row_still_runs_neither_hangs_nor_crashes() {
    let Some(running) = running() else {
        return;
    };
    let entry = row(&running.host, "quit", "quit");

    // The app posts its quit to the main thread, which turns the gadgets
    // off while this call may still run. The hook holds the call open
    // until the turn-off has had time to reach the gadget.
    let host = Arc::clone(&running.host.host);
    let (done_sender, done) = std::sync::mpsc::channel();
    let done = Arc::new(Mutex::new(done));
    let while_running = Arc::clone(&done);
    *running.services.on_quit.lock().expect("not poisoned") = Some(Box::new(move || {
        let host = Arc::clone(&host);
        let done_sender = done_sender.clone();
        std::thread::spawn(move || {
            host.disable_all();
            torchsnap_base::best_effort::discard(
                done_sender.send(()),
                "the test gave up waiting and dropped the receiver",
            );
        });
        let early = while_running
            .lock()
            .expect("not poisoned")
            .recv_timeout(Duration::from_millis(500));
        assert_eq!(
            early,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout),
            "the quit waits for the running call"
        );
    }));

    let stamp = UserStamp {
        value: 1,
        user_event_at: Instant::now(),
    };
    let answer = running.host.execute(&entry, Slot::Primary, Some(stamp));

    // The turn-off closes the gadget's lane, so the row's caller is told
    // so. The app has closed its windows by then, so nobody reads it.
    assert_eq!(
        answer.map_err(|error| error.to_string()),
        Err("the gadget was turned off".to_owned())
    );
    assert_eq!(running.services.calls(), ["quit"]);
    done.lock()
        .expect("not poisoned")
        .recv_timeout(WAIT)
        .expect("the quit ends once the call returned");
    assert_eq!(errors(&running.collector), Vec::<String>::new());
    let status = running.host.status().borrow().get(&gid(ID)).cloned();
    assert_eq!(status.and_then(|status| status.crash), None);
    assert_ne!(
        running.store.get(&format!("enabled.{ID}")),
        Some(serde_json::json!(false)),
        "a crash would switch the gadget off"
    );
}
