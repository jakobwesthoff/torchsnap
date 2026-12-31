// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The helpers and doubles that several modules of these tests share.

use super::super::*;
use crate::runtime::WasmRuntime;
use crate::runtime::lane::{Event, Queued};
use crate::runtime::requests::Stamp;
use torchsnap_base::console::testing::{collecting_console, quiet_console};
use torchsnap_gadget_services::gadget_source::source::DirectorySource;
use torchsnap_gadget_services::host_api::clipboard::ClipContent;
use torchsnap_gadget_ui::Effect;

/// An enabled bridge over the fixture `fixture`.
pub(super) fn enabled_bridge(fixture: &str, dir: &std::path::Path) -> WasmGadgetBridge {
    let bridge = test_bridge(fixture, dir).expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");
    bridge
}

/// Collects what the host would send to the launcher.
/// A gadget id, the stamp value and the effects one `apply` carried.
pub(super) type Applied = (
    String,
    Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    Vec<Effect>,
);

pub(super) struct RecordingSink(pub(super) Mutex<std::sync::mpsc::Sender<Applied>>);

impl torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink for RecordingSink {
    fn apply(
        &self,
        gadget_id: &GadgetId,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
        effects: Vec<Effect>,
    ) {
        self.0
            .lock()
            .expect("the sink lock is never poisoned")
            .send((gadget_id.to_string(), stamp, effects))
            .expect("the test listens");
    }

    fn catalog_changed(&self) {}
}

/// Links that no host listens to, for a bridge over `source` whose records
/// go to `console`.
pub(in crate::bridge) fn unheard_links(
    source: &Arc<dyn GadgetSource + Send + Sync>,
    console: Log,
) -> HostLinks {
    HostLinks::unheard(&source.manifest().gadget.id, console)
}

/// A sink for a bridge's links, and what reaches it.
pub(super) fn recording_sink() -> (
    Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>,
    std::sync::mpsc::Receiver<Applied>,
) {
    let (sender, applied) = std::sync::mpsc::channel();
    (Arc::new(RecordingSink(Mutex::new(sender))), applied)
}

/// A crash hook that turns the gadget off, and the causes it hears.
pub(super) fn recording_hook() -> (
    torchsnap_gadget_services::host_api::gadget_contract::CrashHook,
    Causes,
) {
    let causes = Causes::default();
    let heard = Arc::clone(&causes);
    let hook = Arc::new(move |cause, _op| {
        heard.lock().expect("not poisoned").push(cause);
        true
    });
    (hook, causes)
}

pub(super) fn async_bridge(
    dir: &std::path::Path,
) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
    async_bridge_in(dir, quiet_console())
}

pub(super) fn async_bridge_in(
    dir: &std::path::Path,
    context: Log,
) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
    let (bridge, receiver) = async_bridge_edited(dir, context, |_| {});
    // The fixture's boot task asks for a refresh with the first update;
    // a test looks at what comes after it.
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the first update hands over the refresh of the boot task");
    (bridge, receiver)
}

/// An action event for a direct call into an instance.
pub(super) fn act(command: &str) -> Queued {
    Queued {
        event: Event::Action(command.to_owned()),
        stamp: None,
    }
}

pub(super) fn sleep_refresh(stamp: Option<Stamp>) -> Queued {
    Queued {
        event: Event::Action(serde_json::json!({ "Do": "sleep-refresh" }).to_string()),
        stamp,
    }
}

/// The rows of the fixture's log once its lane has run everything queued.
pub(super) fn log_after_idle(bridge: &WasmGadgetBridge) -> Vec<String> {
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(
        lane.wait_idle(std::time::Duration::from_secs(10)),
        "the lane runs what was queued"
    );
    let tree = lane
        .run_stats("log", std::time::Duration::from_secs(10))
        .expect("the log answers");
    crate::test_trees::stat_values(&tree.into())
}

/// The bridge over the async fixture, enabled, with `edit` applied to
/// its manifest first, and the sink's receiver. Nothing of what the
/// gadget did while it started is taken from the receiver.
pub(super) fn async_bridge_edited(
    dir: &std::path::Path,
    context: Log,
    edit: impl FnOnce(&mut torchsnap_gadget_manifest::Manifest),
) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
    async_bridge_with_settings(dir, context, edit, None)
}

