// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A WASM gadget on a host: a built gadget of the repository, or a test
//! component of the runtime's fixtures.
//!
//! A built gadget comes from `target/bundled-gadgets/` or from
//! `cargo build --release` in `gadgets/`. With neither, a test skips
//! unless `TORCHSNAP_REQUIRE_GADGET_BUILDS=1`, which `just test` sets. The
//! fixture components are tracked, so a test that runs one never skips.

use std::path::Path;
use std::time::{Duration, Instant};

use super::support::*;
use crate::GadgetHost;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use torchsnap_base::console::Level;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_base::settings::keys::GlobalShortcut;
use torchsnap_base::settings::keys::SettingKey as _;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_manifest::{EntryRef, ItemId};
use torchsnap_gadget_runtime::bridge::WasmGadgetBridge;
use torchsnap_gadget_runtime::runtime::{CachedComponent, Compiler, WasmRuntime};
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::gadget_source::source::{
    ArchiveSource, DirectorySource, GadgetSource,
};
use torchsnap_gadget_services::host_api::commands::types::ActionOutcome;
use torchsnap_gadget_services::host_api::commands::types::{ActionAnswer, SearchMessage};
use torchsnap_gadget_services::host_api::gadget_contract::Gadget;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

/// The gadget a test runs: its id and the file name of its component.
#[derive(Clone, Copy)]
pub(super) struct Built {
    pub(super) id: &'static str,
    pub(super) wasm: &'static str,
}

/// How long a test waits for what happens on another thread.
pub(super) const WAIT: Duration = Duration::from_secs(60);

/// The built gadget, and the directory that keeps its files.
fn source_of(
    Built { id, wasm: file }: Built,
) -> Option<(Arc<dyn GadgetSource + Send + Sync>, tempfile::TempDir)> {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files = tempfile::tempdir().expect("tempdir");
    let staged = repository.join(format!("target/bundled-gadgets/{id}.torchsnap"));
    if staged.is_file() {
        let source = ArchiveSource::open(&staged).expect("the staged archive opens");
        return Some((Arc::new(source), files));
    }
    let wasm = repository.join(format!("gadgets/target/wasm32-wasip2/release/{file}"));
    if !wasm.is_file() {
        assert!(
            std::env::var("TORCHSNAP_REQUIRE_GADGET_BUILDS").as_deref() != Ok("1"),
            "{id} has no build. Run `just stage-bundled-gadgets`"
        );
        log::warn!("skipping a test that runs a gadget: {id} has no build");
        return None;
    }
    std::fs::copy(
        repository.join(format!("gadgets/{id}/manifest.toml")),
        files.path().join("manifest.toml"),
    )
    .expect("the manifest copies");
    std::fs::copy(&wasm, files.path().join(file)).expect("the component copies");
    let source = DirectorySource::open(files.path()).expect("the gadget opens");
    Some((Arc::new(source), files))
}

pub(super) struct Running {
    pub(super) host: TestHost,
    pub(super) services: Arc<torchsnap_gadget_services::host_api::host::testing::RecordingHost>,
    pub(super) collector: torchsnap_base::console::Collector,
    _files: tempfile::TempDir,
}

/// A fixture whose host holds `gadget`, registered as the loader registers
/// a WASM gadget, with its collector and the directory of its files.
pub(super) fn registered(
    gadget: Built,
) -> Option<(
    Fixture,
    torchsnap_base::console::Collector,
    tempfile::TempDir,
)> {
    let (source, files) = source_of(gadget)?;
    let (fixture, collector) = registered_from(source);
    Some((fixture, collector, files))
}

/// The source of the test component in the runtime's fixture folder `name`.
pub(super) fn fixture_source(name: &str) -> Arc<dyn GadgetSource + Send + Sync> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../torchsnap-gadget-runtime/tests/fixtures")
        .join(name);
    Arc::new(DirectorySource::open(&folder).expect("the fixture opens"))
}

/// A fixture whose host holds the WASM gadget of `source` and nothing else,
/// with its collector.
pub(super) fn registered_from(
    source: Arc<dyn GadgetSource + Send + Sync>,
) -> (Fixture, torchsnap_base::console::Collector) {
    let (mut fixture, collector) = collecting_fixture();
    register_on(&mut fixture, source);
    (fixture, collector)
}