/// [`async_bridge_edited`] whose gadget reads `settings`.
pub(super) fn async_bridge_with_settings(
    dir: &std::path::Path,
    context: Log,
    edit: impl FnOnce(&mut torchsnap_gadget_manifest::Manifest),
    settings: Option<Arc<torchsnap_gadget_services::caps::SettingsCap>>,
) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
    let notifier = torchsnap_base::settings::notifier::SettingsNotifier::new();
    let service =
        torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService::new(
            dir.join("metadata"),
            &notifier,
            30,
        )
        .expect("construct the metadata service");
    let caps = Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        website_metadata: Some(Arc::new(
            torchsnap_gadget_services::caps::WebsiteMetadataCap::new(Arc::new(service)),
        )),
        http: Some(Arc::new(
            torchsnap_gadget_services::caps::HttpCap::open_to_private_addresses(vec!["*".into()]),
        )),
        settings,
        ..test_caps_inner()
    });
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(std::path::Path::new(FIXTURE_ROOT).join("async-gadget"))
            .expect("open the fixture"),
    );
    let mut manifest = source.manifest().clone();
    edit(&mut manifest);
    let compile_cache = shared_compile_cache(&source);
    let (effects, receiver) = recording_sink();
    let links = HostLinks {
        effects,
        ..unheard_links(&source, context)
    };
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        links,
        source,
        dir,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");
    (bridge, receiver)
}

/// The requests fixture `fixture`, enabled, with an http cap open to
/// every origin and a sink that records what the gadget's background
/// calls ask the host to do.
pub(super) fn requests_bridge(
    fixture: &str,
    dir: &std::path::Path,
    context: Log,
) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
    requests_bridge_with_clipboard(fixture, dir, context, |_| {})
}

/// [`requests_bridge`] with a clipboard that hands each write to `written`.
pub(super) fn requests_bridge_with_clipboard(
    fixture: &str,
    dir: &std::path::Path,
    context: Log,
    written: impl Fn(Vec<ClipContent>) + Send + Sync + 'static,
) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
    let caps = Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        clipboard: Some(Arc::new(
            torchsnap_gadget_services::caps::ClipboardCap::new(Box::new(move |contents, _| {
                written(contents);
                Ok(())
            })),
        )),
        http: Some(Arc::new(
            torchsnap_gadget_services::caps::HttpCap::open_to_private_addresses(vec!["*".into()]),
        )),
        ..test_caps_inner()
    });
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(std::path::Path::new(FIXTURE_ROOT).join(fixture))
            .expect("open the fixture"),
    );
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    let (effects, receiver) = recording_sink();
    let links = HostLinks {
        effects,
        ..unheard_links(&source, context)
    };
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        links,
        source,
        dir,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");
    (bridge, receiver)
}

/// What is left of a gadget whose enable failed after its guest started.
pub(super) fn assert_start_undone(bridge: &WasmGadgetBridge) {
    assert!(!bridge.instance_is_some(), "the instance is gone");
    assert!(bridge.lane().is_none(), "the lane is gone");
}

/// [`test_bridge`] with a console the test reads.
pub(super) fn test_bridge_collecting(
    fixture: &str,
    app_data_dir: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    test_bridge_collecting_linked(fixture, app_data_dir, |links| links)
}

/// [`test_bridge_collecting`] with `change` applied to the bridge's links.
pub(super) fn test_bridge_collecting_linked(
    fixture: &str,
    app_data_dir: &std::path::Path,
    change: impl FnOnce(HostLinks) -> HostLinks,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(std::path::Path::new(FIXTURE_ROOT).join(fixture))
            .expect("open the fixture"),
    );
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let links = change(unheard_links(&source, context));
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        links,
        source,
        app_data_dir,
        compile_cache,
        test_caps(),
    )
    .expect("bridge construction");
    (bridge, collector)
}

/// How often the host called the guest's `disable`, whether it ran or
/// failed: either way the call writes a record about it.
pub(super) fn guest_disables(collector: &torchsnap_base::console::Collector) -> usize {
    collector
        .records()
        .iter()
        .filter(|record| record.message.contains("isabled"))
        .count()
}

// ----- view sessions through the lane --------------------------

pub(in crate::bridge) type Views =
    tokio::sync::mpsc::UnboundedReceiver<torchsnap_gadget_services::host_api::views::ViewMessage>;

/// The next message of a session, waited for on the lane's thread.
pub(in crate::bridge) fn next_view_message(
    received: &mut Views,
) -> torchsnap_gadget_services::host_api::views::ViewMessage {
    torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), received.recv())
            .await
            .expect("a message comes")
            .expect("the lane keeps the channel open")
    })
}