/// A fixture without gadgets whose host writes to the returned collector.
pub(super) fn collecting_fixture() -> (Fixture, torchsnap_base::console::Collector) {
    let mut fixture = fixture();
    // The app stores a global shortcut at its first start, and a host
    // without one warns that it is missing.
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
    let (console, collector) = collecting_console();
    fixture.host.set_console(console);
    (fixture, collector)
}

/// Registers the WASM gadget of `source` on the fixture's host, as the
/// loader registers one.
pub(super) fn register_on(fixture: &mut Fixture, source: Arc<dyn GadgetSource + Send + Sync>) {
    let console = fixture.host.console().clone();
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
    fixture
        .host
        .register_with_caps::<WasmGadgetBridge, _>(
            &manifest.gadget.id.clone(),
            requests,
            &context,
            Some(source.root_path()),
            |caps, links| {
                WasmGadgetBridge::new(
                    manifest,
                    Arc::clone(&runtime),
                    links,
                    Arc::clone(&source),
                    compile_cache,
                    caps,
                )
            },
            GadgetSourceKind::System,
        )
        .expect("the gadget registers");
}

/// A started host that holds `gadget`.
pub(super) fn running(gadget: Built) -> Option<Running> {
    let (mut fixture, collector, files) = registered(gadget)?;
    fixture.host.initialize_and_start();
    let services = Arc::clone(&fixture.services);
    let host = TestHost {
        host: Arc::new(fixture.host),
        dir: fixture.dir,
    };
    host.start_gadgets();
    wait_until_started(&host, gadget);
    Some(Running {
        host,
        services,
        collector,
        _files: files,
    })
}

/// Waits until `gadget`, which starts in the background, runs, and panics
/// with the host's reason as soon as the host refuses it. While a gadget API
/// is in development, its interface changes under one version, so the version
/// in the manifest does not tell a stale build.
fn wait_until_started(host: &GadgetHost, gadget: Built) {
    let id = gid(gadget.id);
    let slot = host
        .slots
        .iter()
        .find(|slot| slot.gadget.id() == &id)
        .expect("the gadget is registered");
    let started = Instant::now();
    while !slot.running.load(Ordering::SeqCst) {
        if let Some(reason) = host.status.enable_failures().get(gadget.id) {
            panic!(
                "{id} did not start: {reason}. Its build may be older than the host. \
                 Run `just build-gadgets stage-bundled-gadgets`"
            );
        }
        assert!(started.elapsed() < WAIT, "{id} did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Searches until the gadget, which starts in the background, answers
/// with its row `item`.
pub(super) fn row(host: &GadgetHost, gadget: Built, query: &str, item: &str) -> EntryRef {
    wait_until_started(host, gadget);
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
                    if (0..entries.len()).any(|at| entries.row(at).id.as_str() == item))
            });
        if found {
            return EntryRef::new(gid(gadget.id), ItemId::new(item));
        }
        assert!(started.elapsed() < WAIT, "no row {item} for {query:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn run_row(host: &GadgetHost, entry: &EntryRef) -> ActionAnswer {
    let stamp = UserStamp {
        value: 1,
        user_event_at: Instant::now(),
    };
    host.execute(entry, Slot::Primary, Some(stamp))
        .expect("the row runs")
}

/// The warnings and errors of the run.
pub(super) fn problems(collector: &torchsnap_base::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| record.level >= Level::Warn)
        .map(|record| record.message.clone())
        .collect()
}

/// A gadget whose start fails, as a built one does that the host refuses.
struct RefusedGadget(torchsnap_gadget_manifest::GadgetId);

impl Gadget for RefusedGadget {
    fn id(&self) -> &torchsnap_gadget_manifest::GadgetId {
        &self.0
    }

    fn enable(&self) -> anyhow::Result<()> {
        anyhow::bail!("an export has the wrong type")
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        unreachable!("the gadget never runs")
    }
}

#[test]
#[should_panic(
    expected = "refused did not start: an export has the wrong type. Its build may be older"
)]
fn a_wait_for_a_gadget_the_host_refuses_ends_with_the_reason() {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(RefusedGadget(gid("refused"))));
    fixture.host.initialize_and_start();
    let host = Arc::new(fixture.host);
    host.start_gadgets();

    wait_until_started(
        &host,
        Built {
            id: "refused",
            wasm: "refused.wasm",
        },
    );
}