pub(in crate::bridge) fn item_keys(
    message: &torchsnap_gadget_services::host_api::views::ViewMessage,
) -> Vec<String> {
    let torchsnap_gadget_services::host_api::views::ViewMessage::Update {
        tree: Some(tree), ..
    } = message
    else {
        panic!("an update with a tree, got {message:?}");
    };
    crate::test_trees::item_keys(&tree.tree)
}

pub(super) fn open_list(
    bridge: &WasmGadgetBridge,
) -> (torchsnap_gadget_services::host_api::views::SessionId, Views) {
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    let id = Gadget::view_sessions(bridge)
        .expect("an enabled gadget has sessions")
        .open(
            torchsnap_gadget_services::host_api::views::OpenView {
                surface: Default::default(),
                view: "list".into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("opens");
    let first = next_view_message(&mut received);
    assert_eq!(item_keys(&first), ["milk", "bread"]);
    (id, received)
}

/// The views fixture on a runtime under `limits`, enabled.
pub(super) fn views_bridge_under(
    tmp: &std::path::Path,
    limits: crate::runtime::limits::GuestLimits,
) -> Arc<WasmGadgetBridge> {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("views-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
        unheard_links(&source, quiet_console()),
        source,
        tmp,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    Arc::new(bridge)
}

/// Runs the fixture's action `mode` and waits for its answer.
pub(super) fn do_mode(bridge: &WasmGadgetBridge, mode: &str) {
    Gadget::execute(bridge, &serde_json::json!({ "Do": mode }).to_string(), None)
        .expect("the fixture takes the mode");
}

/// A bridge over `fixture` whose manifest `edit` changed, for a
/// manifest that declares more than the component exports.
pub(super) fn bridge_with_manifest(
    fixture: &str,
    dir: &std::path::Path,
    edit: impl FnOnce(&mut Manifest),
) -> WasmGadgetBridge {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let mut manifest = source.manifest().clone();
    edit(&mut manifest);
    let compile_cache = shared_compile_cache(&source);
    WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, quiet_console()),
        source,
        dir,
        compile_cache,
        test_caps(),
    )
    .expect("bridge construction")
}

/// An enabled bridge over `fixture` and the collector that holds its
/// records.
pub(super) fn collecting_bridge(
    fixture: &str,
    dir: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    collecting_bridge_with(fixture, dir, test_caps())
}

/// `collecting_bridge` with the capabilities `caps`.
pub(super) fn collecting_bridge_with(
    fixture: &str,
    dir: &std::path::Path,
    caps: Arc<torchsnap_gadget_services::caps::ProvisionedCaps>,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, context),
        source,
        dir,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");
    (bridge, collector)
}

/// What the minimal gadget answers when it is asked.
pub(super) fn answered(response: &Option<GadgetResponse>) -> bool {
    matches!(
        response,
        Some(GadgetResponse::WithInline {
            inline: torchsnap_gadget_services::host_api::commands::types::InlineAnswer::None,
            results: None,
        })
    )
}

pub(super) fn request_thread(number: u64) -> torchsnap_base::console::ThreadKey {
    torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Request, number)
}

/// The fixture that traps in any call on demand, enabled once.
pub(super) fn enabled_trapping_calls(
    tmp: &std::path::Path,
) -> (WasmGadgetBridge, Arc<WasmGadgetInstance>) {
    enabled_trapping_calls_linked(tmp, |links| links)
}

/// [`enabled_trapping_calls`] with `change` applied to the bridge's links.
pub(super) fn enabled_trapping_calls_linked(
    tmp: &std::path::Path,
    change: impl FnOnce(HostLinks) -> HostLinks,
) -> (WasmGadgetBridge, Arc<WasmGadgetInstance>) {
    let bridge = test_bridge_linked("trapping-calls-gadget", tmp, change).expect("bridge");
    bridge.enable().expect("the fixture enables");
    let instance = bridge
        .current_instance()
        .expect("enabled gadget has an instance");
    (bridge, instance)
}

// =========================================================
// Building and enabling a bridge
// =========================================================

/// The probe of a bridge in a test: a start that reaches a window runs
/// the hook the test set there.
#[derive(Default)]
pub(super) struct TestProbe {
    pub(super) before_instance: Mutex<Option<BridgeHook>>,
    pub(super) before_database: Mutex<Option<BridgeHook>>,
    pub(super) instantiating: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    pub(super) after_guest_start: Mutex<Option<BridgeHook>>,
    pub(super) after_start: Mutex<Option<BridgeHook>>,
    pub(super) search_registered: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// The request table of every instance the bridge built, kept so a
    /// test can look into one after its start failed and the lane is gone.
    pub(super) built_tables: Mutex<Vec<Arc<RequestTable>>>,
}

pub(super) type BridgeHook = Box<dyn Fn(&WasmGadgetBridge) + Send + Sync>;

pub(super) fn run_bridge_hook(hook: &Mutex<Option<BridgeHook>>, bridge: &WasmGadgetBridge) {
    if let Some(hook) = &*hook.lock().expect("not poisoned") {
        hook(bridge);
    }
}

pub(super) fn run_hook(hook: &Mutex<Option<Box<dyn Fn() + Send + Sync>>>) {
    if let Some(hook) = &*hook.lock().expect("not poisoned") {
        hook();
    }
}

impl StartProbe for TestProbe {
    fn before_instance(&self, bridge: &WasmGadgetBridge) {
        run_bridge_hook(&self.before_instance, bridge);
    }

    fn before_database(&self, bridge: &WasmGadgetBridge) {
        run_bridge_hook(&self.before_database, bridge);
    }

    fn instantiating(&self) {
        run_hook(&self.instantiating);
    }

    fn instance_built(&self, requests: &Arc<RequestTable>) {
        self.built_tables
            .lock()
            .expect("not poisoned")
            .push(Arc::clone(requests));
    }

    fn after_guest_start(&self, bridge: &WasmGadgetBridge) {
        run_bridge_hook(&self.after_guest_start, bridge);
    }

    fn after_start(&self, bridge: &WasmGadgetBridge) {
        run_bridge_hook(&self.after_start, bridge);
    }

    fn search_registered(&self) {
        run_hook(&self.search_registered);
    }
}

/// `bridge` with a [`TestProbe`] installed, and the probe.
pub(super) fn probed(bridge: WasmGadgetBridge) -> (WasmGadgetBridge, Arc<TestProbe>) {
    let probe = Arc::new(TestProbe::default());
    (bridge.with_start_probe(Arc::clone(&probe) as _), probe)
}

pub(in crate::bridge) const FIXTURE_ROOT: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

pub(super) fn test_runtime() -> Arc<WasmRuntime> {
    WasmRuntime::new(crate::runtime::Compiler::InProcess).expect("runtime construction succeeds")
}

/// The compile cache of the gadget `source` holds, shared by every test
/// that builds a bridge over this content, and compiled before the first
/// of them gets it. A bridge of a test would otherwise compile the fixture
/// into a temporary directory and write the compiled file again each time.
/// The tests of `CachedComponent` keep a directory of their own.
pub(in crate::bridge) fn shared_compile_cache(
    source: &Arc<dyn GadgetSource + Send + Sync>,
) -> std::path::PathBuf {
    let wasm = source.read_wasm().unwrap_or_default();
    torchsnap_test_support::compile_cache::dir_for(&wasm, |dir| {
        let mut cached = CachedComponent::new(
            test_runtime(),
            quiet_console(),
            Arc::clone(source),
            dir.to_path_buf(),
        );
        // A gadget that does not compile fails in the test that enables it.
        drop(cached.acquire());
    })
}

pub(super) fn test_caps() -> Arc<torchsnap_gadget_services::caps::ProvisionedCaps> {
    Arc::new(test_caps_inner())
}

/// Build a bridge from a committed fixture directory.
/// Uses a fresh tempdir for `app_data_dir` so SQL
/// storage can open without clobbering real files.
pub(super) fn test_bridge(
    fixture: &str,
    app_data_dir: &std::path::Path,
) -> anyhow::Result<WasmGadgetBridge> {
    test_bridge_linked(fixture, app_data_dir, |links| links)
}

/// [`test_bridge`] with `change` applied to the bridge's links.
pub(super) fn test_bridge_linked(
    fixture: &str,
    app_data_dir: &std::path::Path,
    change: impl FnOnce(HostLinks) -> HostLinks,
) -> anyhow::Result<WasmGadgetBridge> {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(&fixture_path)
            .with_context(|| format!("open fixture `{fixture}`"))?,
    );
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    let links = change(unheard_links(&source, quiet_console()));
    WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        links,
        source,
        app_data_dir,
        compile_cache,
        test_caps(),
    )
}

pub(super) fn test_caps_with_sql(
    sql_storage: Option<Arc<torchsnap_gadget_services::caps::SqlStorageCap>>,
) -> Arc<torchsnap_gadget_services::caps::ProvisionedCaps> {
    Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        sql_storage,
        ..test_caps_inner()
    })
}

pub(in crate::bridge) fn test_caps_inner() -> torchsnap_gadget_services::caps::ProvisionedCaps {
    torchsnap_gadget_services::caps::ProvisionedCaps {
        opener: Some(Arc::new(
            torchsnap_gadget_services::caps::OpenerCap::from_closures(
                torchsnap_gadget_manifest::permissions::OpenerPermissionsDef {
                    schemes: vec![],
                    open_path: false,
                    reveal_path: false,
                },
                Box::new(|_, _| Ok(())),
                Box::new(|_, _| Ok(())),
                Box::new(|_, _| Ok(())),
            ),
        )),
        http: Some(Arc::new(torchsnap_gadget_services::caps::HttpCap::new(
            vec![],
        ))),
        command: Some(Arc::new(
            torchsnap_gadget_services::caps::CommandCap::from_compiled_rules(
                Vec::new(),
                std::env::temp_dir(),
            ),
        )),
        clipboard: Some(Arc::new(
            torchsnap_gadget_services::caps::ClipboardCap::new(Box::new(|_, _| Ok(()))),
        )),
        ..Default::default()
    }
}

/// A bridge over the minimal fixture's component whose manifest has
/// `extra_toml` appended, for manifest sections the fixture itself
/// does not declare.
pub(super) fn bridge_with_manifest_extra(
    extra_toml: &str,
    app_data_dir: &std::path::Path,
) -> WasmGadgetBridge {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget");
    let fixture_manifest = std::fs::read_to_string(fixture_path.join("manifest.toml"))
        .expect("fixture manifest is readable");
    let manifest =
        torchsnap_gadget_manifest::Manifest::parse(&format!("{fixture_manifest}\n{extra_toml}"))
            .expect("extended manifest parses");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let compile_cache = shared_compile_cache(&source);
    WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, quiet_console()),
        source,
        app_data_dir,
        compile_cache,
        test_caps(),
    )
    .expect("bridge construction")
}

/// The messages of the records of `collector` at warn level.
pub(super) fn warnings(collector: &torchsnap_base::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| record.level == torchsnap_base::console::Level::Warn)
        .map(|record| record.message.clone())
        .collect()
}

// =========================================================
// A crashed gadget turns itself off
// =========================================================

/// Causes the crash hook was called with.
pub(super) type Causes = Arc<Mutex<Vec<String>>>;

// =========================================================
// A gadget that runs past its time limit
// =========================================================

/// Runs `work` on its own thread and gives it ten seconds, so a call
/// that nothing stops fails its test and does not hang the run.
pub(in crate::bridge) fn finishes_within_ten_seconds(work: impl FnOnce() + Send + 'static) {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        work();
        torchsnap_base::best_effort::discard(
            sender.send(()),
            "the test gave up waiting and dropped the receiver",
        );
    });
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the call did not return in time");
}

/// The bounds fixture under the default limits, enabled, whose disable
/// waits 200 ms for a running call before it cuts it, with the records
/// it writes and the causes a crash hook hears.
pub(super) fn cutting_bridge(
    tmp: &std::path::Path,
) -> (
    Arc<WasmGadgetBridge>,
    torchsnap_base::console::Collector,
    Causes,
) {
    cutting_bridge_under(tmp, test_runtime())
}

/// [`cutting_bridge`] on `runtime`.
pub(super) fn cutting_bridge_under(
    tmp: &std::path::Path,
    runtime: Arc<WasmRuntime>,
) -> (
    Arc<WasmGadgetBridge>,
    torchsnap_base::console::Collector,
    Causes,
) {
    cutting_bridge_configured(tmp, runtime, |bridge| bridge)
}

/// [`cutting_bridge_under`] with `configure` applied to the bridge before
/// it is enabled, for settings the enable reads, such as the lane's.
pub(super) fn cutting_bridge_configured(
    tmp: &std::path::Path,
    runtime: Arc<WasmRuntime>,
    configure: impl FnOnce(WasmGadgetBridge) -> WasmGadgetBridge,
) -> (
    Arc<WasmGadgetBridge>,
    torchsnap_base::console::Collector,
    Causes,
) {
    cutting_bridge_linked(tmp, runtime, configure, |links| links)
}

/// [`cutting_bridge_configured`] with `change` applied to the bridge's
/// links.
pub(super) fn cutting_bridge_linked(
    tmp: &std::path::Path,
    runtime: Arc<WasmRuntime>,
    configure: impl FnOnce(WasmGadgetBridge) -> WasmGadgetBridge,
    change: impl FnOnce(HostLinks) -> HostLinks,
) -> (
    Arc<WasmGadgetBridge>,
    torchsnap_base::console::Collector,
    Causes,
) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("bounds-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let (crash_hook, causes) = recording_hook();
    let links = change(HostLinks {
        crash_hook,
        ..unheard_links(&source, context)
    });
    let bridge = WasmGadgetBridge::new(
        manifest,
        runtime,
        links,
        source,
        tmp,
        compile_cache,
        test_caps(),
    )
    .expect("bridge")
    .with_teardown_times(
        std::time::Duration::from_millis(200),
        std::time::Duration::from_secs(1),
    );
    let bridge = configure(bridge);
    bridge.enable().expect("the fixture enables");
    (Arc::new(bridge), collector, causes)
}

// =========================================================
// The published catalog
// =========================================================

/// [`catalog_bridge`] whose probe the test holds, set before its first
/// start.
pub(super) fn catalog_bridge_probed(
    tmp: &std::path::Path,
) -> (
    WasmGadgetBridge,
    torchsnap_base::console::Collector,
    Arc<TestProbe>,
) {
    catalog_bridge_linked(tmp, |links| links)
}

/// [`catalog_bridge_probed`] with `change` applied to the bridge's links.
pub(super) fn catalog_bridge_linked(
    tmp: &std::path::Path,
    change: impl FnOnce(HostLinks) -> HostLinks,
) -> (
    WasmGadgetBridge,
    torchsnap_base::console::Collector,
    Arc<TestProbe>,
) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("catalog-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let links = change(unheard_links(&source, context));
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        links,
        source,
        tmp,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    let (bridge, probe) = probed(bridge);
    Gadget::enable(&bridge).expect("the fixture enables");
    (bridge, collector, probe)
}

/// A bounds-gadget bridge whose lane runs a looping action, with the busy
/// times scaled down to `busy`. Returns once the call has run for longer
/// than `busy`.
pub(super) fn bridge_behind_a_busy_lane(
    tmp: &std::path::Path,
    busy: std::time::Duration,
) -> Arc<WasmGadgetBridge> {
    let (bridge, _collector, _causes) = cutting_bridge(tmp);
    let bridge = Arc::new(
        Arc::try_unwrap(bridge)
            .unwrap_or_else(|_| panic!("the bridge has one owner"))
            .with_busy_times(busy)
            .with_teardown_times(
                std::time::Duration::from_secs(5),
                std::time::Duration::from_secs(1),
            ),
    );
    let instance = bridge.current_instance().expect("an instance");
    let running = Arc::clone(&bridge);
    std::thread::spawn(move || Gadget::execute(&*running, "loop", None));
    let waiting_since = std::time::Instant::now();
    while !instance.running_for().is_some_and(|spent| spent > busy) {
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the loop never ran for {busy:?}"
        );
        std::thread::yield_now();
    }
    bridge
}

/// Runs `work` on its own thread and gives it three seconds.
pub(super) fn answers_within_three_seconds<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        torchsnap_base::best_effort::discard(
            sender.send(work()),
            "the test gave up waiting and dropped the receiver",
        );
    });
    receiver
        .recv_timeout(std::time::Duration::from_secs(3))
        .expect("the call waited behind the busy lane")
}

// =========================================================
// The lane's target over a real instance
// =========================================================

/// Stands in for the slot: keeps what the target hands it.
#[derive(Default)]
pub(super) struct RecordedLinks {
    pub(super) honoured: Mutex<
        Vec<(
            Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
            Vec<Effect>,
        )>,
    >,
    /// The operation each of the `honoured` calls named.
    pub(super) honoured_ops: Mutex<Vec<Option<torchsnap_base::console::OpId>>>,
    pub(super) failures: Mutex<Vec<String>>,
}

impl SlotLinks for RecordedLinks {
    fn guest_failed(&self, _instance: &Arc<WasmGadgetInstance>, error: &anyhow::Error) {
        self.failures
            .lock()
            .expect("not poisoned")
            .push(error.to_string());
    }

    fn honour(
        &self,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
        op: Option<torchsnap_base::console::OpId>,
        effects: Vec<Effect>,
    ) {
        self.honoured_ops.lock().expect("not poisoned").push(op);
        self.honoured
            .lock()
            .expect("not poisoned")
            .push((stamp, effects));
    }
}

pub(super) struct TargetRig {
    pub(super) target: GuestTarget,
    /// `None` when the target was built over links that are gone.
    pub(super) links: Option<Arc<RecordedLinks>>,
    pub(super) table: Arc<RequestTable>,
    pub(super) collector: torchsnap_base::console::Collector,
    pub(super) bridge: Arc<WasmGadgetBridge>,
    pub(super) _tmp: tempfile::TempDir,
}

impl TargetRig {
    pub(super) fn honoured(
        &self,
    ) -> Vec<(
        Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
        Vec<Effect>,
    )> {
        std::mem::take(
            &mut *self
                .links
                .as_ref()
                .expect("the links are alive")
                .honoured
                .lock()
                .expect("not poisoned"),
        )
    }

    pub(super) fn failures(&self) -> Vec<String> {
        self.links
            .as_ref()
            .expect("the links are alive")
            .failures
            .lock()
            .expect("not poisoned")
            .clone()
    }

    /// The records of `target` as level and message.
    pub(super) fn records(&self, target: &str) -> Vec<(Level, String)> {
        self.collector
            .records()
            .iter()
            .filter(|record| record.target == target)
            .map(|record| (record.level, record.message.clone()))
            .collect()
    }
}

/// A target of the fixture's instance, taking its calls itself and
/// reporting to links the test reads. `links_alive` false builds it over
/// links that were dropped, as a gadget torn down meanwhile leaves them.
pub(super) fn target_rig(fixture: &str, links_alive: bool) -> TargetRig {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge(fixture, tmp.path());
    target_rig_over(Arc::new(bridge), collector, tmp, links_alive, None)
}

pub(super) fn target_rig_over(
    bridge: Arc<WasmGadgetBridge>,
    collector: torchsnap_base::console::Collector,
    tmp: tempfile::TempDir,
    links_alive: bool,
    clipboard: Option<Arc<torchsnap_gadget_services::caps::ClipboardWatchCap>>,
) -> TargetRig {
    let instance = bridge
        .current_instance()
        .expect("an enabled gadget has an instance");
    let clock: Arc<dyn crate::runtime::clock::Clock> = Arc::new(SystemClock);
    let table = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        Arc::clone(&clock),
        |_| {},
    ));
    let links = Arc::new(RecordedLinks::default());
    let as_links: Arc<dyn SlotLinks> = Arc::clone(&links) as _;
    let weak = Arc::downgrade(&as_links);
    drop(as_links);
    let target = GuestTarget::new(
        instance,
        Arc::clone(&table),
        weak,
        clock,
        bridge.slot.console.clone(),
        SubscriptionSources {
            timers: Arc::new(torchsnap_base::recurring::RuntimeTimers),
            link: Arc::new(LaneLink::default()),
            clipboard: clipboard.map(|cap| (cap, bridge.slot.host_links.notes.clone())),
        },
        ViewTrees::new(bridge.slot.gadget_id.clone()),
    );
    TargetRig {
        target,
        links: links_alive.then_some(links),
        table,
        collector,
        bridge,
        _tmp: tmp,
    }
}

pub(super) fn setting_event() -> Queued {
    Queued {
        event: Event::Setting {
            key: "theme".into(),
            value: "\"dark\"".into(),
        },
        stamp: None,
    }
}

// =========================================================
// The link from the timers and requests to the lane
// =========================================================

/// The newest record of `target` that has the message `text`.
pub(super) fn record_saying(
    collector: &torchsnap_base::console::Collector,
    target: &str,
    text: &str,
) -> Arc<torchsnap_base::console::Record> {
    collector
        .records()
        .into_iter()
        .rfind(|record| record.target == target && record.message.contains(text))
        .unwrap_or_else(|| panic!("no {target} record says {text:?}"))
}

// ----- timers are threads ----------------------------------------

pub(super) fn timer_thread(key: &str) -> torchsnap_base::console::ThreadKey {
    torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Timer, key)
}
