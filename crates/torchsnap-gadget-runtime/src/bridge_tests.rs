// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bridge-level tests.
//!
//! These exercise the `ensure_instance`/`take_instance`
//! lifecycle and the constructor's fail-fast behavior
//! directly. The full `Gadget::enable` path is not
//! covered because `GadgetContext.settings` needs a
//! real settings store; the primitives it composes are
//! driven directly instead.

use super::*;
use crate::runtime::WasmRuntime;
use crate::runtime::lane::{Event, Queued};
use crate::runtime::requests::Stamp;
use torchsnap_base::console::testing::{collecting_console, quiet_console};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;
use torchsnap_gadget_services::host_api::clipboard::ClipContent;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_ui::Effect;

/// The probe of a bridge in a test: a start that reaches a window runs
/// the hook the test set there.
#[derive(Default)]
struct TestProbe {
    before_instance: Mutex<Option<BridgeHook>>,
    before_database: Mutex<Option<BridgeHook>>,
    instantiating: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    after_guest_start: Mutex<Option<BridgeHook>>,
    after_start: Mutex<Option<BridgeHook>>,
    search_registered: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// The request table of every instance the bridge built, kept so a
    /// test can look into one after its start failed and the lane is gone.
    built_tables: Mutex<Vec<Arc<RequestTable>>>,
}

type BridgeHook = Box<dyn Fn(&WasmGadgetBridge) + Send + Sync>;

fn run_bridge_hook(hook: &Mutex<Option<BridgeHook>>, bridge: &WasmGadgetBridge) {
    if let Some(hook) = &*hook.lock().expect("not poisoned") {
        hook(bridge);
    }
}

fn run_hook(hook: &Mutex<Option<Box<dyn Fn() + Send + Sync>>>) {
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
fn probed(bridge: WasmGadgetBridge) -> (WasmGadgetBridge, Arc<TestProbe>) {
    let probe = Arc::new(TestProbe::default());
    (bridge.with_start_probe(Arc::clone(&probe) as _), probe)
}

pub(super) const FIXTURE_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn test_runtime() -> Arc<WasmRuntime> {
    WasmRuntime::new(crate::runtime::Compiler::InProcess).expect("runtime construction succeeds")
}

/// The compile cache of the gadget `source` holds, shared by every test
/// that builds a bridge over this content, and compiled before the first
/// of them gets it. A bridge of a test would otherwise compile the fixture
/// into a temporary directory and write the compiled file again each time.
/// The tests of `CachedComponent` keep a directory of their own.
pub(super) fn shared_compile_cache(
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
fn test_bridge(fixture: &str, app_data_dir: &std::path::Path) -> anyhow::Result<WasmGadgetBridge> {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(&fixture_path)
            .with_context(|| format!("open fixture `{fixture}`"))?,
    );
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        quiet_console(),
        source,
        app_data_dir,
        compile_cache,
        test_caps(),
    )
}

/// Build a bridge from a committed fixture directory with
/// explicit caps, for tests that vary provisioned
/// capabilities (e.g. icon-cache gating) rather than using
/// the default `test_caps()`.
fn test_bridge_with_caps(
    fixture: &str,
    app_data_dir: &std::path::Path,
    caps: Arc<torchsnap_gadget_services::caps::ProvisionedCaps>,
) -> anyhow::Result<WasmGadgetBridge> {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(&fixture_path)
            .with_context(|| format!("open fixture `{fixture}`"))?,
    );
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        quiet_console(),
        source,
        app_data_dir,
        compile_cache,
        caps,
    )
}

/// Build caps for a bridge for tests that verify SQL storage across
/// enable cycles. Reads SQL storage from the bridge's provisioned caps.
fn build_test_caps(
    bridge: &WasmGadgetBridge,
) -> Arc<torchsnap_gadget_services::caps::ProvisionedCaps> {
    test_caps_with_sql(bridge.slot.caps.sql_storage.clone())
}

fn test_caps_with_sql(
    sql_storage: Option<Arc<torchsnap_gadget_services::caps::SqlStorageCap>>,
) -> Arc<torchsnap_gadget_services::caps::ProvisionedCaps> {
    Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        sql_storage,
        ..test_caps_inner()
    })
}

pub(super) fn test_caps_inner() -> torchsnap_gadget_services::caps::ProvisionedCaps {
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

#[test]
fn new_compiles_but_does_not_instantiate() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
    assert!(!bridge.instance_is_some());
    assert!(matches!(bridge.sql_config_for_tests(), SqlConfig::None));
}

#[test]
fn settings_page_comes_from_the_manifest() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let without_page = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
    assert_eq!(Gadget::settings_page(&without_page), None);

    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget");
    let fixture_manifest = std::fs::read_to_string(fixture_path.join("manifest.toml"))
        .expect("fixture manifest is readable");
    let manifest = torchsnap_gadget_manifest::Manifest::parse(&format!(
        "{fixture_manifest}\n[settings]\nflag = true\n\
             [[settings-page.section]]\n[[settings-page.section.item]]\n\
             type = \"toggle\"\nkey = \"flag\"\nlabel = \"Flag\"\n"
    ))
    .expect("manifest with a page parses");
    assert!(manifest.settings_page.is_some());

    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest.clone(),
        test_runtime(),
        quiet_console(),
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge construction");
    assert_eq!(Gadget::settings_page(&bridge), manifest.settings_page);
}

/// A bridge over the minimal fixture's component whose manifest has
/// `extra_toml` appended, for manifest sections the fixture itself
/// does not declare.
fn bridge_with_manifest_extra(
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
        quiet_console(),
        source,
        app_data_dir,
        compile_cache,
        test_caps(),
    )
    .expect("bridge construction")
}

/// A bridge over the minimal fixture's component whose manifest
/// declares `api`, and the collector that holds its records.
fn bridge_declaring_api(
    api: &str,
    app_data_dir: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget");
    let fixture_manifest = std::fs::read_to_string(fixture_path.join("manifest.toml"))
        .expect("fixture manifest is readable");
    let declared = format!("api = \"{}\"", api::GADGET_PACKAGE_API.track());
    assert!(
        fixture_manifest.contains(&declared),
        "the fixture manifest declares the host's api"
    );
    let manifest = torchsnap_gadget_manifest::Manifest::parse(&fixture_manifest.replacen(
        &declared,
        &format!("api = \"{api}\""),
        1,
    ))
    .expect("manifest with an api parses");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        app_data_dir,
        compile_cache,
        test_caps(),
    )
    .expect("bridge construction");
    (bridge, collector)
}

/// The versioned name of an interface of the gadget package, as the
/// host's exports and error texts spell it.
fn wit_name(interface: &str) -> String {
    format!(
        "torchsnap:gadget/{interface}@{}.0",
        api::GADGET_PACKAGE_API.track()
    )
}

/// The messages of the records of `collector` at warn level.
fn warnings(collector: &torchsnap_base::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| record.level == torchsnap_base::console::Level::Warn)
        .map(|record| record.message.clone())
        .collect()
}

#[test]
fn enabling_a_gadget_built_for_an_older_api_tells_the_user_to_update_the_gadget() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = bridge_declaring_api("0.2", tmp.path());

    let error = Gadget::enable(&bridge).expect_err("0.2 is not the host's API");

    assert_eq!(
        format!("{error:#}"),
        "Minimal Test Gadget was made for an older version of Torchsnap. Install an updated version of the gadget."
    );
    assert!(
        bridge.current_instance().is_none(),
        "the component is not instantiated"
    );
    assert_eq!(
        warnings(&collector),
        [format!(
            "built for gadget API 0.2, this Torchsnap needs {}, rebuild the gadget against the current SDK",
            api::GADGET_PACKAGE_API.track()
        )],
        "developers find the versions in the log"
    );
}

#[test]
fn enabling_a_gadget_built_for_a_newer_api_tells_the_user_to_update_torchsnap() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) =
        bridge_declaring_api(&api::GADGET_PACKAGE_API.newer_track(), tmp.path());

    let error = Gadget::enable(&bridge).expect_err("the next minor is not the host's API");

    assert_eq!(
        format!("{error:#}"),
        "Minimal Test Gadget needs a newer version of Torchsnap. Update Torchsnap."
    );
    assert_eq!(
        warnings(&collector),
        [format!(
            "built for gadget API {}, this Torchsnap supports up to {}, update Torchsnap",
            api::GADGET_PACKAGE_API.newer_track(),
            api::GADGET_PACKAGE_API.track()
        )]
    );
}

#[test]
fn a_gadget_built_for_the_hosts_api_enables() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = bridge_declaring_api(&api::GADGET_PACKAGE_API.track(), tmp.path());

    Gadget::enable(&bridge).expect("the API matches");

    assert!(bridge.current_instance().is_some());
    assert_eq!(warnings(&collector), Vec::<String>::new());
}

// ---- optional exports --------------------------------

/// An enabled bridge over the fixture `fixture`.
fn enabled_bridge(fixture: &str, dir: &std::path::Path) -> WasmGadgetBridge {
    let bridge = test_bridge(fixture, dir).expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");
    bridge
}

/// Collects what the host would send to the launcher.
/// A gadget id, the stamp value and the effects one `apply` carried.
type Applied = (
    String,
    Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    Vec<Effect>,
);

struct RecordingSink(Mutex<std::sync::mpsc::Sender<Applied>>);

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
}

fn async_bridge(dir: &std::path::Path) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
    async_bridge_in(dir, quiet_console())
}

fn async_bridge_in(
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
fn act(command: &str) -> Queued {
    Queued {
        event: Event::Action(command.to_owned()),
        stamp: None,
    }
}

fn sleep_refresh(stamp: Option<Stamp>) -> Queued {
    Queued {
        event: Event::Action(serde_json::json!({ "Do": "sleep-refresh" }).to_string()),
        stamp,
    }
}

#[test]
fn a_finished_request_reaches_the_gadget_and_its_refresh_reaches_the_sink() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());

    bridge
        .lane()
        .expect("an enabled gadget has a lane")
        .enqueue(sleep_refresh(None));

    let (gadget, stamp, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh of the finished task arrives");
    assert_eq!(gadget, "async-gadget");
    assert_eq!(stamp, None);
    assert_eq!(effects, vec![Effect::RerunQuery]);
}

/// The rows of the fixture's log once its lane has run everything queued.
fn log_after_idle(bridge: &WasmGadgetBridge) -> Vec<String> {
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

#[test]
fn a_stats_item_answers_the_rows_of_the_gadget() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());
    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let tree = Gadget::stats(&bridge, "log").expect("the log answers");

    assert_eq!(
        crate::test_trees::stat_facts(&tree),
        [("0".to_owned(), "setting theme=\"dark\"".to_owned())]
    );
}

#[test]
fn a_stats_item_the_gadget_does_not_know_is_an_error_with_its_text() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    let error = Gadget::stats(&bridge, "nope").expect_err("the item is unknown");

    assert!(
        format!("{error:#}").contains("gadget stats() returned error"),
        "{error:#}"
    );
}

#[test]
fn stats_of_a_gadget_that_is_off_is_an_error() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("async-gadget", tmp.path()).expect("bridge");

    let error = Gadget::stats(&bridge, "log").expect_err("nothing runs");

    assert!(
        format!("{error:#}").contains("disabled gadget"),
        "{error:#}"
    );
}

#[test]
fn a_settings_action_that_shows_a_message_reports_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    let reply = Gadget::settings_action(&bridge, "fails", None).expect("the action runs");

    assert_eq!(reply.message.as_deref(), Some("the action failed"));
}

#[test]
fn a_settings_action_without_a_message_reports_nothing_and_alone_in_its_call() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    let reply = Gadget::settings_action(&bridge, "quiet", None).expect("the action runs");

    assert_eq!(reply.message, None);
    assert_eq!(log_after_idle(&bridge), vec!["settings action quiet"]);
}

#[test]
fn a_setting_change_reaches_the_gadget_as_an_event_of_its_lane() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));

    assert_eq!(log_after_idle(&bridge), vec!["setting theme=\"dark\""]);
}

fn list(prefixes: &[&str]) -> Vec<String> {
    prefixes.iter().map(|p| (*p).to_owned()).collect()
}

#[test]
fn described_prefixes_are_checked_for_shape() {
    for bad in [
        &["abc"][..],
        &["=", "="][..],
        &[" "][..],
        &["toolongprefix="][..],
    ] {
        assert!(
            check_described_prefixes(&list(bad), None).is_err(),
            "{bad:?} is refused"
        );
    }
    check_described_prefixes(&list(&["=", "gh:"]), None).expect("good prefixes pass");
    check_described_prefixes(&[], None).expect("none is fine");
}

#[test]
fn a_described_prefix_under_a_bundled_one_is_refused_for_a_gadget_that_does_not_ship() {
    let context = PrefixContext::Other(list(&[":"]).into());

    let problem = check_described_prefixes(&list(&[":s"]), Some(&context))
        .expect_err("`:s` starts with the bundled `:`");

    assert!(problem.to_string().contains(":s"), "{problem}");
    check_described_prefixes(&list(&[":"]), Some(&context)).expect("an equal prefix ties");
    check_described_prefixes(&list(&[":s"]), Some(&PrefixContext::Bundled))
        .expect("a bundled gadget is the reference");
}

/// The bridge over the async fixture, enabled, with `edit` applied to
/// its manifest first, and the sink's receiver. Nothing of what the
/// gadget did while it started is taken from the receiver.
fn async_bridge_edited(
    dir: &std::path::Path,
    context: Log,
    edit: impl FnOnce(&mut torchsnap_gadget_manifest::Manifest),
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
        ..test_caps_inner()
    });
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(std::path::Path::new(FIXTURE_ROOT).join("async-gadget"))
            .expect("open the fixture"),
    );
    let mut manifest = source.manifest().clone();
    edit(&mut manifest);
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        dir,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    let (sender, receiver) = std::sync::mpsc::channel();
    Gadget::set_effect_sink(&bridge, Arc::new(RecordingSink(Mutex::new(sender))));
    Gadget::enable(&bridge).expect("the fixture enables");
    (bridge, receiver)
}

/// The requests fixture `fixture`, enabled, with an http cap open to
/// every origin and a sink that records what the gadget's background
/// calls ask the host to do.
fn requests_bridge(
    fixture: &str,
    dir: &std::path::Path,
    context: Log,
) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
    requests_bridge_with_clipboard(fixture, dir, context, |_| {})
}

/// [`requests_bridge`] with a clipboard that hands each write to `written`.
fn requests_bridge_with_clipboard(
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
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        dir,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    let (sender, receiver) = std::sync::mpsc::channel();
    Gadget::set_effect_sink(&bridge, Arc::new(RecordingSink(Mutex::new(sender))));
    Gadget::enable(&bridge).expect("the fixture enables");
    (bridge, receiver)
}

#[test]
fn a_stamped_shortcut_lends_its_stamp_to_the_request_it_starts() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("sdk-requests-gadget", tmp.path(), quiet_console());
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 9,
        user_event_at: std::time::Instant::now(),
    };

    Gadget::handle_shortcut(&bridge, "ping", Some(stamp)).expect("the shortcut runs");

    let (gadget, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the dismiss of the finished request arrives");
    assert_eq!(gadget, "sdk-requests-gadget");
    assert_eq!(applied, Some(stamp));
    assert_eq!(effects, vec![Effect::Dismiss]);
}

#[test]
fn a_stamped_settings_action_lends_its_stamp_to_the_request_it_starts() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("sdk-requests-gadget", tmp.path(), quiet_console());
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 9,
        user_event_at: std::time::Instant::now(),
    };

    Gadget::settings_action(&bridge, "fetch", Some(stamp)).expect("the action runs");

    let (_, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the dismiss of the finished request arrives");
    assert_eq!(applied, Some(stamp));
    assert_eq!(effects, vec![Effect::Dismiss]);
}

/// The fixture whose finished fetch and whose timer each write to the
/// clipboard, with the writes the host let through.
fn writing_bridge(
    dir: &std::path::Path,
) -> (
    WasmGadgetBridge,
    std::sync::mpsc::Receiver<Applied>,
    std::sync::mpsc::Receiver<Vec<ClipContent>>,
) {
    let (sender, writes) = std::sync::mpsc::channel();
    let sender = Mutex::new(sender);
    let (bridge, receiver) = requests_bridge_with_clipboard(
        "sdk-requests-gadget",
        dir,
        quiet_console(),
        move |contents| {
            torchsnap_base::best_effort::discard(
                sender.lock().expect("not poisoned").send(contents),
                "the test may be over",
            );
        },
    );
    (bridge, receiver, writes)
}

#[test]
fn the_result_of_a_request_may_write_to_the_clipboard_for_the_shortcut_that_started_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver, writes) = writing_bridge(tmp.path());

    let stamp = crate::runtime::host::test_support::stamp_aged(std::time::Duration::ZERO);
    Gadget::handle_shortcut(&bridge, "ping", Some(stamp)).expect("the shortcut runs");

    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the finished request is handled");
    assert_eq!(
        writes.try_recv(),
        Ok(vec![ClipContent::Text("fetched".to_owned())])
    );
}

#[test]
fn a_timer_a_user_action_started_may_not_write_to_the_clipboard() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver, writes) = writing_bridge(tmp.path());

    let stamp = crate::runtime::host::test_support::stamp_aged(std::time::Duration::ZERO);
    Gadget::settings_action(&bridge, "timer", Some(stamp)).expect("the action runs");

    let (_, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the timer fires");
    assert_eq!(applied, None);
    assert_eq!(
        effects,
        vec![Effect::ReportProblem(
            "the clipboard write is not permitted: needs a user action".to_owned()
        )]
    );
    assert!(writes.try_recv().is_err(), "nothing reached the clipboard");
}

/// The warnings the console holds about effects.
fn effect_warnings(collector: &torchsnap_base::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| {
            record.level == torchsnap_base::console::Level::Warn && record.target == "gadget.effect"
        })
        .map(|record| record.message.clone())
        .collect()
}

#[test]
fn a_settings_action_that_reports_a_problem_hands_it_to_the_host() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("requests-gadget", tmp.path(), quiet_console());

    let reply = Gadget::settings_action(&bridge, "problem", None).expect("the action runs");

    assert_eq!(reply.message, None, "a problem is no failure of the action");
    let (gadget, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the problem reaches the host");
    assert_eq!(gadget, "requests-gadget");
    assert_eq!(applied, None);
    assert_eq!(effects, vec![Effect::ReportProblem("it broke".to_owned())]);
}

#[test]
fn a_settings_action_that_clears_a_problem_hands_it_to_the_host() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("requests-gadget", tmp.path(), quiet_console());

    let reply = Gadget::settings_action(&bridge, "clear-problem", None).expect("the action runs");

    assert_eq!(reply.message, None);
    let (gadget, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the clearing reaches the host");
    assert_eq!(gadget, "requests-gadget");
    assert_eq!(applied, None);
    assert_eq!(effects, vec![Effect::ClearProblem]);
}

#[test]
fn a_settings_action_that_asks_to_search_again_hands_it_to_the_host() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("requests-gadget", tmp.path(), quiet_console());

    Gadget::settings_action(&bridge, "refresh", None).expect("the action runs");

    let (_, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh reaches the host");
    assert_eq!(applied, None);
    assert_eq!(effects, vec![Effect::RerunQuery]);
}

#[test]
fn a_settings_action_drops_an_effect_it_has_no_use_for_and_warns_once_by_kind() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, receiver) = requests_bridge("requests-gadget", tmp.path(), context);

    let reply = Gadget::settings_action(&bridge, "dismiss", None).expect("the action runs");

    assert_eq!(reply.message, None);
    assert!(receiver.try_recv().is_err(), "a dismiss reaches nobody");
    let warned = effect_warnings(&collector);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("dismiss"), "{warned:?}");
}

#[test]
fn a_second_message_of_a_settings_action_is_dropped_with_a_warning() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, _receiver) = requests_bridge("requests-gadget", tmp.path(), context);

    let reply = Gadget::settings_action(&bridge, "two-messages", None).expect("the action runs");

    assert_eq!(reply.message.as_deref(), Some("first failure"));
    let warned = effect_warnings(&collector);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("show-message"), "{warned:?}");
}

#[test]
fn a_blank_message_of_a_settings_action_is_still_a_failure() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("requests-gadget", tmp.path());

    let reply = Gadget::settings_action(&bridge, "blank", None).expect("the action runs");

    assert_eq!(reply.message.as_deref(), Some("The settings action failed"));
}

#[test]
fn stats_wait_behind_the_setting_change_queued_before_them() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());
    let bridge = Arc::new(bridge);
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    // The lane starts nothing while the change and the stats call are
    // queued, so a stats call that skips the queue answers before the
    // change.
    lane.hold();
    Gadget::setting_changed(&*bridge, "volume", serde_json::json!(7));

    let asking = Arc::clone(&bridge);
    let stats = std::thread::spawn(move || Gadget::stats(&*asking, "log"));
    lane.wait_pending(2);
    lane.open();

    let rows = stats
        .join()
        .expect("the stats thread ends")
        .expect("the fixture answers stats");
    assert_eq!(crate::test_trees::stat_values(&rows), ["setting volume=7"]);
}

#[test]
fn the_effects_held_from_start_arrive_with_the_first_update() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (_bridge, receiver) = async_bridge_edited(tmp.path(), quiet_console(), |_| {});

    let (gadget, stamp, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh of the boot task arrives with the first update");

    assert_eq!(gadget, "async-gadget");
    assert_eq!(stamp, None);
    assert_eq!(effects, vec![Effect::RerunQuery]);
}

#[test]
fn a_stamped_action_lends_its_stamp_to_the_request_it_starts() {
    let server = httpmock::MockServer::start();
    let _page = server.mock(|when, then| {
        when.method(httpmock::Method::GET);
        then.status(200);
    });
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 7,
        user_event_at: std::time::Instant::now(),
    };
    let command =
        serde_json::json!({ "Do": format!("http-dismiss:{}", server.url("/")) }).to_string();

    torchsnap_gadget_services::host_api::gadget_contract::ErasedSearch::execute(
        &bridge,
        &command,
        Some(stamp),
    )
    .expect("the action runs");

    let (gadget, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the dismiss of the finished request arrives");
    assert_eq!(gadget, "async-gadget");
    assert_eq!(applied, Some(stamp));
    assert_eq!(effects, vec![Effect::Dismiss]);
}

/// What is left of a gadget whose enable failed after its guest started.
fn assert_start_undone(bridge: &WasmGadgetBridge) {
    assert!(!bridge.instance_is_some(), "the instance is gone");
    assert!(bridge.lane().is_none(), "the lane is gone");
}

/// [`test_bridge`] with a console the test reads.
fn test_bridge_collecting(
    fixture: &str,
    app_data_dir: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(std::path::Path::new(FIXTURE_ROOT).join(fixture))
            .expect("open the fixture"),
    );
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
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
fn guest_disables(collector: &torchsnap_base::console::Collector) -> usize {
    collector
        .records()
        .iter()
        .filter(|record| record.message.contains("isabled"))
        .count()
}

#[test]
fn a_describe_that_traps_fails_the_enable_and_undoes_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("describe-trap-gadget", tmp.path());

    let error = Gadget::enable(&bridge).expect_err("the describe traps");
    assert_eq!(
        guest_disables(&collector),
        0,
        "a trap poisons the store, so the guest's disable cannot run"
    );

    assert!(
        format!("{error:#}").contains("ask the gadget to describe itself"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
}

#[test]
fn a_first_update_that_fails_fails_the_enable_and_undoes_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("first-update-fails-gadget", tmp.path());

    let error = Gadget::enable(&bridge).expect_err("the first update answers an error");
    assert_eq!(
        guest_disables(&collector),
        1,
        "the store is healthy, so the guest gets to stop what it started"
    );

    assert!(
        format!("{error:#}").contains("the gadget's first update failed"),
        "{error:#}"
    );
    assert!(
        format!("{error:#}").contains("update() intentionally fails"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
}

#[test]
fn a_start_that_fails_after_the_guest_began_a_request_cancels_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("bad-prefix-gadget", tmp.path()).expect("bridge");
    let (bridge, probe) = probed(bridge);

    let error = Gadget::enable(&bridge).expect_err("the prefix is refused");

    assert!(
        format!("{error:#}").contains("check the prefixes the gadget describes"),
        "{error:#}"
    );
    assert_eq!(
        bridge.slot.request_ids.load(Ordering::SeqCst),
        1,
        "the guest's start began a request"
    );
    let tables = probe.built_tables.lock().expect("not poisoned");
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].open_requests(), 0, "the sleep is cancelled");
    assert_start_undone(&bridge);
}

// A call may start a request only in the exports made for the gadget's
// own work. The fixture tries from `describe` and from `stats` and
// records what the host answered.

const REFUSED_START: &str = "not-in-call";

#[test]
fn a_stats_call_may_not_start_a_request() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("requests-gadget", tmp.path());

    let tree = Gadget::stats(&bridge, "start").expect("the fixture answers stats");

    assert_eq!(crate::test_trees::stat_values(&tree), [REFUSED_START]);
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert_eq!(lane.target().open_requests(), 0, "nothing was started");
}

#[test]
fn a_describe_call_may_not_start_a_request() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("requests-gadget", tmp.path());

    let tree = Gadget::stats(&bridge, "log").expect("the fixture answers stats");

    assert_eq!(
        crate::test_trees::stat_values(&tree),
        [format!("describe: {REFUSED_START}")]
    );
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert_eq!(lane.target().open_requests(), 0, "nothing was started");
}

#[test]
fn a_search_may_start_a_request() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("requests-gadget", tmp.path());

    ErasedSearch::search(&bridge, "go", None, SearchOrder::of_a_first_search());

    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert_eq!(lane.target().open_requests(), 1);
}

#[test]
fn a_gadget_that_uses_requests_and_no_website_metadata_enables_without_that_grant() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("sdk-requests-gadget", tmp.path());

    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert_eq!(lane.target().open_requests(), 1, "its start sleeps");
}

#[test]
fn a_first_update_that_asks_to_be_called_again_gets_that_call() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("first-update-wakes-gadget", tmp.path()).expect("bridge");
    let (sender, receiver) = std::sync::mpsc::channel();
    Gadget::set_effect_sink(&bridge, Arc::new(RecordingSink(Mutex::new(sender))));

    Gadget::enable(&bridge).expect("the fixture enables");

    let (_, _, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the call that the wake asked for answers its effect");
    assert_eq!(effects, vec![Effect::RerunQuery]);
}

#[test]
fn the_described_prefixes_are_the_ones_the_host_routes_by() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge_edited(tmp.path(), quiet_console(), |_| {});

    assert_eq!(&*Gadget::search_prefixes(&bridge), ["as:"]);
}

#[test]
fn a_failed_start_ends_what_the_gadget_started() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());
    do_mode(&bridge, "sleep-long");
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert_eq!(lane.target().open_requests(), 1, "the task's sleep runs");
    let instance = bridge.current_instance().expect("an enabled gadget lives");

    bridge.slot.fail_start(instance, false);

    assert!(lane.is_closed());
    assert_eq!(lane.target().open_requests(), 0, "the sleep is cancelled");
    assert!(bridge.lane().is_none());
    assert!(bridge.current_instance().is_none());
    assert!(Gadget::search_prefixes(&bridge).is_empty());
}

#[test]
fn the_described_prefixes_stop_routing_when_the_gadget_is_turned_off() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());
    assert_eq!(&*Gadget::search_prefixes(&bridge), ["as:"]);

    Gadget::disable(&bridge);

    assert!(Gadget::search_prefixes(&bridge).is_empty());
}

// ----- views the gadget describes --------------------------------

fn view_names(bridge: &WasmGadgetBridge) -> Vec<(String, Option<String>)> {
    Gadget::views(bridge)
        .iter()
        .map(|info| (info.name.clone(), info.prefix.clone()))
        .collect()
}

#[test]
fn describe_is_read_once_after_enable_and_forgotten_on_disable() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("views-gadget", tmp.path()).expect("bridge");
    assert!(view_names(&bridge).is_empty(), "nothing before the start");

    Gadget::enable(&bridge).expect("enables");

    assert_eq!(
        view_names(&bridge),
        [
            ("list".to_owned(), Some("v ".to_owned())),
            ("plain".to_owned(), None)
        ]
    );
    assert!(Gadget::views(&bridge)[0].record_frecency);
    let views = Gadget::views(&bridge);
    let titles: Vec<Option<&str>> = views.iter().map(|info| info.title.as_deref()).collect();
    assert_eq!(
        titles,
        [Some("Notes"), None],
        "the title travels from the gadget"
    );
    assert_eq!(&*Gadget::search_prefixes(&bridge), ["vs "]);

    Gadget::disable(&bridge);

    assert!(view_names(&bridge).is_empty());
    assert!(Gadget::search_prefixes(&bridge).is_empty());
}

#[test]
fn a_gadget_without_views_describes_none() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());
    assert!(view_names(&bridge).is_empty(), "the SDK answers no views");
}

// ----- view sessions through the lane --------------------------

pub(super) type Views =
    tokio::sync::mpsc::UnboundedReceiver<torchsnap_gadget_services::host_api::views::ViewMessage>;

/// The next message of a session, waited for on the lane's thread.
pub(super) fn next_view_message(
    received: &mut Views,
) -> torchsnap_gadget_services::host_api::views::ViewMessage {
    torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), received.recv())
            .await
            .expect("a message comes")
            .expect("the lane keeps the channel open")
    })
}

pub(super) fn item_keys(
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

/// The key path of the collection fixture's list.
const LETTERS: &str = "letters";

fn open_list(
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

fn enabled_views_bridge(tmp: &std::path::Path) -> WasmGadgetBridge {
    let bridge = test_bridge("views-gadget", tmp).expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    bridge
}

// ----- the collection excerpt through a real guest ---------------

fn open_letters(
    bridge: &WasmGadgetBridge,
    remembered: Option<&str>,
) -> (
    torchsnap_gadget_services::host_api::views::SessionId,
    Views,
    torchsnap_gadget_services::host_api::views::ViewMessage,
) {
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    let id = Gadget::view_sessions(bridge)
        .expect("an enabled gadget has sessions")
        .open(
            torchsnap_gadget_services::host_api::views::OpenView {
                surface: Default::default(),
                view: "letters".into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: remembered.map(|key| {
                    torchsnap_gadget_services::host_api::views::RememberedItem {
                        key_path: LETTERS.to_owned(),
                        key: key.to_owned(),
                    }
                }),
            },
            sink,
        )
        .expect("opens");
    let first = next_view_message(&mut received);
    (id, received, first)
}

fn offset_of(message: &torchsnap_gadget_services::host_api::views::ViewMessage) -> u32 {
    let torchsnap_gadget_services::host_api::views::ViewMessage::Update {
        tree: Some(tree), ..
    } = message
    else {
        panic!("an update with a tree, got {message:?}");
    };
    tree.collection(LETTERS).expect("the list").offset
}

fn excerpt(
    start: u32,
    count: u32,
) -> torchsnap_gadget_services::host_api::views::CollectionExcerpt {
    torchsnap_gadget_services::host_api::views::CollectionExcerpt {
        key_path: LETTERS.to_owned(),
        start,
        count,
        selected: None,
        visible: start..start + 8,
    }
}

#[test]
fn an_excerpt_ask_reaches_the_guest_and_its_tree_answers_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("collection-gadget", tmp.path()).expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    let (id, mut received, first) = open_letters(&bridge, None);
    assert_eq!(offset_of(&first), 0);
    let sessions = Gadget::view_sessions(&bridge).expect("sessions");

    sessions.want_excerpt(id, excerpt(5_000, 60));
    let scrolled = next_view_message(&mut received);
    assert_eq!(offset_of(&scrolled), 5_000);
    assert_eq!(item_keys(&scrolled).len(), 60);

    // A call for another reason keeps the excerpt where it is.
    sessions.send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Selected(Some(
            torchsnap_gadget_ui::Selection::new("letters", "letter 5001"),
        )),
        None,
    );
    let kept = next_view_message(&mut received);
    assert!(
        matches!(
            &kept,
            torchsnap_gadget_services::host_api::views::ViewMessage::Update { tree: None, .. }
        ),
        "the same excerpt, so the same tree: {kept:?}"
    );
}

#[test]
fn image_bytes_from_the_guest_are_kept_within_the_limit_for_one_image() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge("images-gadget", tmp.path());
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    Gadget::view_sessions(&bridge)
        .expect("an enabled gadget has sessions")
        .open(
            torchsnap_gadget_services::host_api::views::OpenView {
                surface: Default::default(),
                view: "pictures".into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("opens");
    let torchsnap_gadget_services::host_api::views::ViewMessage::Update { tree, images, .. } =
        next_view_message(&mut received)
    else {
        panic!("the first tree");
    };
    assert!(tree.is_some());
    let small = torchsnap_gadget_services::host_api::views::ImageSource::Key("small".into());
    assert_eq!(
        images.get(&small).map(|bytes| &**bytes),
        Some(&[1u8, 2, 3][..])
    );
    assert!(
        !images.contains_key(
            &torchsnap_gadget_services::host_api::views::ImageSource::Key("large".into())
        ),
        "one byte over 8 MiB is refused"
    );
    let refused = collector
        .records()
        .iter()
        .any(|record| record.message.contains("\"large\"") && record.message.contains("8 MiB"));
    assert!(refused, "the refusal is written to the console");
}

#[test]
fn a_search_inline_from_the_guest_carries_its_package_picture_and_its_links_as_text() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge("images-gadget", tmp.path());

    let Some(GadgetResponse::WithInline {
        inline: torchsnap_gadget_services::host_api::commands::types::InlineAnswer::Offer(offer),
        results: None,
    }) = bridge.search("anything", None, SearchOrder::of_a_first_search())
    else {
        panic!("the fixture offers an inline view");
    };

    let picture = std::fs::read(std::path::Path::new(FIXTURE_ROOT).join("images-gadget/pic.png"))
        .expect("the fixture's picture");
    assert_eq!(
        offer.images.get("pic.png").map(|bytes| &**bytes),
        Some(&picture[..]),
        "the package picture comes with the offer"
    );
    let note = offer
        .markdown
        .get("/#0/note/#0")
        .expect("the note is parsed");
    let torchsnap_markdown::Block::Paragraph(runs) = &note.blocks[0] else {
        panic!("a paragraph: {note:?}");
    };
    let texts: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(texts.concat(), "See docs for more");
    assert!(
        runs.iter().all(|run| run.link.is_none()),
        "a search's inline opens no link: {runs:?}"
    );
    // The package picture loaded: no warning names a failed image file.
    let warned = warnings(&collector);
    assert!(
        !warned.iter().any(|warning| warning.contains("image file")),
        "{warned:?}"
    );
}

/// The first console record of `collector` from now on that
/// `matches`, waited for at most ten seconds.
fn next_record_matching(
    collector: &torchsnap_base::console::Collector,
    matches: impl Fn(&torchsnap_base::console::Record) -> bool,
) -> Option<Arc<torchsnap_base::console::Record>> {
    let mut subscription = collector.subscribe().expect("collecting");
    torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let batch = subscription.next(64).await.ok()?;
                if let Some(record) = batch.records.into_iter().find(|record| matches(record)) {
                    return Some(record);
                }
            }
        })
        .await
        .ok()
        .flatten()
    })
}

#[test]
fn markdown_links_from_the_guest_open_only_as_the_link_rule_and_the_opener_allow() {
    use torchsnap_gadget_services::host_api::views::LinkRefused;
    const WAIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

    let tmp = tempfile::tempdir().expect("tempdir");
    let host =
        Arc::new(torchsnap_gadget_services::host_api::host::testing::RecordingHost::default());
    let caps = Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        opener: Some(Arc::new(
            torchsnap_gadget_services::caps::OpenerCap::from_services(
                Arc::clone(&host)
                    as Arc<dyn torchsnap_gadget_services::host_api::host::HostServices>,
                torchsnap_gadget_manifest::permissions::OpenerPermissionsDef {
                    schemes: vec!["https".into()],
                    open_path: false,
                    reveal_path: false,
                },
            ),
        )),
        ..test_caps_inner()
    });
    let (bridge, collector) = collecting_bridge_with("images-gadget", tmp.path(), caps);
    let sessions = Gadget::view_sessions(&bridge).expect("an enabled gadget has sessions");
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    let id = sessions
        .open(
            torchsnap_gadget_services::host_api::views::OpenView {
                surface: Default::default(),
                view: "notes".into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("opens");
    let torchsnap_gadget_services::host_api::views::ViewMessage::Update {
        version,
        tree: Some(tree),
        ..
    } = next_view_message(&mut received)
    else {
        panic!("the first tree");
    };

    // The parsed document keeps all three texts; the target the link
    // rule refuses is gone, and so is the one the opener does not
    // grant.
    let document = tree
        .markdown
        .get("/#0/md/#0")
        .expect("the markdown node is parsed");
    let torchsnap_markdown::Block::Paragraph(inlines) = &document.blocks[0] else {
        panic!("one paragraph");
    };
    let target_of = |text: &str| {
        inlines
            .iter()
            .find(|inline| inline.text.contains(text))
            .unwrap_or_else(|| panic!("the text {text} stays"))
            .link
            .clone()
    };
    assert_eq!(
        target_of("docs").as_deref(),
        Some("https://example.com/docs")
    );
    assert_eq!(target_of("apple"), None);
    assert_eq!(target_of("plain"), None, "the opener grants https only");

    let user = || torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 1,
        user_event_at: std::time::Instant::now(),
    };
    let opened = sessions
        .open_link(id, version, "/#0/md/#0", 0, user())
        .expect("the https link opens");
    assert_eq!(opened.host(), "example.com");
    assert!(host.wait_for_call("open_url https://example.com/docs", WAIT_TIMEOUT));
    assert_eq!(
        sessions.open_link(id, version, "/#0/md/#0", 1, user()),
        Err(LinkRefused::NoSuchLink),
        "neither refused target is a link"
    );

    *host.open_url_error.lock().expect("not poisoned") = Some("no browser".into());
    let failed = std::thread::scope(|scope| {
        let waiter = scope.spawn(|| {
            next_record_matching(&collector, |record| record.message.contains("did not open"))
        });
        sessions
            .open_link(id, version, "/#0/md/#0", 0, user())
            .expect("the check passes; the open fails later");
        waiter.join().expect("the waiter ends")
    })
    .expect("a failed open is written to the console");
    assert!(
        failed.message.contains("https://example.com/docs")
            && failed.message.contains("no browser"),
        "the record names the link and the host's cause: {}",
        failed.message
    );
}

#[test]
fn a_view_opens_around_the_key_the_launcher_remembered() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("collection-gadget", tmp.path()).expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    let (_, _, first) = open_letters(&bridge, Some("letter 7000"));
    assert!(item_keys(&first).contains(&"letter 7000".to_owned()));
    assert_eq!(offset_of(&first), 6_975);
}

#[test]
fn open_then_update_then_close_reach_the_gadget_in_order() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_views_bridge(tmp.path());
    let (id, mut received) = open_list(&bridge);
    let sessions = Gadget::view_sessions(&bridge).expect("sessions");

    sessions.send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Query("mi".into()),
        None,
    );
    assert_eq!(item_keys(&next_view_message(&mut received)), ["milk"]);

    sessions.close(id);
    let lane = bridge.lane().expect("lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    // The SDK forgot the session, so a further event reaches no view.
    assert_eq!(
        sessions.send(
            id,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("x".into()),
            None
        ),
        None
    );
}

#[test]
fn a_trapping_view_call_crashes_the_gadget_and_ends_the_session_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_views_bridge(tmp.path());
    let (id, mut received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");

    Gadget::view_sessions(&bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"Panic\"".into()),
        None,
    );

    let ended = next_view_message(&mut received);
    assert!(
        matches!(
            ended,
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Crashed,
                ..
            }
        ),
        "{ended:?}"
    );
    // Whatever the drain still had to send is out once it is idle.
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    assert!(received.try_recv().is_err(), "nothing follows the end");
    assert!(bridge.lane().is_none(), "the crash took the lane");
}

#[test]
fn disable_ends_every_session_once_and_pays_the_close_it_owes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (_id, mut received) = open_list(&bridge);

    Gadget::disable(&bridge);

    let ended = next_view_message(&mut received);
    assert!(
        matches!(
            ended,
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Disabled,
                ..
            }
        ),
        "{ended:?}"
    );
    assert!(received.try_recv().is_err(), "one end only");
    assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
}

#[test]
fn quit_after_shutdown_began_still_ends_the_sessions_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_views_bridge(tmp.path());
    let (_id, mut received) = open_list(&bridge);

    Gadget::begin_shutdown(&bridge);
    Gadget::disable(&bridge);

    let ended = next_view_message(&mut received);
    assert!(
        matches!(
            ended,
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Disabled,
                ..
            }
        ),
        "{ended:?}"
    );
    assert!(received.try_recv().is_err(), "one end only");
}

#[test]
fn quit_after_shutdown_began_closes_an_open_session_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (_id, mut received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    Gadget::begin_shutdown(&bridge);
    Gadget::disable_by(
        &bridge,
        std::time::Instant::now() + std::time::Duration::from_secs(10),
    );

    assert!(matches!(
        next_view_message(&mut received),
        torchsnap_gadget_services::host_api::views::ViewMessage::Ended { .. }
    ));
    assert!(received.try_recv().is_err(), "one end only");
    assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
}

/// The records of the guest's `ui.close` and `disable` calls, in order.
fn closes_and_disables(collector: &torchsnap_base::console::Collector) -> Vec<&'static str> {
    collector
        .records()
        .iter()
        .filter_map(|record| {
            if record.message.contains("closed a view") {
                Some("close")
            } else if record.message.contains("isabled") {
                Some("disable")
            } else {
                None
            }
        })
        .collect()
}

fn open_view(
    bridge: &WasmGadgetBridge,
    view: &str,
) -> (torchsnap_gadget_services::host_api::views::SessionId, Views) {
    let (sink, received) = tokio::sync::mpsc::unbounded_channel();
    let id = Gadget::view_sessions(bridge)
        .expect("an enabled gadget has sessions")
        .open(
            torchsnap_gadget_services::host_api::views::OpenView {
                surface: Default::default(),
                view: view.into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("opens");
    (id, received)
}

#[test]
fn a_crash_ends_every_session_as_crashed_without_close() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (id, mut received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");

    Gadget::view_sessions(&bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"Panic\"".into()),
        None,
    );
    let ended = next_view_message(&mut received);
    assert!(
        matches!(
            ended,
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Crashed,
                ..
            }
        ),
        "{ended:?}"
    );
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    assert!(received.try_recv().is_err(), "nothing follows the end");
    Gadget::disable(&bridge);

    assert!(
        !closes_and_disables(&collector).contains(&"close"),
        "a crashed store takes no close"
    );
}

#[test]
fn disable_calls_close_once_per_opened_session_when_the_instance_stopped() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (_id, _received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    Gadget::disable(&bridge);

    assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
    assert!(lane.take_owed_closes().is_empty(), "each close ran once");
}

#[test]
fn disable_calls_no_close_for_a_session_whose_open_never_ran() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let lane = bridge.lane().expect("lane");
    // Held, so the open waits in its queue when the disable comes.
    lane.hold();
    let (_id, mut received) = open_view(&bridge, "list");

    Gadget::disable(&bridge);

    assert!(matches!(
        next_view_message(&mut received),
        torchsnap_gadget_services::host_api::views::ViewMessage::Ended { .. }
    ));
    assert_eq!(closes_and_disables(&collector), ["disable"]);
}

/// A bridge whose disable cuts a running call after 200 ms.
fn cutting_views_bridge(
    tmp: &std::path::Path,
) -> (Arc<WasmGadgetBridge>, torchsnap_base::console::Collector) {
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp);
    let bridge = bridge.with_teardown_times(
        std::time::Duration::from_millis(200),
        std::time::Duration::from_secs(1),
    );
    Gadget::enable(&bridge).expect("enables");
    (Arc::new(bridge), collector)
}

/// Open the list and send it the looping message; returns once the
/// lane runs the loop.
fn spin_the_list(bridge: &WasmGadgetBridge) -> Views {
    let (id, received) = open_list(bridge);
    let lane = bridge.lane().expect("lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    Gadget::view_sessions(bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"Spin\"".into()),
        None,
    );
    let instance = bridge.current_instance().expect("an instance");
    let since = std::time::Instant::now();
    while instance.running_for().is_none() {
        assert!(
            since.elapsed() < std::time::Duration::from_secs(10),
            "the loop never started"
        );
        std::thread::yield_now();
    }
    received
}

/// The views fixture on a runtime under `limits`, enabled.
fn views_bridge_under(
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
        quiet_console(),
        source,
        tmp,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    Arc::new(bridge)
}

/// The closes a turn-off owes the open views run as teardown calls: a
/// view whose `close` loops holds the turn-off for the short teardown
/// limit, not for a view call's limit.
#[test]
fn a_view_close_that_loops_at_a_turn_off_is_cut_at_the_teardown_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = views_bridge_under(
        tmp.path(),
        crate::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_secs(5),
            teardown: std::time::Duration::from_millis(200),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        },
    );
    let (id, _received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");
    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"StickOnClose\"".into()),
        None,
    );
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());

    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(3),
        "the close ran to the view limit: {:?}",
        disabling.elapsed()
    );
}

#[test]
fn a_gadget_looping_in_a_view_update_does_not_block_disable() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = cutting_views_bridge(tmp.path());
    let _received = spin_the_list(&bridge);

    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());

    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        disabling.elapsed()
    );
    assert!(
        closes_and_disables(&collector).is_empty(),
        "the stuck path calls neither close nor disable: {:?}",
        closes_and_disables(&collector)
    );
}

#[test]
fn a_gadget_looping_in_a_view_update_does_not_block_quit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = cutting_views_bridge(tmp.path());
    let _received = spin_the_list(&bridge);

    let quitting = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || {
        Gadget::begin_shutdown(&*turning_off);
        Gadget::disable_by(
            &*turning_off,
            std::time::Instant::now() + std::time::Duration::from_secs(2),
        );
    });

    assert!(
        quitting.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        quitting.elapsed()
    );
    assert!(closes_and_disables(&collector).is_empty());
}

#[test]
fn quit_calls_close_once_per_opened_session_before_disable() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (_id, _received) = open_list(&bridge);
    assert!(
        bridge
            .lane()
            .expect("lane")
            .wait_idle(std::time::Duration::from_secs(10))
    );

    Gadget::begin_shutdown(&bridge);
    Gadget::disable_by(
        &bridge,
        std::time::Instant::now() + std::time::Duration::from_secs(2),
    );

    assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
}

#[test]
fn a_gadget_whose_describe_names_a_view_twice_fails_the_enable_with_the_reason() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("bad-views-gadget", tmp.path()).expect("bridge");

    let error = Gadget::enable(&bridge).expect_err("the name is used twice");

    let chain = format!("{error:#}");
    assert!(
        chain.contains("check the views the gadget describes"),
        "{chain}"
    );
    assert!(
        chain.contains("the view name `twin` is used twice"),
        "{chain}"
    );
    assert!(view_names(&bridge).is_empty());
    assert_start_undone(&bridge);
}

/// Runs the fixture's action `mode` and waits for its answer.
fn do_mode(bridge: &WasmGadgetBridge, mode: &str) {
    ErasedSearch::execute(bridge, &serde_json::json!({ "Do": mode }).to_string(), None)
        .expect("the fixture takes the mode");
}

#[test]
fn a_subscribed_timer_ticks_the_gadget_on_its_lane() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());

    do_mode(&bridge, "fast-timer:50");

    let (gadget, _, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a tick arrives");
    assert_eq!(gadget, "async-gadget");
    assert_eq!(effects, vec![Effect::RerunQuery]);
}

/// A gadget's own timer must do the periodic work a manifest schedule used
/// to do: the bridge keeps the subscriptions after the call that made
/// them, with no view session open and no launcher or window anywhere in
/// the rig, and every period ticks the gadget on its lane again.
#[test]
fn a_gadget_scope_timer_keeps_ticking_with_no_view_open_and_no_launcher() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    do_mode(&bridge, "fast-timer:50");

    for round in 1..=3 {
        let (gadget, stamp, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("tick {round} arrives"));
        assert_eq!(gadget, "async-gadget");
        assert_eq!(stamp, None, "a tick has no user event behind it");
        assert_eq!(effects, vec![Effect::RerunQuery]);
    }
    assert_eq!(lane.target().running_timers(), 1);
    let ticked = collector
        .records()
        .iter()
        .filter(|record| {
            record.target == "gadget.update" && record.threads == [timer_thread("fast")]
        })
        .count();
    assert!(ticked >= 3, "each tick is a call of its own: {ticked}");
}

#[test]
fn a_list_without_the_timer_stops_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());
    do_mode(&bridge, "fast-timer:50");
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a tick arrives");

    do_mode(&bridge, "fast-timer:0");
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    assert_no_more_ticks(&receiver);
    assert_eq!(lane.target().running_timers(), 0);
}

/// Takes the ticks that were already on their way, then expects
/// silence. A timer that still ticks never lets the receiver rest, so
/// the wait is bounded and the test fails and does not hang.
fn assert_no_more_ticks(receiver: &std::sync::mpsc::Receiver<Applied>) {
    let give_up = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while receiver
        .recv_timeout(std::time::Duration::from_millis(200))
        .is_ok()
    {
        assert!(std::time::Instant::now() < give_up, "the timer still ticks");
    }
}

#[test]
fn a_gadget_that_turns_off_keeps_no_timer_running() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());
    do_mode(&bridge, "fast-timer:50");
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a tick arrives");
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    Gadget::disable(&bridge);

    // The lane's own check would end a timer on its next fire as well,
    // so the set itself is asked.
    assert_eq!(lane.target().running_timers(), 0);
    assert_no_more_ticks(&receiver);
}

#[test]
fn the_seventeenth_timer_of_a_gadget_is_warned_about_by_key() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, _receiver) = async_bridge_in(tmp.path(), context);

    do_mode(&bridge, "timers:17");
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let warned = warnings(&collector);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("t16"), "{warned:?}");
}

#[test]
fn a_search_that_asks_to_be_called_again_gets_a_call_without_a_user_event() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    assert!(
        ErasedSearch::search(&bridge, "spin", None, SearchOrder::of_a_first_search()).is_none(),
        "the gadget takes no part in the list"
    );

    assert_eq!(
        log_after_idle(&bridge),
        vec!["spun"],
        "the call the wake asked for finished the task"
    );
}

#[test]
fn a_disabled_gadget_has_no_lane_and_the_old_lane_takes_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    Gadget::disable(&bridge);

    assert!(bridge.lane().is_none());
    lane.enqueue(sleep_refresh(None));
    assert!(
        receiver
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_err(),
        "a closed lane starts no call"
    );
}

#[test]
fn a_component_that_exports_only_lifecycle_enables_and_answers_nothing_else() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("lifecycle-only-gadget", tmp.path());

    assert!(ErasedSearch::entries(&bridge).is_empty());
    assert!(
        ErasedSearch::search(&bridge, "anything", None, SearchOrder::of_a_first_search()).is_none()
    );
    // A setting change has no listener, which is no failure.
    Gadget::setting_changed(&bridge, "key", serde_json::json!(1));
    Gadget::disable(&bridge);
}

/// A bridge over `fixture` whose manifest `edit` changed, for a
/// manifest that declares more than the component exports.
fn bridge_with_manifest(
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
        quiet_console(),
        source,
        dir,
        compile_cache,
        test_caps(),
    )
    .expect("bridge construction")
}

#[test]
fn enable_refuses_a_declared_shortcut_the_component_cannot_handle() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
        manifest.shortcuts.insert(
            "open".to_owned(),
            torchsnap_gadget_manifest::ShortcutDef {
                label: "Open".to_owned(),
                default: "CmdOrCtrl+Shift+O".to_owned(),
            },
        );
    });
    let error = Gadget::enable(&bridge).expect_err("no gadget-events export");
    assert!(
        format!("{error:#}").contains(&wit_name("gadget-events")),
        "{error:#}"
    );
    assert!(!bridge.instance_is_some());
}

/// A settings page of one section that holds `item`.
fn page_of(
    item: torchsnap_base::settings::page::Item,
) -> torchsnap_base::settings::page::SettingsPage {
    torchsnap_base::settings::page::SettingsPage {
        sections: vec![torchsnap_base::settings::page::Section {
            title: None,
            items: vec![item],
        }],
    }
}

#[test]
fn enable_refuses_settings_stats_or_actions_the_component_cannot_answer() {
    use torchsnap_base::settings::page::{ActionStyle, Item};
    let stats = Item::Stats {
        label: None,
        source: "counts".to_owned(),
        refresh: false,
    };
    let action = Item::Action {
        label: "Clear".to_owned(),
        description: None,
        action: "clear".to_owned(),
        style: ActionStyle::Normal,
        button: None,
        confirm: None,
        enabled_when: Vec::new(),
    };
    for item in [stats, action] {
        let tmp = tempfile::tempdir().expect("tempdir");
        let page = page_of(item.clone());
        let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
            manifest.settings_page = Some(page);
        });
        let error = Gadget::enable(&bridge).expect_err("no gadget-events export");
        let message = format!("{error:#}");
        assert!(
            message.contains(&wit_name("gadget-events"))
                && message.contains("settings page stats or action items"),
            "{item:?}: {message}"
        );
        assert!(!bridge.instance_is_some(), "{item:?}");
    }
}

#[test]
fn enable_takes_a_settings_page_without_stats_or_actions_without_gadget_events() {
    use torchsnap_base::settings::page::Item;
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
        manifest.settings_page = Some(page_of(Item::Note {
            text: "Nothing to set".to_owned(),
            link: None,
        }));
    });
    Gadget::enable(&bridge).expect("a note needs no export");
    Gadget::disable(&bridge);
}

#[test]
fn a_call_for_an_export_the_component_lacks_fails_naming_the_interface() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("lifecycle-only-gadget", tmp.path());

    let execute =
        ErasedSearch::execute(&bridge, "command", None).expect_err("no gadget-events export");
    assert!(
        format!("{execute:#}").contains(&format!(
            "the gadget does not export {}",
            wit_name("gadget-events")
        )),
        "{execute:#}"
    );
    let press = Gadget::handle_shortcut(&bridge, "id", None).expect_err("no gadget-events export");
    assert!(
        format!("{press:#}").contains(&format!(
            "the gadget does not export {}",
            wit_name("gadget-events")
        )),
        "{press:#}"
    );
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
        context,
        source,
        dir,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");
    (bridge, collector)
}

#[test]
fn a_background_event_for_a_component_without_gadget_events_warns_by_gadget_and_event() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge("lifecycle-only-gadget", tmp.path());

    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let warned = warnings(&collector);
    let name = &bridge.slot.gadget_id;
    assert!(
        warned.iter().any(|message| message.contains(name.as_str())
            && message.contains("setting")
            && message.contains("theme")
            && message.contains("gadget-events")),
        "a warning names the gadget, the event and the missing export: {warned:?}"
    );
}

/// A warning for a background event that the component cannot take
/// names the kind of event and what identifies it.
fn warning_for_background_event(event: Event) -> Vec<String> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge("lifecycle-only-gadget", tmp.path());
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    lane.enqueue(Queued { event, stamp: None });
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    warnings(&collector)
}

#[test]
fn a_tick_for_a_component_without_gadget_events_warns_with_its_timer_key() {
    let warned = warning_for_background_event(Event::Tick("fast".to_owned()));

    assert!(
        warned
            .iter()
            .any(|message| message.contains("timer \"fast\"")),
        "{warned:?}"
    );
}

#[test]
fn the_warning_for_a_completion_the_gadget_could_not_take_is_in_the_thread_of_its_request() {
    let rig = target_rig("minimal-gadget", true);
    let events = [
        Queued {
            event: Event::Completed(7),
            stamp: None,
        },
        Queued {
            event: Event::Completed(8),
            stamp: None,
        },
    ];

    rig.target
        .settle(&events, None, &Err("it trapped".to_owned()));

    let warned: Vec<_> = rig
        .collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.lane")
        .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[0].threads, [request_thread(7), request_thread(8)]);
    assert!(
        !warned[0].message.contains('7') && !warned[0].message.contains('8'),
        "{}",
        warned[0].message
    );
}

#[test]
fn the_warning_for_a_failed_background_event_that_is_no_completion_is_in_no_thread() {
    let rig = target_rig("minimal-gadget", true);

    rig.target
        .settle(&[setting_event()], None, &Err("it trapped".to_owned()));

    let warned: Vec<_> = rig
        .collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.lane")
        .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[0].threads, []);
}

#[test]
fn a_component_with_only_lifecycle_and_query_answers_searches_and_actions() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("query-only-gadget", tmp.path());

    let response = ErasedSearch::search(&bridge, "ping", None, SearchOrder::of_a_first_search())
        .expect("a response");
    let GadgetResponse::Results(rows) = response else {
        panic!("rows expected");
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "pong");
    assert_eq!(
        ErasedSearch::execute(&bridge, "dismiss", None).expect("runs"),
        NativeOutcome::dismiss()
    );
    assert!(ErasedSearch::execute(&bridge, "other", None).is_err());
    // A press the component's `update` has no use for answers nothing.
    assert_eq!(
        Gadget::handle_shortcut(&bridge, "id", None).expect("the press is taken"),
        NativeOutcome::none()
    );
}

#[test]
fn a_stats_item_answers_the_facts_of_the_tree() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("query-only-gadget", tmp.path());

    let tree = Gadget::stats(&bridge, "facts").expect("a valid tree");

    assert_eq!(
        crate::test_trees::stat_facts(&tree),
        [("Count".to_owned(), "3".to_owned())]
    );
}

#[test]
fn a_query_receives_its_request_record() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("query-only-gadget", tmp.path());

    let response = ErasedSearch::search(
        &bridge,
        "echo",
        Some("zz:"),
        SearchOrder::of_a_first_search(),
    )
    .expect("a response");
    let GadgetResponse::Results(rows) = response else {
        panic!("rows expected");
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "echo|zz:");
}

#[test]
fn may_offer_inline_follows_the_inline_view_permission() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let permitted = bridge_with_manifest_extra("[permissions]\ninline-view = true\n", tmp.path());
    let plain = test_bridge("minimal-gadget", tmp.path()).expect("bridge");

    assert!(Gadget::may_offer_inline(&permitted));
    assert!(!Gadget::may_offer_inline(&plain));
}

#[test]
fn a_gadget_answers_the_root_query_unless_its_manifest_leaves_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let plain = test_bridge("minimal-gadget", tmp.path()).expect("bridge");
    let leaves = bridge_with_manifest_extra("[query]\nroot = false\n", tmp.path());
    let stays = bridge_with_manifest_extra("[query]\nroot = true\n", tmp.path());

    assert!(Gadget::answers_root_query(&plain), "a missing table asks");
    assert!(Gadget::answers_root_query(&stays));
    assert!(!Gadget::answers_root_query(&leaves));
}

/// Two searches of a gadget that may show an inline view, made in the
/// orders `first` and `second`: `first` registers with the instance,
/// then `second`, while the test holds the store, so both wait for it
/// when they are not skipped at once. The answers of both.
fn two_searches_in_order(
    first: SearchOrder,
    second: SearchOrder,
) -> (Option<GadgetResponse>, Option<GadgetResponse>) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, probe) = probed(bridge_with_manifest_extra(
        "[permissions]\ninline-view = true\n",
        tmp.path(),
    ));
    let bridge = Arc::new(bridge);
    Gadget::enable(&*bridge).expect("enables");
    let instance = bridge.slot.current_instance().expect("the gadget runs");
    let (registered_tx, registered) = std::sync::mpsc::channel();
    let registered_tx = Mutex::new(registered_tx);
    *probe.search_registered.lock().expect("not poisoned") = Some(Box::new(move || {
        torchsnap_base::best_effort::discard(
            registered_tx.lock().expect("not poisoned").send(()),
            "the test listens until both searches registered",
        );
    }));
    let wait = std::time::Duration::from_secs(10);
    let search = |order: SearchOrder| {
        let bridge = Arc::clone(&bridge);
        std::thread::spawn(move || ErasedSearch::search(&*bridge, "q", None, order))
    };

    let store = instance.store.lock().expect("store not poisoned");
    let first = search(first);
    registered
        .recv_timeout(wait)
        .expect("the first search registers");
    let second = search(second);
    registered
        .recv_timeout(wait)
        .expect("the second search registers");
    drop(store);

    let first = first.join().expect("the first search does not panic");
    let second = second.join().expect("the second search does not panic");
    bridge.disable();
    (first, second)
}

/// What the minimal gadget answers when it is asked.
fn answered(response: &Option<GadgetResponse>) -> bool {
    matches!(
        response,
        Some(GadgetResponse::WithInline {
            inline: torchsnap_gadget_services::host_api::commands::types::InlineAnswer::None,
            results: None,
        })
    )
}

/// The orders of three searches of the host, oldest first: two of one
/// generation, then the keystroke search of the next one.
fn three_host_orders() -> [SearchOrder; 3] {
    let earlier =
        torchsnap_gadget_services::host_api::search_order::SearchGeneration::default().next();
    let later = earlier.next();
    [
        SearchOrder {
            generation: earlier,
            sequence: 1,
        },
        SearchOrder {
            generation: earlier,
            sequence: 2,
        },
        SearchOrder {
            generation: later,
            sequence: 0,
        },
    ]
}

/// A search that a newer one overtook while it waited for the store was
/// not asked. For a gadget that may show an inline view, an answer
/// without one would take the view on screen back.
#[test]
fn an_overtaken_search_of_an_inline_gadget_answers_nothing() {
    let [older, _, newer] = three_host_orders();

    let (first, second) = two_searches_in_order(older, newer);

    assert!(first.is_none(), "the overtaken search answered {first:?}");
    assert!(answered(&second), "{second:?}");
}

/// A search of an older generation that reaches the gadget after a
/// newer one, as one a stale fan-out or refresh still makes, is the
/// one skipped.
#[test]
fn a_search_of_an_older_generation_that_comes_later_answers_nothing() {
    let [older, _, newer] = three_host_orders();

    let (first, second) = two_searches_in_order(newer, older);

    assert!(answered(&first), "the newer search answered {first:?}");
    assert!(second.is_none(), "the older search answered {second:?}");
}

#[test]
fn of_two_refreshes_of_one_generation_the_later_one_answers() {
    let [earlier, later, _] = three_host_orders();

    let (first, second) = two_searches_in_order(later, earlier);

    assert!(answered(&first), "the later refresh answered {first:?}");
    assert!(second.is_none(), "the earlier refresh answered {second:?}");
}

#[test]
fn a_component_with_only_lifecycle_and_gadget_events_takes_a_press() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("events-only-gadget", tmp.path());

    assert_eq!(
        Gadget::handle_shortcut(&bridge, "open-settings", None).expect("the press is delivered"),
        NativeOutcome::open_settings()
    );
    assert!(Gadget::handle_shortcut(&bridge, "other", None).is_err());
    assert!(ErasedSearch::entries(&bridge).is_empty());
}

#[test]
fn a_component_without_lifecycle_is_refused_naming_the_interface() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("no-lifecycle-gadget", tmp.path()).expect("bridge construction");

    let error = Gadget::enable(&bridge).expect_err("lifecycle is required");

    assert!(
        format!("{error:#}").contains(&format!(
            "the gadget does not export {}",
            wit_name("lifecycle")
        )),
        "{error:#}"
    );
}

#[test]
fn an_export_with_the_hosts_name_and_another_type_is_refused_naming_the_interface() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("changed-type-gadget", tmp.path()).expect("bridge construction");

    let error = Gadget::enable(&bridge).expect_err("the search type differs");

    let chain = format!("{error:#}");
    assert!(
        chain.contains(&format!("type-checking export {}", wit_name("query"))),
        "{chain}"
    );
}

#[test]
fn a_lifecycle_with_the_hosts_name_and_another_type_is_refused_naming_the_interface() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("changed-lifecycle-gadget", tmp.path()).expect("bridge construction");

    let error = Gadget::enable(&bridge).expect_err("the enable type differs");

    let chain = format!("{error:#}");
    assert!(
        chain.contains(&format!("type-checking export {}", wit_name("lifecycle"))),
        "{chain}"
    );
    assert!(!bridge.instance_is_some());
}

/// The requests fixture, which describes the prefix `rq:`, under
/// `context`.
fn bridge_describing_rq(
    context: Option<PrefixContext>,
    app_data_dir: &std::path::Path,
) -> WasmGadgetBridge {
    let bridge = test_bridge("requests-gadget", app_data_dir).expect("bridge construction");
    match context {
        Some(context) => bridge.with_prefix_context(context),
        None => bridge,
    }
}

fn bundled(prefixes: &[&str]) -> PrefixContext {
    PrefixContext::Other(prefixes.iter().map(|p| (*p).to_owned()).collect())
}

#[test]
fn enable_refuses_a_prefix_under_a_bundled_one_names_it_and_tears_the_gadget_down() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_describing_rq(Some(bundled(&["rq"])), tmp.path());

    let error = Gadget::enable(&bridge).expect_err("`rq:` sits under `rq`");

    let text = format!("{error:#}");
    assert!(text.contains("`rq:`") && text.contains("`rq`"), "{text}");
    assert!(
        bridge.current_instance().is_none(),
        "the instance that described the prefix is gone"
    );
    assert!(Gadget::search_prefixes(&bridge).is_empty());
}

#[test]
fn the_api_message_wins_over_a_prefix_under_a_bundled_one() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest("requests-gadget", tmp.path(), |manifest| {
        manifest.gadget.api = api::GADGET_PACKAGE_API.newer_track();
    })
    .with_prefix_context(bundled(&["rq"]));

    let error = Gadget::enable(&bridge).expect_err("the next minor is newer");

    assert!(
        format!("{error:#}").contains("needs a newer version of Torchsnap"),
        "{error:#}"
    );
}

#[test]
fn enable_accepts_the_same_prefix_as_a_bundled_gadget_and_unrelated_ones() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_describing_rq(Some(bundled(&["rq:", "x:"])), tmp.path());
    Gadget::enable(&bridge).expect("equal and unrelated prefixes enable");
    assert_eq!(&*Gadget::search_prefixes(&bridge), ["rq:"]);
}

#[test]
fn a_bundled_gadget_is_not_checked_against_the_bundled_prefixes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_describing_rq(Some(PrefixContext::Bundled), tmp.path());
    Gadget::enable(&bridge).expect("a bundled gadget is the reference");
}

#[test]
fn a_bridge_without_a_prefix_context_checks_only_the_shape() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_describing_rq(None, tmp.path());
    Gadget::enable(&bridge).expect("`rq:` has a valid shape");
}

#[test]
fn a_component_without_gadget_events_claims_no_prefix() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("lifecycle-only-gadget", tmp.path());
    assert!(Gadget::search_prefixes(&bridge).is_empty());
}

#[test]
fn a_failure_to_instantiate_that_names_no_gadget_api_keeps_its_own_message() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("failing-enable-gadget", tmp.path()).expect("bridge");

    let error = Gadget::enable(&bridge).expect_err("the guest enable fails");

    assert!(
        !format!("{error:#}").contains("version of Torchsnap"),
        "{error:#}"
    );
}

const TWO_SHORTCUTS: &str = "[shortcuts]\n\
        open-history = { label = \"Open History\", default = \"CmdOrCtrl+Shift+H\" }\n\
        quick-add = { label = \"Quick Add\", default = \"Alt+Q\" }\n";

#[test]
fn shortcuts_come_from_the_manifest() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest_extra(TWO_SHORTCUTS, tmp.path());

    let mut shortcuts = Gadget::shortcuts(&bridge);
    shortcuts.sort_by(|a, b| a.id.cmp(&b.id));
    let summary: Vec<_> = shortcuts
        .iter()
        .map(|s| (&*s.id, &*s.label, &*s.default_shortcut, &*s.settings_key))
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "open-history",
                "Open History",
                "CmdOrCtrl+Shift+H",
                "shortcut.open-history"
            ),
            ("quick-add", "Quick Add", "Alt+Q", "shortcut.quick-add"),
        ]
    );
}

#[test]
fn a_manifest_without_shortcuts_declares_none() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
    assert!(Gadget::shortcuts(&bridge).is_empty());
}

#[test]
fn shortcut_defaults_are_stored_under_the_keys_settings_pages_use() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_with_manifest_extra(TWO_SHORTCUTS, tmp.path());

    let store: Arc<dyn torchsnap_base::settings::SettingsStore> = Arc::new(
        torchsnap_base::settings::FileSettingsStore::open(
            tmp.path().join("settings.json"),
            torchsnap_base::settings::Durability::Synced,
        )
        .expect("opens settings"),
    );
    let prefix = "gadgets.minimal-gadget.";
    let init = SettingsInit::from_store(&store, prefix);
    Gadget::initialize_settings(&bridge, init).apply(&store, prefix);

    assert_eq!(
        store.get("gadgets.minimal-gadget.shortcut.open-history"),
        Some(serde_json::json!("CmdOrCtrl+Shift+H"))
    );
    assert_eq!(
        store.get("gadgets.minimal-gadget.shortcut.quick-add"),
        Some(serde_json::json!("Alt+Q"))
    );
}

/// The id of the press the shortcut fixture's guest saw last.
fn last_press_seen_by_guest(bridge: &WasmGadgetBridge) -> serde_json::Value {
    let reply = bridge
        .current_instance()
        .expect("the gadget runs")
        .probe("last", "")
        .expect("the call does not trap")
        .expect("the fixture answers `last`");
    serde_json::from_str(&reply).expect("the fixture answers JSON")
}

#[test]
fn a_shortcut_press_reaches_the_gadget_and_returns_its_outcome() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");
    assert_eq!(last_press_seen_by_guest(&bridge), "none");

    let outcome =
        Gadget::handle_shortcut(&bridge, "open-history", None).expect("the press is delivered");

    assert_eq!(outcome, NativeOutcome::open_settings());
    assert_eq!(last_press_seen_by_guest(&bridge), "open-history");
}

#[test]
fn a_press_the_gadget_answers_with_nothing_returns_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");

    let outcome =
        Gadget::handle_shortcut(&bridge, "quick-add", None).expect("the press is delivered");

    assert_eq!(outcome, NativeOutcome::none());
    assert_eq!(last_press_seen_by_guest(&bridge), "quick-add");
}

#[test]
fn a_gadget_error_on_a_press_is_returned() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");
    Gadget::enable(&bridge).expect("the fixture enables");

    let error = Gadget::handle_shortcut(&bridge, "refuse", None)
        .expect_err("the guest refuses this shortcut");

    assert!(format!("{error:#}").contains("refused"), "{error:#}");
}

#[test]
fn a_press_on_a_disabled_gadget_is_an_error() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");

    assert!(Gadget::handle_shortcut(&bridge, "open-history", None).is_err());
}

#[test]
fn new_builds_app_icon_resolver_iff_icon_cache_provisioned() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let without_cache = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
    assert!(!without_cache.has_app_icon_resolver());

    let caps_with_cache = Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        icon_cache: Some(Arc::new(
            torchsnap_gadget_services::caps::IconCacheCap::new(tmp.path().join("icon-cache")),
        )),
        ..test_caps_inner()
    });
    let with_cache = test_bridge_with_caps("minimal-gadget", tmp.path(), caps_with_cache)
        .expect("bridge construction");
    assert!(with_cache.has_app_icon_resolver());
}

#[test]
fn the_icon_gate_allows_favicons_iff_website_metadata_is_provisioned() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let without = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
    assert!(!without.slot.icon_grants().favicons);

    let service =
        torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService::new(
            tmp.path().join("metadata"),
            &torchsnap_base::settings::notifier::SettingsNotifier::new(),
            30,
        )
        .expect("construct the metadata service");
    let caps = Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        website_metadata: Some(Arc::new(
            torchsnap_gadget_services::caps::WebsiteMetadataCap::new(Arc::new(service)),
        )),
        ..test_caps_inner()
    });
    let with =
        test_bridge_with_caps("minimal-gadget", tmp.path(), caps).expect("bridge construction");
    assert!(with.slot.icon_grants().favicons);
}

#[test]
fn new_surfaces_compile_errors() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bad_gadget_dir = tmp.path().join("bad-gadget");
    std::fs::create_dir_all(&bad_gadget_dir).expect("mkdir");
    std::fs::write(
        bad_gadget_dir.join("manifest.toml"),
        r#"
[gadget]
id = "bad-gadget"
name = "Bad Gadget"
description = "broken wasm"
version = "0.0.0"
wasm = "bad.wasm"
icon = "heroicons:x-mark"
api = "0.18"
"#,
    )
    .expect("write manifest");
    std::fs::write(bad_gadget_dir.join("bad.wasm"), b"not a wasm file at all")
        .expect("write bad wasm");

    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&bad_gadget_dir).expect("open directory"));
    let manifest = source.manifest().clone();
    let app_data = tempfile::tempdir().expect("tempdir");

    let compile_cache = shared_compile_cache(&source);
    let result = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        quiet_console(),
        source,
        app_data.path(),
        compile_cache,
        test_caps(),
    );
    // Construction is lazy — the error surfaces on first
    // acquire/instantiate, not at bridge construction time.
    let bridge = result.expect("lazy construction succeeds");
    assert!(bridge.ensure_instance().is_err());
}

#[test]
fn cap_requests_surfaces_missing_migration_file() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let gadget_dir = tmp.path().join("sql-gadget");
    std::fs::create_dir_all(&gadget_dir).expect("mkdir");

    // Copy the minimal-gadget wasm so the compile step
    // passes; we want the migration-read step to fail.
    let wasm_src = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
    std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

    std::fs::write(
        gadget_dir.join("manifest.toml"),
        r#"
[gadget]
id = "sql-gadget"
name = "SQL Gadget"
description = "missing migration"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"
api = "0.18"

[storage.sql]
migrations = ["migrations/001_init.sql"]
"#,
    )
    .expect("write manifest");

    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
    let manifest = source.manifest().clone();

    let result = WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source);
    let err = result.err().expect("missing migration file must error");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("001_init.sql"),
        "error should name the missing migration (got: {msg})"
    );
}

/// The SQL storage request carries the bound of `[storage.sql]
/// max-size`, held to the host's cap.
#[test]
fn cap_requests_carry_the_manifest_s_database_bound() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bound_of = |max_size: &str| {
        let gadget_dir = tmp.path().join(format!("sql-gadget-{}", max_size.len()));
        std::fs::create_dir_all(&gadget_dir).expect("mkdir");
        std::fs::copy(
            std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm"),
            gadget_dir.join("minimal_gadget.wasm"),
        )
        .expect("copy wasm");
        std::fs::write(
            gadget_dir.join("manifest.toml"),
            format!(
                r#"
[gadget]
id = "sql-gadget"
name = "SQL Gadget"
description = "a bound"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"
api = "0.18"

[storage.sql]
migrations = []
{max_size}
"#
            ),
        )
        .expect("write manifest");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
        let manifest = source.manifest().clone();
        let requests = WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source)
            .expect("the requests build");
        requests
            .into_iter()
            .find_map(|request| match request {
                torchsnap_gadget_services::caps::CapRequest::SqlStorage { config } => {
                    Some(config.max_bytes)
                }
                _ => None,
            })
            .expect("a SQL storage request")
    };

    assert_eq!(
        bound_of(""),
        torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES
    );
    assert_eq!(bound_of(r#"max-size = "1 GiB""#), 1024 * 1024 * 1024);
    assert_eq!(
        bound_of(r#"max-size = "64 GiB""#),
        torchsnap_gadget_manifest::storage::MAX_DATABASE_BYTES
    );
}

/// The cap requests of a gadget directory that holds the minimal
/// component and `manifest_tail` after the `[gadget]` table.
fn requests_for_manifest(manifest_tail: &str) -> Vec<torchsnap_gadget_services::caps::CapRequest> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let gadget_dir = tmp.path().join("requests-gadget");
    std::fs::create_dir_all(&gadget_dir).expect("mkdir");
    std::fs::copy(
        std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm"),
        gadget_dir.join("minimal_gadget.wasm"),
    )
    .expect("copy wasm");
    std::fs::write(
        gadget_dir.join("manifest.toml"),
        format!(
            "[gadget]\nid = \"requests-gadget\"\nname = \"Requests\"\n\
                 description = \"asks for caps\"\nversion = \"0.0.0\"\n\
                 wasm = \"minimal_gadget.wasm\"\nicon = \"heroicons:circle-stack\"\n\
                 api = \"{}\"\n{manifest_tail}",
            api::GADGET_PACKAGE_API.track()
        ),
    )
    .expect("write manifest");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
    let manifest = source.manifest().clone();
    WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source).expect("the requests build")
}

#[test]
fn a_storage_table_alone_asks_for_sql_storage() {
    let requests = requests_for_manifest("\n[storage.sql]\nmigrations = []\n");
    assert!(
        requests.iter().any(|request| matches!(
            request,
            torchsnap_gadget_services::caps::CapRequest::SqlStorage { .. }
        )),
        "{} requests",
        requests.len()
    );
}

#[test]
fn a_manifest_without_a_storage_table_asks_for_no_sql_storage() {
    let requests = requests_for_manifest("");
    assert!(!requests.iter().any(|request| matches!(
        request,
        torchsnap_gadget_services::caps::CapRequest::SqlStorage { .. }
    )),);
}

#[test]
fn every_wasm_gadget_asks_for_settings_and_frecency() {
    for tail in ["", "\n[permissions]\nclipboard = true\n"] {
        let requests = requests_for_manifest(tail);
        assert!(
            requests.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::Settings
            )),
            "{tail:?}: no settings request"
        );
        assert!(
            requests.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::Frecency
            )),
            "{tail:?}: no frecency request"
        );
    }
}

#[test]
fn the_app_icons_key_asks_for_the_icon_cache() {
    let with = requests_for_manifest("\n[permissions]\napp-icons = true\n");
    assert!(with.iter().any(|request| matches!(
        request,
        torchsnap_gadget_services::caps::CapRequest::IconCache
    )));
    for tail in ["", "\n[permissions]\nclipboard = true\n"] {
        let without = requests_for_manifest(tail);
        assert!(
            !without.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::IconCache
            )),
            "{tail:?}"
        );
    }
}

#[test]
fn the_website_metadata_key_asks_for_the_metadata_service() {
    let with = requests_for_manifest("\n[permissions]\nwebsite-metadata = true\n");
    assert!(with.iter().any(|request| matches!(
        request,
        torchsnap_gadget_services::caps::CapRequest::WebsiteMetadata
    )));
    for tail in ["", "\n[permissions]\nclipboard = true\n"] {
        let without = requests_for_manifest(tail);
        assert!(
            !without.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::WebsiteMetadata
            )),
            "{tail:?}"
        );
    }
}

#[test]
fn the_app_commands_key_asks_for_the_commands_it_names() {
    let with =
        requests_for_manifest("\n[permissions]\napp-commands = [\"quit\", \"open-settings\"]\n");
    let granted = with.iter().find_map(|request| match request {
        torchsnap_gadget_services::caps::CapRequest::AppCommands { permissions } => {
            Some(permissions.iter().map(|command| command.name()).collect())
        }
        _ => None,
    });
    assert_eq!(granted, Some(vec!["quit", "open-settings"]));
    for tail in ["", "\n[permissions]\napp-commands = []\n"] {
        let without = requests_for_manifest(tail);
        assert!(
            !without.iter().any(|request| matches!(
                request,
                torchsnap_gadget_services::caps::CapRequest::AppCommands { .. }
            )),
            "{tail:?}"
        );
    }
}

#[test]
fn ensure_instance_creates_and_is_idempotent() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");

    let first = bridge.ensure_instance().expect("first ensure");
    assert!(bridge.instance_is_some());

    let second = bridge.ensure_instance().expect("second ensure");
    assert!(
        Arc::ptr_eq(&first, &second),
        "repeated ensure_instance should return the same Arc"
    );
}

#[test]
fn take_instance_clears_slot() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");

    assert!(bridge.take_instance().is_none());

    bridge.ensure_instance().expect("create instance");
    assert!(bridge.instance_is_some());

    assert!(bridge.take_instance().is_some());
    assert!(!bridge.instance_is_some());
}

#[test]
fn re_instantiate_after_take_produces_new_instance() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");

    // Keep `first` alive across the comparison. Its `ArcInner`
    // slot stays occupied, so the allocator must hand `second`
    // a different address — making `Arc::ptr_eq` a well-defined
    // identity check. Dropping `first` before re-ensuring would
    // free the slot and let the allocator legally reuse the
    // same address, turning this into an allocator-dependent
    // flake rather than a real invariant.
    let first = bridge.ensure_instance().expect("first ensure");
    let _ = bridge.take_instance();
    let second = bridge.ensure_instance().expect("second ensure");

    assert!(
        !Arc::ptr_eq(&first, &second),
        "re-instantiation should produce a distinct Arc"
    );
}

#[test]
fn guest_enable_failure_reports_err() {
    // The fixture's guest `enable()` returns `Err`, which is
    // the signal `Gadget::enable` uses to tear the slot back
    // down.
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("failing-enable-gadget", tmp.path()).expect("bridge construction");

    let instance = bridge.ensure_instance().expect("instantiate");
    assert!(instance.enable().is_err());

    drop(instance);
    assert!(bridge.take_instance().is_some());
    assert!(!bridge.instance_is_some());
}

#[test]
fn guest_enable_failure_carries_the_gadgets_message() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("failing-enable-gadget", tmp.path()).expect("bridge construction");

    let error = bridge
        .ensure_instance()
        .expect("instantiate")
        .enable()
        .expect_err("the fixture's enable fails");

    assert_eq!(
        error
            .downcast_ref::<torchsnap_gadget_services::host_api::gadget_contract::GadgetMessage>()
            .map(|m| m.0.as_str()),
        Some("failing-enable-gadget: enable() intentionally fails")
    );
    assert!(format!("{error:#}").starts_with("gadget enable() returned error: "));
}

/// The launcher footer shows this error as `Display` words it: the
/// whole chain. A trap gives the footer one line, the step and the
/// trap itself, which is the `unreachable` instruction a guest
/// panic executes. The backtrace goes to the console record of the
/// call. The panic message goes to the guest's stderr and is in
/// neither.
#[test]
fn a_trap_during_execute_gives_the_footer_one_line_and_the_log_the_backtrace() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-execute-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    let error = bridge
        .ensure_instance()
        .expect("instantiate")
        .update(&[act("anything")])
        .expect_err("the fixture's execute traps");

    let footer = format!("{error:#}");
    assert_eq!(
        footer,
        "call the gadget's update(): wasm trap: wasm `unreachable` instruction executed"
    );
    let failed = error
        .chain()
        .find_map(|link| link.downcast_ref::<crate::runtime::instance::GuestCallFailed>())
        .expect("the error carries the typed failure");
    assert_eq!(failed.trap(), Some(wasmtime::Trap::UnreachableCodeReached));
    let record = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.update")
        .expect("the call writes its record");
    assert_eq!(record.level, Level::Error);
    let backtrace = record
        .fields
        .iter()
        .find(|(key, _)| key == "trap")
        .map(|(_, value)| value.to_string())
        .expect("the record carries the trap");
    assert!(
        backtrace.contains("wasm backtrace") && backtrace.contains("execute"),
        "{backtrace}"
    );
}

/// The finish of a successful update is a debug record. At the level of
/// debug the file takes it, and it names the command as written.
#[test]
fn an_action_that_works_names_its_command_in_the_file_at_level_debug() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    collector.set_enabled(false);
    collector.set_file_level(Level::Debug);
    let seen: Arc<Mutex<Vec<torchsnap_base::console::FileRecord>>> = Arc::default();
    let sink = Arc::clone(&seen);
    assert!(collector.set_file_mirror(move |record| {
        sink.lock().expect("never poisoned").push(record.clone());
    }));
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .ensure_instance()
        .expect("instantiate")
        .update(&[act("secret-command")])
        .expect("the minimal gadget takes the action")
        .expect("the minimal gadget answers");

    let records = seen.lock().expect("never poisoned").clone();
    let record = records
        .iter()
        .find(|record| record.target == "gadget.update")
        .expect("the finish reaches the file at level debug");
    assert_eq!(record.level, Level::Debug);
    let events = &record
        .fields
        .iter()
        .find(|(key, _)| *key == "events")
        .expect("the record lists its events")
        .1;
    assert_eq!(events, "\"action secret-command\"");
}

/// ADR 0040: with the console off, the trap's backtrace still reaches
/// the log file, together with the events the call took.
#[test]
fn a_trap_with_the_console_off_reaches_the_file_with_its_backtrace_and_its_events() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-execute-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    collector.set_enabled(false);
    let seen: Arc<Mutex<Vec<torchsnap_base::console::FileRecord>>> = Arc::default();
    let sink = Arc::clone(&seen);
    assert!(collector.set_file_mirror(move |record| {
        sink.lock().expect("never poisoned").push(record.clone());
    }));
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .ensure_instance()
        .expect("instantiate")
        .update(&[act("secret-command")])
        .expect_err("the fixture's execute traps");

    let records = seen.lock().expect("never poisoned").clone();
    let record = records
        .iter()
        .find(|record| record.target == "gadget.update")
        .expect("the trap reaches the file mirror");
    assert_eq!(record.level, Level::Error);
    let backtrace = &record
        .fields
        .iter()
        .find(|(key, _)| *key == "trap")
        .expect("trap")
        .1;
    assert!(backtrace.contains("wasm backtrace"), "{backtrace}");
    assert!(!backtrace.contains('\n'));
    let events = &record
        .fields
        .iter()
        .find(|(key, _)| *key == "events")
        .expect("the record lists its events")
        .1;
    assert_eq!(events, "\"action secret-command\"");
}

/// Events for an update of the events-only gadget, one of every kind a
/// gadget lane delivers, with a URL and a secret in two of them.
fn several_events() -> Vec<Queued> {
    let event = |event| Queued { event, stamp: None };
    vec![
        event(Event::Action(
            "open https://u:pw@h.invalid/p?key=SECRET#f".into(),
        )),
        event(Event::SettingsAction("reset".into())),
        event(Event::Setting {
            key: "manual_token".into(),
            value: "abc".into(),
        }),
        event(Event::Shortcut("open-settings".into())),
        event(Event::Tick("refresh".into())),
    ]
}

const SEVERAL_EVENTS_TEXT: &str = "action open https://u:pw@h.invalid/p?key=SECRET#f, \
    settings-action reset, setting manual_token=abc, shortcut open-settings, \
    tick refresh";

/// The console shows which events a call took, in order and as written,
/// next to the count in the message.
#[test]
fn the_update_record_lists_every_event_it_took_unredacted() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("events-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .ensure_instance()
        .expect("instantiate")
        .update(&several_events())
        .expect("the events-only gadget takes the events")
        .expect("the events-only gadget answers");

    let record = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.update")
        .expect("the call writes its record");
    let events = record
        .fields
        .iter()
        .find(|(key, _)| key == "events")
        .map(|(_, value)| value.to_string())
        .expect("the record lists its events");
    assert_eq!(events, format!("\"{SEVERAL_EVENTS_TEXT}\""));
    assert!(
        record.message.ends_with("took 5 events"),
        "{}",
        record.message
    );
}

/// A call that takes no event has nothing to list.
#[test]
fn an_update_without_events_writes_no_events_field() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("events-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .ensure_instance()
        .expect("instantiate")
        .update(&[])
        .expect("the events-only gadget takes no events")
        .expect("the events-only gadget answers");

    let record = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.update")
        .expect("the call writes its record");
    assert!(record.fields.iter().all(|(key, _)| key != "events"));
    assert!(
        record.message.ends_with("took 0 events"),
        "{}",
        record.message
    );
}

/// The file takes the same text, with the URL as written, on one line.
#[test]
fn the_file_copy_of_the_update_record_keeps_a_url_in_its_events() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("events-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    collector.set_enabled(false);
    collector.set_file_level(Level::Debug);
    let seen: Arc<Mutex<Vec<torchsnap_base::console::FileRecord>>> = Arc::default();
    let sink = Arc::clone(&seen);
    assert!(collector.set_file_mirror(move |record| {
        sink.lock().expect("never poisoned").push(record.clone());
    }));
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");

    bridge
        .ensure_instance()
        .expect("instantiate")
        .update(&several_events())
        .expect("the events-only gadget takes the events")
        .expect("the events-only gadget answers");

    let records = seen.lock().expect("never poisoned").clone();
    let record = records
        .iter()
        .find(|record| record.target == "gadget.update")
        .expect("the finish reaches the file at level debug");
    let events = &record
        .fields
        .iter()
        .find(|(key, _)| *key == "events")
        .expect("the record lists its events")
        .1;
    assert_eq!(events, &format!("\"{SEVERAL_EVENTS_TEXT}\""));
}

/// The text of the field `key` of a console record, `None` when it has none.
fn text_field(record: &torchsnap_base::console::Record, key: &str) -> Option<String> {
    record.fields.iter().find_map(|(name, value)| match value {
        torchsnap_base::console::Value::Text(text) if name == key => Some(text.clone()),
        _ => None,
    })
}

/// The `gadget.update` records of a collector, oldest first.
fn update_records(
    collector: &torchsnap_base::console::Collector,
) -> Vec<Arc<torchsnap_base::console::Record>> {
    collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.update")
        .collect()
}

/// The record of the update that took the action `command`.
fn update_taking(
    collector: &torchsnap_base::console::Collector,
    command: &str,
) -> Arc<torchsnap_base::console::Record> {
    let needle = format!("action {command}");
    update_records(collector)
        .into_iter()
        .find(|record| text_field(record, "events").is_some_and(|text| text.contains(&needle)))
        .expect("the update that took the action wrote its record")
}

fn async_action(mode: &str) -> Queued {
    act(&serde_json::json!({ "Do": mode }).to_string())
}

fn request_thread(number: u64) -> torchsnap_base::console::ThreadKey {
    torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Request, number)
}

/// The thread `request:<n>` is how a request is found: the record of the
/// call that started it and the one that took its completion are both in it.
#[test]
fn a_request_is_in_a_thread_on_the_record_of_the_call_that_started_it_and_on_its_completion() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    lane.enqueue(async_action("sleep-refresh"));
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh of the finished task arrives");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let started = update_taking(&collector, "{\"Do\":\"sleep-refresh\"}");
    assert_eq!(started.threads.len(), 1, "{:?}", started.threads);
    let thread = started.threads[0].clone();
    assert_eq!(text_field(&started, "requests"), None);
    let completed = update_records(&collector)
        .into_iter()
        .find(|record| {
            text_field(record, "events").is_some_and(|events| events.contains("completed"))
        })
        .expect("a later update took the completion");
    assert_eq!(completed.threads, [thread]);
    let events = text_field(&completed, "events").expect("the update lists its events");
    assert!(!events.contains('#'), "{events}");
}

#[test]
fn two_requests_started_in_one_call_are_two_threads_of_its_record_in_order() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, _receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    lane.enqueue(async_action("sleeps:2"));
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let record = update_taking(&collector, "{\"Do\":\"sleeps:2\"}");
    let [first, second] = record.threads.as_slice() else {
        panic!("expected two threads, got {:?}", record.threads);
    };
    let number: u64 = first.id.parse().expect("a request number");
    assert_eq!(*first, request_thread(number));
    assert_eq!(*second, request_thread(number + 1));
}

#[test]
fn a_call_that_starts_nothing_is_in_no_request_thread_after_a_call_that_did() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, _receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    lane.enqueue(async_action("sleeps:2"));
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let later = update_records(&collector)
        .into_iter()
        .find(|record| {
            text_field(record, "events").is_some_and(|text| text.contains("setting theme"))
        })
        .expect("the setting change wrote its record");
    assert_eq!(later.threads, []);
}

#[test]
fn with_the_console_off_a_request_starts_and_completes_and_nothing_is_written() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    collector.set_enabled(false);
    let (bridge, receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    lane.enqueue(async_action("sleep-refresh"));

    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the request completes and its refresh arrives");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    assert!(collector.records().is_empty());
}

/// The fixture that traps in any call on demand, enabled once.
fn enabled_trapping_calls(tmp: &std::path::Path) -> (WasmGadgetBridge, Arc<WasmGadgetInstance>) {
    let bridge = test_bridge("trapping-calls-gadget", tmp).expect("bridge");
    bridge.enable().expect("the fixture enables");
    let instance = bridge
        .current_instance()
        .expect("enabled gadget has an instance");
    (bridge, instance)
}

#[test]
fn the_trapping_calls_fixture_counts_its_enables_and_answers_normal_calls() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, instance) = enabled_trapping_calls(tmp.path());

    let count = instance
        .probe("count", "{}")
        .expect("the call does not trap")
        .expect("the gadget answers");

    assert_eq!(count, "1");
    bridge.disable();
}

// -----------------------------------------------------
// A crashed gadget turns itself off
// -----------------------------------------------------

/// Causes the crash hook was called with.
type Causes = Arc<Mutex<Vec<String>>>;

/// The fixture, enabled, with a crash hook that records its causes.
fn crashing_bridge(tmp: &std::path::Path) -> (WasmGadgetBridge, Causes) {
    let (bridge, _instance) = enabled_trapping_calls(tmp);
    let causes = Causes::default();
    let sink = Arc::clone(&causes);
    bridge.set_crash_hook(Arc::new(move |cause, _op| {
        sink.lock().expect("not poisoned").push(cause);
        true
    }));
    (bridge, causes)
}

/// The records of a trap that turns the gadget off are one operation:
/// the fail record of the call and the `gadget.crash` record carry its id,
/// so the operation chip finds both.
#[test]
fn the_crash_record_carries_the_operation_of_the_call_that_trapped() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("trapping-calls-gadget", tmp.path());
    bridge.enable().expect("the fixture enables");
    bridge.set_crash_hook(Arc::new(|_cause, _op| true));

    bridge.execute("trap", None).expect_err("the call traps");

    let records = collector.records();
    let failed = records
        .iter()
        .find(|record| record.target != "gadget.crash" && record.level == Level::Error)
        .expect("the trapped call writes its fail record");
    let crash = records
        .iter()
        .find(|record| record.target == "gadget.crash")
        .expect("the crash is written");
    assert!(failed.op.is_some(), "the fail record has an operation");
    assert_eq!(crash.op, failed.op);
}

/// The gadget crashed once: its instance is gone, the host heard
/// of it once, and no lane is left.
fn assert_turned_off(bridge: &WasmGadgetBridge, causes: &Causes) {
    assert!(
        !bridge.instance_is_some(),
        "the crashed instance is dropped"
    );
    let causes = causes.lock().expect("not poisoned");
    assert_eq!(causes.len(), 1, "the host hears of the crash once");
    assert!(causes[0].contains("unreachable"), "{}", causes[0]);
    assert!(
        bridge.lane().is_none(),
        "no lane is left, so no timer of the gadget runs"
    );
}

fn a_trap_turns_the_gadget_off(call: impl FnOnce(&WasmGadgetBridge)) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());

    call(&bridge);

    assert_turned_off(&bridge, &causes);
}

#[test]
fn a_trap_in_search_turns_the_gadget_off() {
    a_trap_turns_the_gadget_off(|bridge| {
        assert!(
            bridge
                .search("trap", None, SearchOrder::of_a_first_search())
                .is_none()
        );
    });
}

#[test]
fn a_trap_in_execute_turns_the_gadget_off() {
    a_trap_turns_the_gadget_off(|bridge| {
        bridge.execute("trap", None).expect_err("the call traps");
    });
}

#[test]
fn a_trap_in_a_shortcut_press_turns_the_gadget_off() {
    a_trap_turns_the_gadget_off(|bridge| {
        bridge
            .handle_shortcut("trap", None)
            .expect_err("the call traps");
    });
}

#[test]
fn a_trap_in_a_setting_change_turns_the_gadget_off() {
    a_trap_turns_the_gadget_off(|bridge| {
        // The change is queued and the call runs on the lane's thread.
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        bridge.setting_changed("trap", serde_json::json!(1));
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    });
}

// -----------------------------------------------------
// A gadget that runs past its time limit
// -----------------------------------------------------

/// The bounds fixture, enabled, under limits that stop a loop within
/// a fraction of a second, with a crash hook that records its causes.
fn looping_bridge(tmp: &std::path::Path) -> (Arc<WasmGadgetBridge>, Causes) {
    let limits = crate::runtime::limits::GuestLimits {
        quick: std::time::Duration::from_millis(100),
        long: std::time::Duration::from_millis(300),
        tick: std::time::Duration::from_millis(5),
        ..Default::default()
    };
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("bounds-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
        quiet_console(),
        source,
        tmp,
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    bridge.enable().expect("the fixture enables");
    let causes = Causes::default();
    let sink = Arc::clone(&causes);
    bridge.set_crash_hook(Arc::new(move |cause, _op| {
        sink.lock().expect("not poisoned").push(cause);
        true
    }));
    (Arc::new(bridge), causes)
}

/// Runs `work` on its own thread and gives it ten seconds, so a call
/// that nothing stops fails its test and does not hang the run.
pub(super) fn finishes_within_ten_seconds(work: impl FnOnce() + Send + 'static) {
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
fn cutting_bridge(
    tmp: &std::path::Path,
) -> (
    Arc<WasmGadgetBridge>,
    torchsnap_base::console::Collector,
    Causes,
) {
    cutting_bridge_under(tmp, test_runtime())
}

/// [`cutting_bridge`] on `runtime`.
fn cutting_bridge_under(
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
fn cutting_bridge_configured(
    tmp: &std::path::Path,
    runtime: Arc<WasmRuntime>,
    configure: impl FnOnce(WasmGadgetBridge) -> WasmGadgetBridge,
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
    let bridge = WasmGadgetBridge::new(
        manifest,
        runtime,
        context,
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
    let causes = Causes::default();
    let sink = Arc::clone(&causes);
    bridge.set_crash_hook(Arc::new(move |cause, _op| {
        sink.lock().expect("not poisoned").push(cause);
        true
    }));
    (Arc::new(bridge), collector, causes)
}

/// A turn-off, an uninstall, an update and a quit give a gadget the same
/// time (ADR 44), so a running call is waited for as long as a gadget may
/// take to tear down.
#[test]
fn a_disable_waits_for_a_running_call_as_long_as_a_teardown_may_take() {
    assert_eq!(
        TeardownTimes::default().idle_wait,
        crate::runtime::limits::TEARDOWN_LIMIT
    );
    assert_eq!(
        crate::runtime::limits::TEARDOWN_LIMIT,
        crate::runtime::limits::GuestLimits::default().teardown
    );
}

/// A caller of an action waits the slow time of a long call and the lane's
/// margin once the call started. That is a number of its own, not the
/// teardown time that a turn-off waits for a running call.
#[test]
fn the_default_answer_wait_is_the_long_slow_time_plus_the_margin() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
    let instance = bridge.current_instance().expect("an instance");

    assert_eq!(
        instance.answer_wait(),
        crate::runtime::limits::GuestLimits::default().long_slow
    );
    assert_eq!(
        instance.answer_wait() + crate::runtime::lane::LaneConfig::default().answer_margin,
        std::time::Duration::from_secs(12)
    );
    bridge.disable();
}

#[test]
fn a_disable_cuts_a_looping_action_once_the_idle_wait_is_over() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, causes) = cutting_bridge(tmp.path());
    let instance = bridge.current_instance().expect("an instance");

    let running = Arc::clone(&bridge);
    let action = std::thread::spawn(move || ErasedSearch::execute(&*running, "loop", None));
    let waiting_since = std::time::Instant::now();
    while instance.running_for().is_none() {
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the loop never started"
        );
        std::thread::yield_now();
    }
    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());

    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(5),
        "the cut ends the loop long before its 10 s limit: {:?}",
        disabling.elapsed()
    );
    let answer = action.join().expect("the action thread ends");
    assert!(answer.is_err(), "the cut call has no answer");
    assert!(!bridge.instance_is_some(), "the instance is gone");
    assert!(
        causes.lock().expect("not poisoned").is_empty(),
        "a user's disable is not a crash"
    );
    let warned = warnings(&collector);
    assert!(
        warned
            .iter()
            .any(|message| message.contains("did not stop in time")),
        "{warned:?}"
    );
}

/// A call counts as running from the moment it asks for the store. A
/// disable that found the store taken and no call counted would think the
/// gadget idle and wait out the call's whole limit instead of cutting it.
/// The test holds the store itself, so the search waits for it as long as
/// the test likes.
#[test]
fn a_call_that_waits_for_the_store_counts_as_running() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge_under(
        tmp.path(),
        WasmRuntime::with_limits(
            crate::runtime::Compiler::InProcess,
            crate::runtime::limits::GuestLimits::default(),
        )
        .expect("runtime"),
    );
    let instance = bridge.current_instance().expect("an instance");
    let held = instance.store.lock().expect("store not poisoned");

    let searching = Arc::clone(&bridge);
    let search = std::thread::spawn(move || {
        searching.search("grow-ok", None, SearchOrder::of_a_first_search())
    });
    let counted = eventually(std::time::Duration::from_secs(5), || {
        instance.has_running_calls()
    });
    drop(held);
    search.join().expect("search thread ends");

    assert!(counted, "the search waited for the store without counting");
}

/// A direct `search` is no job of the lane, so the lane is idle while it
/// loops. The disable still sees the running call, waits the idle wait
/// and cuts it, where it would otherwise wait for the call limit.
#[test]
fn a_disable_cuts_a_looping_direct_search_once_the_idle_wait_is_over() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let slow_limits = crate::runtime::limits::GuestLimits {
        quick: std::time::Duration::from_secs(8),
        ..Default::default()
    };
    let (bridge, _collector, causes) = cutting_bridge_under(
        tmp.path(),
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, slow_limits)
            .expect("runtime"),
    );
    let instance = bridge.current_instance().expect("an instance");

    let looping = Arc::clone(&bridge);
    let search =
        std::thread::spawn(move || looping.search("loop", None, SearchOrder::of_a_first_search()));
    let waiting_since = std::time::Instant::now();
    while instance.store.try_lock().is_ok() {
        assert!(
            !search.is_finished(),
            "the search ended without ever holding the store"
        );
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the search never took the store"
        );
        std::thread::yield_now();
    }
    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    std::thread::spawn(move || turning_off.disable());
    let ended = search.join().expect("search thread ends");

    assert!(ended.is_none(), "the cut call has no answer");
    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(5),
        "the cut ends the loop long before its call limit: {:?}",
        disabling.elapsed()
    );
    assert!(
        causes.lock().expect("not poisoned").is_empty(),
        "a user's disable is not a crash"
    );
}

// ---- the published catalog ---------------------------

/// The ids of the entries `bridge` answers the catalog search with.
fn catalog_ids(bridge: &WasmGadgetBridge) -> Vec<String> {
    ErasedSearch::entries(bridge)
        .iter()
        .map(|entry| entry.id.as_str().to_owned())
        .collect()
}

fn catalog_bridge(tmp: &std::path::Path) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let (bridge, collector, _probe) = catalog_bridge_probed(tmp);
    (bridge, collector)
}

/// [`catalog_bridge`] whose probe the test holds, set before its first
/// start.
fn catalog_bridge_probed(
    tmp: &std::path::Path,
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
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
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

fn catalog_records(collector: &torchsnap_base::console::Collector, level: Level) -> Vec<String> {
    collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.catalog" && record.level == level)
        .map(|record| record.message.clone())
        .collect()
}

#[test]
fn the_catalog_published_at_enable_is_the_list_the_host_matches() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    let entries = ErasedSearch::entries(&bridge);

    assert_eq!(entries.len(), 1);
    let greet = &entries[0];
    assert_eq!(greet.id, "greet");
    assert_eq!(greet.title, "Say Hello");
    assert_eq!(greet.subtitle.as_deref(), Some("Hello World WASM gadget"));
    assert_eq!(greet.icon, Some(EntryIcon::Hero("hand-raised".into())));
    assert_eq!(greet.keywords, ["hello", "greet", "test"]);
    assert_eq!(
        greet.actions.primary,
        Some(torchsnap_ui_kit::Action::labeled(
            "Run",
            "\"Greet\"".to_owned()
        ))
    );
    bridge.disable();
}

#[test]
fn every_catalog_search_reads_the_one_list_the_gadget_published() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    let first = ErasedSearch::entries(&bridge);

    assert!(Arc::ptr_eq(&first, &ErasedSearch::entries(&bridge)));
    bridge.disable();
}

#[test]
fn a_gadget_that_does_not_run_has_no_catalog() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    bridge.disable();

    assert!(ErasedSearch::entries(&bridge).is_empty());
}

#[test]
fn the_catalog_answers_while_a_start_builds_its_instance() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, probe) = catalog_bridge_probed(tmp.path());
    bridge.disable();
    let (entered, building) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let released = Mutex::new(released);
    *probe.instantiating.lock().expect("not poisoned") = Some(Box::new(move || {
        torchsnap_base::best_effort::discard(
            entered.send(()),
            "the test may have stopped listening",
        );
        torchsnap_base::best_effort::discard(
            released.lock().expect("not poisoned").recv(),
            "a test that failed drops the release",
        );
    }));
    let bridge = Arc::new(bridge);
    let starting = Arc::clone(&bridge);
    let start = std::thread::spawn(move || Gadget::enable(&*starting));
    building
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the start builds an instance");
    let asking = Arc::clone(&bridge);

    let listed = answers_within_three_seconds(move || ErasedSearch::entries(&*asking));

    assert!(listed.is_empty(), "no instance is in the slot yet");
    release.send(()).expect("the start waits");
    start
        .join()
        .expect("the start does not panic")
        .expect("enables");
    assert_eq!(catalog_ids(&bridge), ["greet"]);
    bridge.disable();
}

#[test]
fn a_publish_from_search_replaces_the_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    assert!(
        bridge
            .search("replace", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert_eq!(catalog_ids(&bridge), ["replaced"]);
    bridge.disable();
}

#[test]
fn a_publish_from_an_update_replaces_the_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    bridge.setting_changed("publish_key", serde_json::json!("b"));
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    assert_eq!(catalog_ids(&bridge), ["b"]);
    bridge.disable();
}

#[test]
fn an_empty_publish_clears_the_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    bridge.search("clear", None, SearchOrder::of_a_first_search());

    assert!(catalog_ids(&bridge).is_empty());
    bridge.disable();
}

#[test]
fn a_refused_publish_keeps_the_list_and_the_gadget_running() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = catalog_bridge(tmp.path());

    bridge.search("refuse", None, SearchOrder::of_a_first_search());

    assert_eq!(catalog_ids(&bridge), ["greet"]);
    let warnings = catalog_records(&collector, Level::Warn);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("catalog.items"), "{}", warnings[0]);
    assert!(bridge.instance_is_some(), "a refusal is no crash");
    bridge.disable();
}

/// Pins that of 100 publishes in one call the last is the list the host
/// keeps.
#[test]
fn a_flood_of_publishes_ends_with_the_last_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());

    bridge.search("flood", None, SearchOrder::of_a_first_search());

    assert_eq!(catalog_ids(&bridge), ["flood-99"]);
    assert!(bridge.instance_is_some(), "the call ended inside its limit");
    bridge.disable();
}

#[test]
fn a_disable_drops_the_list_and_the_next_enable_publishes_again() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());
    bridge.search("replace", None, SearchOrder::of_a_first_search());

    bridge.disable();
    assert!(
        catalog_ids(&bridge).is_empty(),
        "a stopped gadget has no list"
    );

    Gadget::enable(&bridge).expect("enables again");
    assert_eq!(
        catalog_ids(&bridge),
        ["greet"],
        "the new instance published"
    );
    bridge.disable();
}

#[test]
fn a_crash_drops_the_list() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());
    bridge.set_crash_hook(Arc::new(|_cause, _op| true));
    assert_eq!(catalog_ids(&bridge), ["greet"]);

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(!bridge.instance_is_some(), "the trap took the instance");
    assert!(catalog_ids(&bridge).is_empty());
}

#[test]
fn a_publish_into_a_replaced_instance_does_not_reach_the_new_one() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = catalog_bridge(tmp.path());
    let old = bridge.current_instance().expect("an instance");
    bridge.disable();
    Gadget::enable(&bridge).expect("enables again");

    old.with_state_mut(|state| {
        let catalog = state.published.clone().expect("the old store");
        catalog.replace(
            &torchsnap_gadget_ui_host::model::encode_catalog::<&str>(
                &[torchsnap_gadget_ui::ui::item("late", "Late")],
                |m| Ok((*m).to_owned()),
            )
            .tree,
            None,
        );
    });

    assert_eq!(catalog_ids(&bridge), ["greet"]);
    bridge.disable();
}

/// A bounds-gadget bridge whose lane runs a looping action, with the busy
/// times scaled down to `busy`. Returns once the call has run for longer
/// than `busy`.
fn bridge_behind_a_busy_lane(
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
    std::thread::spawn(move || ErasedSearch::execute(&*running, "loop", None));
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
fn answers_within_three_seconds<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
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

#[test]
fn a_search_is_skipped_while_the_lane_call_has_run_too_long() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
    let searching = Arc::clone(&bridge);

    let answer = answers_within_three_seconds(move || {
        searching.search("anything", None, SearchOrder::of_a_first_search())
    });

    assert!(answer.is_none(), "a skipped search gives no answer");
    bridge.disable();
}

#[test]
fn the_published_list_answers_while_the_lane_call_runs_long() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
    let asking = Arc::clone(&bridge);

    let listed = answers_within_three_seconds(move || ErasedSearch::entries(&*asking));

    let titles: Vec<&str> = listed.iter().map(|entry| entry.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Bounded"],
        "the entry bounds-gadget published at enable"
    );
    bridge.disable();
}

#[test]
fn a_quit_cuts_a_call_that_ran_too_long_without_waiting_for_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
    let started = std::time::Instant::now();
    let quitting = Arc::clone(&bridge);

    answers_within_three_seconds(move || {
        Gadget::disable_by(
            &*quitting,
            std::time::Instant::now() + std::time::Duration::from_secs(5),
        );
    });

    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "the idle wait of 5 s was not skipped: {:?}",
        started.elapsed()
    );
    assert!(!bridge.instance_is_some());
}

/// The caller of an action waits the slow time of a background call
/// and its margin, not the call's limit, which only stops the call.
#[test]
fn a_lane_caller_gives_up_at_the_slow_time_and_not_at_the_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let limits = crate::runtime::limits::GuestLimits {
        long: std::time::Duration::from_secs(30),
        long_slow: std::time::Duration::from_millis(100),
        tick: std::time::Duration::from_millis(5),
        ..Default::default()
    };
    // The lane's margin scaled down from its 2 s: the caller then gives up
    // after 200 ms, still far from the call's 30 s limit.
    let (bridge, _collector, _causes) = cutting_bridge_configured(
        tmp.path(),
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
        |bridge| bridge.with_lane_answer_margin(std::time::Duration::from_millis(100)),
    );
    let started = std::time::Instant::now();
    let (answered, answer) = std::sync::mpsc::channel();
    let acting = Arc::clone(&bridge);
    std::thread::spawn(move || {
        torchsnap_base::best_effort::discard(
            answered.send(ErasedSearch::execute(&*acting, "loop", None).is_err()),
            "the test may have given up",
        );
    });

    let failed = answer
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the caller gives up long before the call's limit");

    assert!(failed, "a call that did not answer is an error");
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    bridge.disable();
}

/// An action whose caller stopped waiting goes on, and its answer is
/// carried out as a background call's under the action's stamp.
#[test]
fn a_late_action_answer_shows_its_line_and_drops_what_needs_its_caller() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let limits = crate::runtime::limits::GuestLimits {
        long_slow: std::time::Duration::from_millis(10),
        ..Default::default()
    };
    // The caller gives up after 110 ms, long before the fixture's `late`
    // answers.
    let (bridge, collector, _causes) = cutting_bridge_configured(
        tmp.path(),
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
        |bridge| bridge.with_lane_answer_margin(std::time::Duration::from_millis(100)),
    );
    let applied = recording_sink(&bridge);
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 7,
        user_event_at: std::time::Instant::now(),
    };

    let error = ErasedSearch::execute(&*bridge, "late", Some(stamp))
        .expect_err("the caller stops waiting before the answer");

    assert_eq!(format!("{error:#}"), "the gadget is still working on it");
    let (gadget, late_stamp, effects) = applied
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the late answer is carried out");
    assert_eq!(gadget, "bounds-gadget");
    assert_eq!(late_stamp, Some(stamp));
    assert_eq!(
        effects,
        [Effect::ShowMessage("done".into()), Effect::RerunQuery]
    );
    let lane_warnings: Vec<String> = collector
        .records()
        .into_iter()
        .filter(|record| {
            record.target == "gadget.lane" && record.level == torchsnap_base::console::Level::Warn
        })
        .map(|record| record.message.clone())
        .collect();
    assert!(
        lane_warnings
            .iter()
            .any(|message| message.starts_with("An action answered after")
                && message.ends_with("applied: show-message, rerun-query; dropped: open-settings")),
        "{lane_warnings:?}"
    );
    // The line belongs to the operation of the call that answered late.
    let line = record_saying(&collector, "gadget.lane", "An action answered after");
    assert!(last_update_op(&collector).is_some());
    assert_eq!(line.op, last_update_op(&collector));
    bridge.disable();
}

// ---- a direct call that runs long ----------------------

/// Like [`bridge_behind_a_direct_search`], but returns only once the
/// search has held the store for longer than `busy`, so the call has run
/// too long.
fn bridge_behind_a_long_direct_search(
    tmp: &std::path::Path,
    busy: std::time::Duration,
    query: &'static str,
) -> (
    Arc<WasmGadgetBridge>,
    std::thread::JoinHandle<Option<GadgetResponse>>,
) {
    let (bridge, search) = bridge_behind_a_direct_search(tmp, busy, query);
    let holding_since = std::time::Instant::now();
    while holding_since.elapsed() <= busy {
        std::thread::yield_now();
    }
    (bridge, search)
}

/// A bounds-gadget bridge whose direct `search(query)` runs on a thread of
/// its own, with the busy times scaled down to `busy` and a disable that
/// would wait 5 s for a running call. Returns as soon as the search holds
/// the store, with the search's thread.
fn bridge_behind_a_direct_search(
    tmp: &std::path::Path,
    busy: std::time::Duration,
    query: &'static str,
) -> (
    Arc<WasmGadgetBridge>,
    std::thread::JoinHandle<Option<GadgetResponse>>,
) {
    // A search limit far above the test's waits, so only a skip or a cut
    // ends the call early.
    let limits = crate::runtime::limits::GuestLimits {
        quick: std::time::Duration::from_secs(30),
        ..Default::default()
    };
    let (bridge, _collector, _causes) = cutting_bridge_under(
        tmp,
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
    );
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
    let search =
        std::thread::spawn(move || running.search(query, None, SearchOrder::of_a_first_search()));
    let waiting_since = std::time::Instant::now();
    while instance.store.try_lock().is_ok() {
        assert!(
            !search.is_finished(),
            "the search ended without ever holding the store"
        );
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the search never took the store"
        );
        std::thread::yield_now();
    }
    (bridge, search)
}

#[test]
fn a_search_is_skipped_while_a_direct_search_has_run_too_long() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _looping) = bridge_behind_a_long_direct_search(
        tmp.path(),
        std::time::Duration::from_millis(50),
        "loop",
    );
    let searching = Arc::clone(&bridge);

    let answer = answers_within_three_seconds(move || {
        searching.search("grow-ok", None, SearchOrder::of_a_first_search())
    });

    assert!(answer.is_none(), "a skipped search gives no answer");
    bridge.disable();
}

/// A call that has not run long yet is waited for: the search after it
/// answers for the query typed last.
#[test]
fn a_search_waits_for_a_call_that_has_not_run_long() {
    let tmp = tempfile::tempdir().expect("tempdir");
    // A busy time far above the first call's 300 ms sleep, so that call
    // never counts as having run too long.
    let (bridge, sleeping) =
        bridge_behind_a_direct_search(tmp.path(), std::time::Duration::from_secs(5), "sleep-300ms");
    let searching = Arc::clone(&bridge);
    let behind_since = std::time::Instant::now();

    answers_within_three_seconds(move || {
        searching.search("grow-ok", None, SearchOrder::of_a_first_search())
    });

    // The first call took the store just before, so a search that waits
    // for it returns only after most of its sleep. A skipped one returns at
    // once; `grow-ok` answers nothing either way, so only the time tells.
    let waited = behind_since.elapsed();
    assert!(
        waited >= std::time::Duration::from_millis(150),
        "the second search answered after {waited:?}, before the first one's sleep was over"
    );
    sleeping.join().expect("the first search ends");
    bridge.disable();
}

#[test]
fn a_disable_cuts_a_direct_call_that_ran_too_long_at_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _looping) = bridge_behind_a_long_direct_search(
        tmp.path(),
        std::time::Duration::from_millis(50),
        "loop",
    );
    let started = std::time::Instant::now();
    let quitting = Arc::clone(&bridge);

    answers_within_three_seconds(move || {
        Gadget::disable_by(
            &*quitting,
            std::time::Instant::now() + std::time::Duration::from_secs(5),
        );
    });

    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "the idle wait of 5 s was not skipped: {:?}",
        started.elapsed()
    );
    assert!(!bridge.instance_is_some());
}

/// What reaches the gadget's effect sink, read by a test.
fn recording_sink(bridge: &WasmGadgetBridge) -> std::sync::mpsc::Receiver<Applied> {
    let (sender, applied) = std::sync::mpsc::channel();
    Gadget::set_effect_sink(bridge, Arc::new(RecordingSink(Mutex::new(sender))));
    applied
}

/// The gadget asks the host to search `gadget` again, as `rerun-query`
/// does.
fn assert_refresh_asked(applied: &std::sync::mpsc::Receiver<Applied>, gadget: &str) {
    let (asking, stamp, effects) = applied
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the gadget is searched again");
    assert_eq!(asking, gadget);
    assert_eq!(stamp, None);
    assert_eq!(effects, [Effect::RerunQuery]);
}

#[test]
fn a_skipped_search_is_asked_again_when_the_call_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, sleeping) = bridge_behind_a_long_direct_search(
        tmp.path(),
        std::time::Duration::from_millis(50),
        "sleep-300ms",
    );
    let applied = recording_sink(&bridge);

    assert!(
        bridge
            .search("grow-ok", None, SearchOrder::of_a_first_search())
            .is_none(),
        "skipped"
    );
    sleeping.join().expect("the first search ends");

    assert_refresh_asked(&applied, "bounds-gadget");
    assert!(applied.try_recv().is_err(), "asked once");
    bridge.disable();
}

#[test]
fn a_call_without_a_skipped_search_asks_for_no_refresh() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
    let applied = recording_sink(&bridge);

    bridge.search("sleep-300ms", None, SearchOrder::of_a_first_search());

    assert!(applied.try_recv().is_err());
    bridge.disable();
}

/// A search skipped while the call that made it busy was ending has
/// missed that call's end: the skip asks for the search itself.
#[test]
fn a_search_owed_after_the_call_ended_is_asked_at_once_and_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
    let applied = recording_sink(&bridge);

    bridge.slot.owe_search(|| false);

    assert_refresh_asked(&applied, "bounds-gadget");
    bridge.slot.pay_owed_search();
    assert!(
        applied.try_recv().is_err(),
        "the end that comes after pays nothing more"
    );
    bridge.disable();
}

#[test]
fn a_search_owed_while_the_call_runs_is_asked_when_it_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
    let applied = recording_sink(&bridge);

    bridge.slot.owe_search(|| true);
    assert!(applied.try_recv().is_err(), "the call still runs");
    bridge.slot.pay_owed_search();

    assert_refresh_asked(&applied, "bounds-gadget");
    bridge.disable();
}

#[test]
fn a_search_skipped_during_the_start_is_asked_again_once_started() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, probe) = catalog_bridge_probed(tmp.path());
    bridge.disable();
    let applied = recording_sink(&bridge);
    *probe.before_instance.lock().expect("not poisoned") = Some(Box::new(|bridge| {
        assert!(
            bridge
                .search("anything", None, SearchOrder::of_a_first_search())
                .is_none()
        );
    }));

    Gadget::enable(&bridge).expect("enables");

    assert_refresh_asked(&applied, "catalog-gadget");
    bridge.disable();
}

/// A start holds the instance slot while it compiles and instantiates
/// the component, which runs guest code under the long call limit. A
/// search in that window answers at once instead of waiting for it.
#[test]
fn a_search_of_a_starting_gadget_answers_at_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, probe) = catalog_bridge_probed(tmp.path());
    bridge.disable();
    let (entered, building) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let released = Mutex::new(released);
    *probe.instantiating.lock().expect("not poisoned") = Some(Box::new(move || {
        torchsnap_base::best_effort::discard(
            entered.send(()),
            "the test may have stopped listening",
        );
        torchsnap_base::best_effort::discard(
            released.lock().expect("not poisoned").recv(),
            "a test that failed drops the release",
        );
    }));
    let bridge = Arc::new(bridge);
    let starting = Arc::clone(&bridge);
    let start = std::thread::spawn(move || Gadget::enable(&*starting));
    building
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the start builds an instance");
    let searching = Arc::clone(&bridge);

    let answer = answers_within_three_seconds(move || {
        searching.search("anything", None, SearchOrder::of_a_first_search())
    });

    assert!(answer.is_none(), "a starting gadget gives no answer");
    release.send(()).expect("the start waits");
    start
        .join()
        .expect("the start does not panic")
        .expect("enables");
    bridge.disable();
}

#[test]
fn abort_calls_cuts_a_call_that_runs_and_leaves_the_instance_in_place() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
    let instance = bridge.current_instance().expect("an instance");

    Gadget::abort_calls(&*bridge);

    assert!(instance.is_aborted(), "the running call is cut");
    assert!(
        bridge.instance_is_some(),
        "the disable that follows still takes the instance"
    );
    bridge.disable();
}

#[test]
fn abort_calls_leaves_an_idle_gadget_alone_so_its_disable_still_runs() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
    let instance = bridge.current_instance().expect("an instance");

    Gadget::abort_calls(&*bridge);

    assert!(
        !instance.is_aborted(),
        "an abort flag would cut the guest's disable() as well"
    );
}

#[test]
fn abort_calls_on_a_disabled_gadget_does_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
    bridge.disable();

    Gadget::abort_calls(&*bridge);

    assert!(!bridge.instance_is_some());
}

/// The start-looping fixture, its `enable()` running on its own thread
/// once the guest computes. Returns the bridge and what `enable()`
/// answers when it ends.
fn bridge_whose_start_loops(
    tmp: &std::path::Path,
) -> (
    Arc<WasmGadgetBridge>,
    std::sync::mpsc::Receiver<anyhow::Result<()>>,
) {
    let bridge = Arc::new(test_bridge("loop-at-enable", tmp).expect("bridge"));
    let (sender, answer) = std::sync::mpsc::channel();
    let starting = Arc::clone(&bridge);
    std::thread::spawn(move || {
        torchsnap_base::best_effort::discard(
            sender.send(Gadget::enable(&*starting)),
            "the test gave up waiting and dropped the receiver",
        );
    });
    let waiting_since = std::time::Instant::now();
    loop {
        let guest_runs = bridge
            .current_instance()
            .is_some_and(|instance| !instance.wait_no_calls(std::time::Duration::ZERO));
        if guest_runs {
            break;
        }
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the guest never began its start"
        );
        std::thread::yield_now();
    }
    (bridge, answer)
}

/// Expects the start to end in an error within three seconds, far
/// short of the time limit, with the instance and the lane gone.
fn assert_start_was_cut(
    bridge: &WasmGadgetBridge,
    answer: &std::sync::mpsc::Receiver<anyhow::Result<()>>,
) {
    let started = answer
        .recv_timeout(std::time::Duration::from_secs(3))
        .expect("the start ran on to its time limit");
    assert!(started.is_err(), "a cut start does not enable the gadget");
    assert_start_undone(bridge);
}

#[test]
fn a_switch_that_goes_off_while_the_gadget_starts_cuts_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, answer) = bridge_whose_start_loops(tmp.path());

    Gadget::abort_start(&*bridge);

    assert_start_was_cut(&bridge, &answer);
}

#[test]
fn a_quit_cuts_a_start_that_still_runs() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, answer) = bridge_whose_start_loops(tmp.path());

    Gadget::begin_shutdown(&*bridge);

    assert_start_was_cut(&bridge, &answer);
}

#[test]
fn a_switch_that_goes_off_before_the_instance_exists_still_cuts_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");
    let (bridge, probe) = probed(bridge);
    *probe.before_instance.lock().expect("not poisoned") = Some(Box::new(Gadget::abort_start));

    let error = Gadget::enable(&bridge).expect_err("the start was cut before it began");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
}

/// A minimal gadget whose start runs `at_the_end` after its last guest
/// call, and its records.
fn bridge_whose_start_ends_with(
    tmp: &std::path::Path,
    at_the_end: impl Fn(&WasmGadgetBridge) + Send + Sync + 'static,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp);
    let (bridge, probe) = probed(bridge);
    *probe.after_start.lock().expect("not poisoned") = Some(Box::new(at_the_end));
    (bridge, collector)
}

#[test]
fn a_cut_after_the_starts_last_guest_call_undoes_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = bridge_whose_start_ends_with(tmp.path(), Gadget::abort_start);

    let error = Gadget::enable(&bridge).expect_err("the start was cut");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
    assert_eq!(
        guest_disables(&collector),
        0,
        "the cut stopped the store, so the guest's disable cannot run"
    );
}

/// A cut that stopped the instance while the guest's `start` ran ends
/// the start before the gadget describes itself.
#[test]
fn a_cut_during_the_guests_start_ends_the_start_before_the_describe() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
    let (bridge, probe) = probed(bridge);
    *probe.after_guest_start.lock().expect("not poisoned") = Some(Box::new(Gadget::abort_start));

    let error = Gadget::enable(&bridge).expect_err("the start was cut");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    let describes = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.describe")
        .count();
    assert_eq!(describes, 0, "the gadget described itself after the cut");
    assert_start_undone(&bridge);
    assert_eq!(guest_disables(&collector), 0);
}

#[test]
fn a_gadget_whose_start_was_cut_late_starts_on_a_new_instance() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cut: Arc<Mutex<Option<Arc<WasmGadgetInstance>>>> = Arc::default();
    let kept = Arc::clone(&cut);
    let cuts_the_first_start = AtomicBool::new(true);
    let (bridge, _collector) = bridge_whose_start_ends_with(tmp.path(), move |bridge| {
        if cuts_the_first_start.swap(false, Ordering::SeqCst) {
            *kept.lock().expect("not poisoned") = bridge.current_instance();
            Gadget::abort_start(bridge);
        }
    });
    torchsnap_base::best_effort::discard(
        Gadget::enable(&bridge),
        "the next start is what the test looks at",
    );

    Gadget::enable(&bridge).expect("the next start runs");

    let cut = cut
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the first start had an instance");
    let running = bridge.current_instance().expect("the gadget runs");
    assert!(
        !Arc::ptr_eq(&running, &cut),
        "the gadget runs on the instance the cut stopped"
    );
    assert!(!running.is_aborted());
    bridge.disable();
}

#[test]
fn a_late_cut_after_the_instance_already_left_answers_the_error_without_an_undo() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = bridge_whose_start_ends_with(tmp.path(), |bridge| {
        // A crash or a disable took the instance first.
        drop(bridge.take_instance());
        Gadget::abort_start(bridge);
    });

    let error = Gadget::enable(&bridge).expect_err("the start was cut");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
    assert_eq!(guest_disables(&collector), 0);
}

#[test]
fn a_gadget_that_is_not_starting_ignores_an_abort() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("minimal-gadget", tmp.path());

    Gadget::abort_start(&bridge);
    Gadget::disable(&bridge);
    Gadget::enable(&bridge).expect("an abort of no start leaves the next one alone");

    assert!(bridge.instance_is_some());
}

// ---- calls that find no instance -------------------------

/// The level and text of every `gadget.bridge` record of `collector`.
fn bridge_records(collector: &torchsnap_base::console::Collector) -> Vec<(Level, String)> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.bridge")
        .map(|record| (record.level, record.message.clone()))
        .collect()
}

/// A minimal gadget whose start runs `during_start` before its instance
/// exists, the window in which the database opens, and its records.
fn records_of_a_start_that_runs(
    during_start: impl Fn(&WasmGadgetBridge) + Send + Sync + 'static,
) -> Vec<(Level, String)> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
    let (bridge, probe) = probed(bridge);
    *probe.before_instance.lock().expect("not poisoned") = Some(Box::new(during_start));
    Gadget::enable(&bridge).expect("enables");
    bridge.disable();
    bridge_records(&collector)
}

#[test]
fn a_search_dispatched_while_the_gadget_starts_writes_nothing() {
    let records = records_of_a_start_that_runs(|bridge| {
        assert!(
            ErasedSearch::search(bridge, "x", None, SearchOrder::of_a_first_search()).is_none()
        );
    });
    assert_eq!(records, []);
}

#[test]
fn a_stats_call_dispatched_while_the_gadget_starts_writes_a_debug_record() {
    let records = records_of_a_start_that_runs(|bridge| {
        assert!(Gadget::stats(bridge, "item").is_err());
    });
    assert_eq!(
        records,
        [(
            Level::Debug,
            "stats() dispatched while the gadget starts".to_owned()
        )]
    );
}

/// A gadget whose `enable()` failed, and its records.
fn failed_start() -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("failing-enable-gadget", tmp.path());
    Gadget::enable(&bridge).expect_err("the fixture's enable fails");
    (bridge, collector)
}

#[test]
fn a_search_after_a_failed_start_writes_nothing() {
    let (bridge, collector) = failed_start();
    assert!(ErasedSearch::search(&bridge, "x", None, SearchOrder::of_a_first_search()).is_none());
    assert_eq!(bridge_records(&collector), []);
}

#[test]
fn a_stats_call_after_a_failed_start_writes_a_debug_record() {
    let (bridge, collector) = failed_start();
    assert!(Gadget::stats(&bridge, "item").is_err());
    assert_eq!(
        bridge_records(&collector),
        [(
            Level::Debug,
            "stats() dispatched after the gadget failed to start".to_owned()
        )]
    );
}

#[test]
fn a_call_after_a_crash_writes_a_debug_record() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("trapping-calls-gadget", tmp.path());
    Gadget::enable(&bridge).expect("the fixture enables");
    assert!(
        ErasedSearch::search(&bridge, "trap", None, SearchOrder::of_a_first_search()).is_none()
    );

    assert!(Gadget::stats(&bridge, "item").is_err());

    assert_eq!(
        bridge_records(&collector),
        [(
            Level::Debug,
            "stats() dispatched on a crashed gadget".to_owned()
        )]
    );
}

#[test]
fn a_search_of_a_gadget_that_was_never_started_writes_the_bug_record() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());

    assert!(ErasedSearch::search(&bridge, "x", None, SearchOrder::of_a_first_search()).is_none());

    assert_eq!(
        bridge_records(&collector),
        [(
            Level::Error,
            "bug: search() dispatched on disabled gadget".to_owned()
        )]
    );
}

#[test]
fn beginning_the_shutdown_closes_the_lane_and_a_disable_still_ends_the_rest() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    Gadget::begin_shutdown(&bridge);
    assert!(lane.is_closed());

    Gadget::disable_by(
        &bridge,
        std::time::Instant::now() + std::time::Duration::from_secs(3),
    );
    assert!(!bridge.instance_is_some());
    assert!(bridge.lane().is_none());
}

#[test]
fn a_loop_in_search_turns_the_gadget_off_and_names_the_time_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = looping_bridge(tmp.path());

    let looping = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || {
        assert!(
            looping
                .search("loop", None, SearchOrder::of_a_first_search())
                .is_none()
        );
    });

    assert!(!bridge.instance_is_some(), "the instance is dropped");
    let causes = causes.lock().expect("not poisoned");
    assert_eq!(causes.len(), 1, "the host hears of the crash once");
    assert_eq!(
        causes[0],
        "call the gadget's query.answer(): ran longer than its time limit of 100 ms"
    );
}

/// A user's disable that waits for the mutex behind a looping call
/// returns once the deadline has stopped the loop. It took the instance
/// out of the slot first, so the stopped call is not the crash and the
/// host is not told of one; the guest's `disable()` meets the poisoned
/// store.
#[test]
fn a_disable_behind_a_loop_returns_and_the_stopped_call_is_not_a_crash() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = looping_bridge(tmp.path());
    let instance = bridge.current_instance().expect("an instance");

    let looping = Arc::clone(&bridge);
    let search =
        std::thread::spawn(move || looping.search("loop", None, SearchOrder::of_a_first_search()));
    // The loop holds the store mutex from its first instruction on.
    let waiting_since = std::time::Instant::now();
    while instance.store.try_lock().is_ok() {
        assert!(
            !search.is_finished(),
            "the search ended without ever holding the store"
        );
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the search never took the store"
        );
        std::thread::yield_now();
    }
    let disabling = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || disabling.disable());

    assert!(search.join().expect("search thread ends").is_none());
    assert!(!bridge.instance_is_some(), "the instance is gone");
    assert!(
        causes.lock().expect("not poisoned").is_empty(),
        "a user's disable is not a crash"
    );
}

#[test]
fn a_disable_after_the_stopped_loop_finds_nothing_to_do() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = looping_bridge(tmp.path());
    let looping = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || {
        assert!(
            looping
                .search("loop", None, SearchOrder::of_a_first_search())
                .is_none()
        );
    });

    let disabling = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || disabling.disable());

    assert_eq!(causes.lock().expect("not poisoned").len(), 1);
}

#[test]
fn an_error_the_gadget_returns_is_no_crash() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());

    bridge
        .handle_shortcut("anything", None)
        .expect_err("the fixture answers every press with an error");

    assert!(bridge.instance_is_some());
    assert!(causes.lock().expect("not poisoned").is_empty());
}

#[test]
fn a_call_after_the_crash_neither_runs_nor_reports_again() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());
    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(
        bridge
            .search("again", None, SearchOrder::of_a_first_search())
            .is_none()
    );
    bridge
        .execute("again", None)
        .expect_err("no instance is left");

    assert_eq!(causes.lock().expect("not poisoned").len(), 1);
}

#[test]
fn a_gadget_enables_again_with_a_fresh_instance_after_a_crash() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());
    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    bridge.enable().expect("the gadget enables again");

    let instance = bridge.current_instance().expect("a new instance");
    let count = instance
        .probe("count", "{}")
        .expect("the new instance is enterable")
        .expect("the gadget answers");
    assert_eq!(count, "1", "the new instance counts its own enables");
    assert_eq!(causes.lock().expect("not poisoned").len(), 1);
}

#[test]
fn a_search_that_waits_behind_a_trapping_enable_leaves_the_failure_to_enable() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("trapping-calls-gadget", tmp.path()).expect("bridge");
    let causes = Causes::default();
    let sink = Arc::clone(&causes);
    bridge.set_crash_hook(Arc::new(move |cause, _op| {
        sink.lock().expect("not poisoned").push(cause);
        true
    }));
    // `enable()` stores the instance before the guest's `enable()` runs.
    // The guest traps there, which poisons the store, and a search that
    // waited for the store then enters the poisoned instance.
    let instance = bridge.ensure_instance().expect("instantiate");
    instance
        .update(&[act("trap")])
        .expect_err("the guest traps");

    assert!(
        bridge
            .search("anything", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(
        causes.lock().expect("not poisoned").is_empty(),
        "the failed enable owns the failure, not the search that came after it"
    );
    assert!(
        bridge.instance_is_some(),
        "enable() takes the instance down itself"
    );
}

#[test]
fn a_re_enable_between_the_teardown_and_the_hook_keeps_its_instance_and_lane() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = Arc::new(test_bridge("trapping-calls-gadget", tmp.path()).expect("bridge"));
    let in_hook = Arc::downgrade(&bridge);
    bridge.set_crash_hook(Arc::new(move |_cause, _op| {
        if let Some(bridge) = in_hook.upgrade() {
            bridge.enable().expect("the gadget enables again");
        }
        true
    }));
    bridge.enable().expect("the fixture enables");

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(bridge.instance_is_some(), "the new instance stays");
    assert!(bridge.lane().is_some(), "the new instance has its lane");
}

#[test]
fn a_crash_the_host_declines_is_written_without_saying_it_was_turned_off() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-calls-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    bridge.set_crash_hook(Arc::new(|_cause, _op| false));
    bridge.enable().expect("the fixture enables");

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    let record = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.crash")
        .expect("the crash is written");
    assert_eq!(record.message, "Trapping-Calls Test Gadget crashed");
}

#[test]
fn a_crash_writes_one_record_with_the_cause_and_the_backtrace() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-calls-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    bridge.set_crash_hook(Arc::new(|_cause, _op| true));
    bridge.enable().expect("the fixture enables");

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    let crashes: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.crash")
        .collect();
    assert_eq!(crashes.len(), 1, "one crash record");
    let record = &crashes[0];
    assert_eq!(record.level, Level::Error);
    assert_eq!(
        record.message,
        "Trapping-Calls Test Gadget crashed and was turned off"
    );
    let field = |name: &str| {
        record
            .fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.to_string())
            .unwrap_or_else(|| panic!("the record has the field {name}"))
    };
    assert!(
        field("cause").contains("call the gadget's query.answer(): wasm trap"),
        "{}",
        field("cause")
    );
    assert!(
        field("trap").contains("wasm backtrace"),
        "{}",
        field("trap")
    );
}

#[test]
fn a_crash_releases_what_the_host_gave_the_instance() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _causes) = crashing_bridge(tmp.path());
    let instance = bridge.current_instance().expect("enabled");
    assert!(instance.with_state_mut(|state| state.gadget_source.is_some()));

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(
        instance.with_state_mut(|state| state.gadget_source.is_none()),
        "clear_caps ran on the crashed instance"
    );
}

#[test]
fn a_stale_instance_cannot_tear_down_its_successor() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());
    let old = bridge.current_instance().expect("enabled");
    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );
    bridge.enable().expect("the gadget enables again");
    let fresh = bridge.current_instance().expect("a new instance");
    let error = old
        .update(&[act("again")])
        .expect_err("the old store is poisoned");

    assert!(!bridge.slot.quarantine(&old, &error));
    let reported: anyhow::Result<()> = bridge.guest_result(&old, Err(error));

    assert!(reported.is_err(), "the caller still sees the error");
    let stored = bridge.current_instance().expect("the new instance stays");
    assert!(Arc::ptr_eq(&stored, &fresh));
    assert_eq!(causes.lock().expect("not poisoned").len(), 1);
    assert!(bridge.lane().is_some(), "the new instance keeps its lane");
}

#[test]
fn a_crash_and_a_disable_at_once_tear_down_at_most_once() {
    for _ in 0..50 {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = crashing_bridge(tmp.path());

        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert!(
                    bridge
                        .search("trap", None, SearchOrder::of_a_first_search())
                        .is_none()
                );
            });
            scope.spawn(|| bridge.disable());
        });

        assert!(!bridge.instance_is_some());
        let heard = causes.lock().expect("not poisoned").len();
        assert!(heard <= 1, "the host heard of the crash {heard} times");
    }
}

#[test]
fn calls_that_find_the_slot_empty_after_a_crash_are_no_bug() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-calls-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    bridge.enable().expect("the fixture enables");
    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(
        bridge
            .search("again", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    let bridge_errors = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.bridge" && record.level == Level::Error)
        .count();
    assert_eq!(bridge_errors, 0);
}

#[test]
fn instance_drop_releases_memory() {
    // After `take_instance` and every local clone are
    // dropped, the `Weak` must fail to upgrade — proof
    // that nothing is leaking the wasmtime `Store`.
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");

    let instance = bridge.ensure_instance().expect("instantiate");
    let weak = bridge.instance_weak().expect("weak snapshot");
    assert!(weak.upgrade().is_some());

    drop(instance);
    drop(bridge.take_instance().expect("take"));

    assert!(weak.upgrade().is_none());
}

#[test]
fn sql_config_applied_on_each_instance() {
    // Each fresh instance must be able to open its SQL
    // storage — proof that `ensure_instance` re-applied
    // the cached config onto the new `GadgetState`
    // (which would otherwise default to `SqlConfig::None`).
    let tmp = tempfile::tempdir().expect("tempdir");
    let gadget_dir = tmp.path().join("sql-gadget");
    std::fs::create_dir_all(gadget_dir.join("migrations")).expect("mkdir");

    let wasm_src = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
    std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

    std::fs::write(
        gadget_dir.join("migrations/001_init.sql"),
        "CREATE TABLE IF NOT EXISTS probe (id INTEGER PRIMARY KEY);",
    )
    .expect("write migration");
    std::fs::write(
        gadget_dir.join("manifest.toml"),
        r#"
[gadget]
id = "sql-gadget"
name = "SQL Gadget"
description = "gadget with sql config"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"
api = "0.18"

[storage.sql]
migrations = ["migrations/001_init.sql"]
"#,
    )
    .expect("write manifest");

    let app_data = tempfile::tempdir().expect("app data tempdir");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
    let manifest = source.manifest().clone();
    let gadget_id = manifest.gadget.id.as_str();

    // Build caps with actual SQL storage from the source.
    let mut migration_contents = Vec::new();
    if let Some(sql_def) = manifest.storage.as_ref().and_then(|s| s.sql.as_ref()) {
        for path in &sql_def.migrations {
            let bytes = source.read_file(path).expect("read migration");
            migration_contents.push(String::from_utf8(bytes).expect("utf8"));
        }
    }
    let db_path = app_data
        .path()
        .join("gadget-home")
        .join(gadget_id)
        .join("sql")
        .join("storage.sqlite3");
    let caps = test_caps_with_sql(Some(Arc::new(
        torchsnap_gadget_services::caps::SqlStorageCap::new(
            db_path,
            migration_contents,
            std::time::Duration::from_secs(10),
        ),
    )));

    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        quiet_console(),
        source,
        app_data.path(),
        compile_cache,
        caps,
    )
    .expect("bridge construction");

    assert!(matches!(
        bridge.sql_config_for_tests(),
        SqlConfig::Configured { .. }
    ));

    // Two instantiations across an explicit teardown
    // exercise that the bridge retains the SQL config
    // and can build working caps for each.
    let first = bridge.ensure_instance().expect("first ensure");
    assert!(
        build_test_caps(&bridge).sql_storage.is_some(),
        "first caps should have SQL storage"
    );
    first.clear_caps();
    drop(first);
    let _ = bridge.take_instance();

    let second = bridge.ensure_instance().expect("second ensure");
    let caps = build_test_caps(&bridge);
    assert!(
        caps.sql_storage.is_some(),
        "second caps should have SQL storage"
    );
    drop(caps);
    drop(second);
}

// ---- a transaction an instance left open -----------

/// The SQL transaction fixture over a database of its own in
/// `app_data`, and the collector of its records.
fn sql_transaction_bridge(
    app_data: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("sql-transaction-gadget");
    let migration = std::fs::read_to_string(fixture_path.join("migrations/001_init.sql"))
        .expect("read the migration");
    sql_transaction_bridge_migrating(app_data, migration, std::time::Duration::from_secs(10))
}

/// The SQL transaction fixture whose database at
/// `app_data/storage.sqlite3` is brought up by `migration`, which may
/// run for `limit`.
fn sql_transaction_bridge_migrating(
    app_data: &std::path::Path,
    migration: String,
    limit: std::time::Duration,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    sql_transaction_bridge_on(test_runtime(), app_data, migration, limit)
}

/// [`sql_transaction_bridge_migrating`] on `runtime`, for a test that
/// needs other limits for the gadget's calls.
fn sql_transaction_bridge_on(
    runtime: Arc<WasmRuntime>,
    app_data: &std::path::Path,
    migration: String,
    limit: std::time::Duration,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("sql-transaction-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let caps = test_caps_with_sql(Some(Arc::new(
        torchsnap_gadget_services::caps::SqlStorageCap::new(
            app_data.join("storage.sqlite3"),
            vec![migration],
            limit,
        ),
    )));
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        source.manifest().clone(),
        runtime,
        context,
        source,
        app_data,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    (bridge, collector)
}

/// What the running fixture answers when it begins a transaction of
/// its own, and how many rows of `items` it sees.
fn begin_and_count(bridge: &WasmGadgetBridge) -> (Result<String, String>, String) {
    let instance = bridge.current_instance().expect("the gadget runs");
    let began = instance
        .probe("begin", "{}")
        .expect("the call does not trap");
    let count = instance
        .probe("count", "{}")
        .expect("the call does not trap")
        .expect("the gadget counts");
    (began, count)
}

#[test]
fn a_crash_rolls_back_the_transaction_its_call_left_open() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");

    bridge
        .execute("open-and-trap", None)
        .expect_err("the call traps with its transaction open");
    assert!(!bridge.instance_is_some(), "the crash ended the instance");
    bridge.enable().expect("the gadget is turned on again");

    assert_eq!(
        begin_and_count(&bridge),
        (Ok("began".to_owned()), "0".to_owned())
    );
    bridge.disable();
}

#[test]
fn a_disable_rolls_back_the_transaction_a_call_left_open() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");

    bridge
        .execute("open", None)
        .expect("the call returns with its transaction open");
    bridge.disable();
    bridge.enable().expect("the gadget is turned on again");

    assert_eq!(
        begin_and_count(&bridge),
        (Ok("began".to_owned()), "0".to_owned())
    );
    bridge.disable();
}

#[test]
fn a_failed_enable_rolls_back_the_transaction_it_left_open() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    // A first start creates the database. The flag goes in through a
    // connection of the test's own, as the gadget's connections are
    // its instances'.
    bridge.enable().expect("the fixture enables");
    bridge.disable();
    torchsnap_storage::raw_connection(&tmp.path().join("storage.sqlite3"))
        .execute("INSERT INTO control (flag) VALUES ('fail-enable')", [])
        .expect("ask the next enable to fail");

    let error = bridge
        .enable()
        .expect_err("the enable fails with its transaction open");
    assert!(
        format!("{error:#}").contains("asked to fail with a transaction open"),
        "{error:#}"
    );
    bridge
        .enable()
        .expect("the flag was taken, so this enable runs");

    assert_eq!(
        begin_and_count(&bridge),
        (Ok("began".to_owned()), "0".to_owned())
    );
    bridge.disable();
}

#[test]
fn a_rolled_back_transaction_leaves_a_warning_about_the_gadget() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");

    bridge
        .execute("open", None)
        .expect("the call returns with its transaction open");
    bridge.disable();

    let warnings: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| {
            record.level == torchsnap_base::console::Level::Warn
                && record.target == "gadget.cap.sql"
        })
        .map(|record| (record.gadget.clone(), record.message.clone()))
        .collect();
    assert_eq!(
        warnings,
        [(
            Some("sql-transaction-gadget".to_owned()),
            "Rolled back the SQL transaction the gadget left open".to_owned()
        )]
    );
}

#[test]
fn an_instance_that_closed_its_transactions_ends_without_a_warning() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");

    assert_eq!(
        begin_and_count(&bridge),
        (Ok("began".to_owned()), "0".to_owned())
    );
    bridge.disable();

    assert!(
        !collector
            .records()
            .iter()
            .any(|record| record.target == "gadget.cap.sql"),
        "{:#?}",
        collector.records()
    );
}

// ---- a transaction a task holds -----------

/// The transaction task fixture over a database of its own in `app_data`,
/// enabled, and the collector of its records.
fn transaction_task_bridge(
    app_data: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    sql_fixture_bridge("transaction-task-gadget", app_data)
}

/// The fixture `fixture`, which has a `[storage.sql]` table of one
/// migration, over a database of its own in `app_data`, enabled, and the
/// collector of its records.
fn sql_fixture_bridge(
    fixture: &str,
    app_data: &std::path::Path,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
    let migration = std::fs::read_to_string(fixture_path.join("migrations/001_init.sql"))
        .expect("read the migration");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let caps = test_caps_with_sql(Some(Arc::new(
        torchsnap_gadget_services::caps::SqlStorageCap::new(
            app_data.join("storage.sqlite3"),
            vec![migration],
            std::time::Duration::from_secs(10),
        ),
    )));
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        source.manifest().clone(),
        test_runtime(),
        context,
        source,
        app_data,
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    bridge.enable().expect("the fixture enables");
    (bridge, collector)
}

/// Whether a connection of the test's own can start a write transaction
/// now, as another process could: the gadget holds the database's one
/// writer while its transaction is open. Also the committed rows of
/// `items`.
fn writer_is_free(app_data: &std::path::Path) -> (bool, i64) {
    let connection = torchsnap_storage::raw_connection(&app_data.join("storage.sqlite3"));
    connection
        .busy_timeout(std::time::Duration::ZERO)
        .expect("no waiting for the lock");
    let free = connection.execute_batch("BEGIN IMMEDIATE").is_ok();
    if free {
        connection
            .execute_batch("ROLLBACK")
            .expect("the probe ends its own transaction");
    }
    let rows = connection
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .expect("count the committed rows");
    (free, rows)
}

#[test]
fn a_task_that_holds_a_transaction_across_a_sleep_keeps_the_writer_until_it_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = transaction_task_bridge(tmp.path());

    Gadget::settings_action(&bridge, "hold", None).expect("the task starts");

    assert_eq!(writer_is_free(tmp.path()), (false, 0));
    bridge.disable();
}

#[test]
fn a_cancelled_task_leaves_no_open_transaction() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = transaction_task_bridge(tmp.path());
    Gadget::settings_action(&bridge, "hold", None).expect("the task starts");
    assert!(
        !writer_is_free(tmp.path()).0,
        "the task holds its transaction"
    );

    Gadget::settings_action(&bridge, "cancel", None).expect("the task is cancelled");

    assert_eq!(
        writer_is_free(tmp.path()),
        (true, 0),
        "the drop rolled the row back at once"
    );
    bridge.disable();
}

#[test]
fn a_replaced_task_leaves_no_open_transaction() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = transaction_task_bridge(tmp.path());
    Gadget::settings_action(&bridge, "hold", None).expect("the task starts");
    assert!(
        !writer_is_free(tmp.path()).0,
        "the task holds its transaction"
    );

    Gadget::settings_action(&bridge, "replace", None).expect("the task is replaced");

    assert_eq!(writer_is_free(tmp.path()), (true, 0));
    bridge.disable();
}

#[test]
fn a_cancelled_task_that_began_with_a_begin_statement_leaves_it_open_until_the_instance_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = transaction_task_bridge(tmp.path());
    Gadget::settings_action(&bridge, "hold-begin-statement", None).expect("the task starts");

    Gadget::settings_action(&bridge, "cancel", None).expect("the task is cancelled");
    assert!(
        !writer_is_free(tmp.path()).0,
        "the host cannot tie a `BEGIN` statement to the task"
    );
    bridge.disable();

    assert_eq!(writer_is_free(tmp.path()), (true, 0));
}

#[test]
fn the_end_of_the_instance_ends_the_task_and_with_it_the_transaction_it_holds() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = transaction_task_bridge(tmp.path());
    Gadget::settings_action(&bridge, "hold", None).expect("the task starts");
    assert!(
        !writer_is_free(tmp.path()).0,
        "the task holds its transaction"
    );

    bridge.disable();

    assert_eq!(writer_is_free(tmp.path()), (true, 0));
    // The disable ends the task first, which drops the transaction and
    // rolls it back; nothing is left for the end of the instance to warn of.
    assert!(
        !collector
            .records()
            .iter()
            .any(|record| record.target == "gadget.cap.sql"),
        "{:#?}",
        collector.records()
    );
}

// ---- a job of the SDK -----------

/// What a test sees of the job fixture's `fill` job from a connection of
/// its own: the rows written and the phase of its status row, `None` before
/// the first chunk committed.
///
/// Both reads share one read transaction. Outside it each statement reads
/// its own snapshot, so a chunk that commits between them pairs the count
/// before it with the phase after it: a finished job then seems to have
/// lost the rows of its last chunk.
fn fill_state(app_data: &std::path::Path) -> (i64, Option<String>) {
    let connection = torchsnap_storage::raw_connection(&app_data.join("storage.sqlite3"));
    let snapshot = connection
        .unchecked_transaction()
        .expect("begin a read transaction");
    let numbers = snapshot
        .query_row("SELECT count(*) FROM numbers", [], |row| row.get(0))
        .expect("count the rows of the job");
    // Before the first chunk committed there is no status table yet.
    let phase = snapshot
        .query_row(
            "SELECT phase FROM _torchsnap_jobs WHERE key = 'fill'",
            [],
            |row| row.get(0),
        )
        .ok();
    (numbers, phase)
}

/// Poll `probe` until it returns `Some`, for at most `limit`.
fn wait_for<T>(limit: std::time::Duration, mut probe: impl FnMut() -> Option<T>) -> T {
    let deadline = std::time::Instant::now() + limit;
    loop {
        if let Some(found) = probe() {
            return found;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "nothing happened within {limit:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The rows the fixture's job writes in all.
const FILL_TOTAL: i64 = 60_000;

#[test]
fn a_lane_call_during_a_job_waits_for_one_slice_and_the_pause_at_most() {
    // The job's slice is 100 ms and its pause 50 ms, and a call that
    // arrives during a chunk waits for that chunk. The margin stands for a
    // host under load, which the debug build of this test is.
    let bound = std::time::Duration::from_millis(100 + 50 + 250);
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_fixture_bridge("job-gadget", tmp.path());
    Gadget::settings_action(&bridge, "start", None).expect("the job starts");

    let mut longest = std::time::Duration::ZERO;
    let mut pings_during_the_job = 0;
    let (numbers, phase) = wait_for(std::time::Duration::from_secs(60), || {
        let began = std::time::Instant::now();
        Gadget::settings_action(&bridge, "ping", None).expect("the ping runs");
        longest = longest.max(began.elapsed());
        let state = fill_state(tmp.path());
        pings_during_the_job += usize::from(state.1.as_deref() == Some("running"));
        (state.1.as_deref() == Some("done")).then_some(state)
    });

    assert_eq!((numbers, phase.as_deref()), (FILL_TOTAL, Some("done")));
    assert!(
        pings_during_the_job >= 3,
        "the job ran in several chunks while the pings came: {pings_during_the_job}"
    );
    assert!(
        longest <= bound,
        "a ping waited {longest:?}, more than {bound:?}"
    );
    bridge.disable();
}

#[test]
fn a_cancelled_job_cleans_up_what_it_wrote() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_fixture_bridge("job-gadget", tmp.path());
    Gadget::settings_action(&bridge, "start", None).expect("the job starts");
    assert_eq!(fill_state(tmp.path()).1.as_deref(), Some("running"));

    Gadget::settings_action(&bridge, "cancel", None).expect("the cancel reaches the job");

    let (numbers, phase) = wait_for(std::time::Duration::from_secs(30), || {
        let state = fill_state(tmp.path());
        (state.1.as_deref() == Some("ended")).then_some(state)
    });
    assert_eq!((numbers, phase.as_deref()), (0, Some("ended")));
    bridge.disable();
}

#[test]
fn a_job_the_gadget_was_turned_off_in_continues_when_it_is_turned_on() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_fixture_bridge("job-gadget", tmp.path());
    Gadget::settings_action(&bridge, "start", None).expect("the job starts");
    let before = wait_for(std::time::Duration::from_secs(30), || {
        let (numbers, _) = fill_state(tmp.path());
        (numbers > 0).then_some(numbers)
    });
    assert!(before < FILL_TOTAL, "the job is still running");

    bridge.disable();
    let (kept, phase) = fill_state(tmp.path());
    assert_eq!(phase.as_deref(), Some("running"), "the row says it was cut");
    assert!(kept >= before && kept < FILL_TOTAL, "{kept} rows are kept");
    bridge.enable().expect("the fixture enables again");

    let (numbers, phase) = wait_for(std::time::Duration::from_secs(60), || {
        let state = fill_state(tmp.path());
        (state.1.as_deref() == Some("done")).then_some(state)
    });
    assert_eq!(
        (numbers, phase.as_deref()),
        (FILL_TOTAL, Some("done")),
        "the resume neither lost nor doubled a row"
    );
    bridge.disable();
}

// ---- the database opens with the instance -----------

#[test]
fn the_database_opens_when_the_gadget_starts_and_closes_when_it_stops() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    let database = tmp.path().join("storage.sqlite3");
    assert!(!database.exists(), "a gadget that is off opens nothing");

    bridge.enable().expect("the fixture enables");
    assert!(database.exists(), "the start opened {}", database.display());
    let instance = bridge.current_instance().expect("the gadget runs");
    assert_eq!(begin_and_count(&bridge).1, "0", "the migration ran");
    let connection = instance.with_state_mut(|state| {
        Arc::downgrade(
            state
                .sql_storage
                .as_ref()
                .expect("the instance's connection"),
        )
    });
    bridge.disable();

    assert!(
        connection.upgrade().is_none(),
        "the connection outlived its instance"
    );
}

#[test]
fn each_start_opens_a_connection_of_its_own() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    let connection_of = |bridge: &WasmGadgetBridge| {
        bridge
            .current_instance()
            .expect("the gadget runs")
            .with_state_mut(|state| {
                Arc::clone(
                    state
                        .sql_storage
                        .as_ref()
                        .expect("the instance's connection"),
                )
            })
    };

    bridge.enable().expect("the fixture enables");
    let first = connection_of(&bridge);
    bridge.disable();
    bridge.enable().expect("the fixture enables again");
    let second = connection_of(&bridge);
    bridge.disable();

    assert!(!Arc::ptr_eq(&first, &second));
}

#[test]
fn a_start_whose_migration_never_ends_fails_with_the_time_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = sql_transaction_bridge_migrating(
        tmp.path(),
        "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
             (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
            .to_owned(),
        std::time::Duration::from_millis(200),
    );

    let error = bridge.enable().expect_err("the migration never ends");

    let message = format!("{error:#}");
    assert!(
        message.starts_with("open the gadget's database: "),
        "{message}"
    );
    assert!(
        message.contains("ran past the call's time limit"),
        "{message}"
    );
    assert!(!bridge.instance_is_some(), "no instance was built");
    let records: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.enable")
        .map(|record| (record.level, record.message.clone()))
        .collect();
    assert_eq!(records, [(Level::Error, message)]);
}

/// The SQL transaction fixture whose one migration never ends and may
/// run for 10 seconds, with `cut` run right before the migrations
/// start, after the start's own look at the abort flag.
fn bridge_whose_migrations_are_cut_by(
    app_data: &std::path::Path,
    cut: fn(&WasmGadgetBridge),
) -> (
    Arc<WasmGadgetBridge>,
    torchsnap_base::console::Collector,
    std::sync::mpsc::Receiver<anyhow::Result<()>>,
) {
    let (bridge, collector) = sql_transaction_bridge_migrating(
        app_data,
        "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
             (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
            .to_owned(),
        std::time::Duration::from_secs(10),
    );
    let (bridge, probe) = probed(bridge);
    *probe.before_database.lock().expect("not poisoned") = Some(Box::new(cut));
    let bridge = Arc::new(bridge);
    let (sender, answer) = std::sync::mpsc::channel();
    let starting = Arc::clone(&bridge);
    std::thread::spawn(move || {
        torchsnap_base::best_effort::discard(
            sender.send(Gadget::enable(&*starting)),
            "the test gave up waiting and dropped the receiver",
        );
    });
    (bridge, collector, answer)
}

/// Expects the start to end within three seconds, far short of the
/// migrations' ten, as cut, with nothing left of it and no error record.
fn assert_migrations_were_cut(
    bridge: &WasmGadgetBridge,
    collector: &torchsnap_base::console::Collector,
    answer: &std::sync::mpsc::Receiver<anyhow::Result<()>>,
) {
    let started = answer
        .recv_timeout(std::time::Duration::from_secs(3))
        .expect("the migrations ran on to their limit");
    let error = started.expect_err("a cut start does not enable the gadget");
    assert_eq!(
        format!("{error:#}"),
        "the gadget was turned off while it started"
    );
    assert_start_undone(bridge);
    assert!(
        !collector
            .records()
            .iter()
            .any(|record| record.target == "gadget.enable" && record.level == Level::Error),
        "{:#?}",
        collector.records()
    );
}

#[test]
fn a_switch_that_goes_off_while_its_migrations_run_cuts_them() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, answer) =
        bridge_whose_migrations_are_cut_by(tmp.path(), Gadget::abort_start);

    assert_migrations_were_cut(&bridge, &collector, &answer);
}

#[test]
fn a_quit_cuts_a_start_while_its_migrations_run() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, answer) =
        bridge_whose_migrations_are_cut_by(tmp.path(), Gadget::begin_shutdown);

    assert_migrations_were_cut(&bridge, &collector, &answer);
}

/// A start that was cut before its database opened opens none: the
/// migrations of a gadget the user no longer wants do not run.
#[test]
fn a_switch_that_goes_off_before_the_database_opens_opens_none() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    let (bridge, probe) = probed(bridge);
    *probe.before_instance.lock().expect("not poisoned") = Some(Box::new(Gadget::abort_start));

    let error = Gadget::enable(&bridge).expect_err("the start was cut before it began");

    assert_eq!(
        format!("{error:#}"),
        "the gadget was turned off while it started"
    );
    assert!(
        !tmp.path().join("storage.sqlite3").exists(),
        "the database was opened"
    );
}

/// One row of a statement without a loop, so SQLite never looks at
/// its progress handler or an interrupt while it runs: `terms` calls
/// of about 10 ms each, `randomblob` keeping SQLite from computing one
/// call for all of them.
fn loop_free_statement(terms: usize) -> String {
    format!(
        "SELECT {}",
        vec!["length(upper(hex(randomblob(4000000))))"; terms].join(" + ")
    )
}

/// A statement that runs past its call's limit is given up when the
/// limit and a short grace have passed, and the call ends with a trap
/// that names the limit, whatever the statement does meanwhile. The
/// gadget is turned off like one whose call ran past its limit.
#[test]
fn a_statement_past_its_call_s_limit_ends_the_call_near_the_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let runtime = WasmRuntime::with_limits(
        crate::runtime::Compiler::InProcess,
        crate::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_millis(300),
            long: std::time::Duration::from_millis(300),
            ..Default::default()
        },
    )
    .expect("runtime construction succeeds");
    let migration = std::fs::read_to_string(
        std::path::Path::new(FIXTURE_ROOT).join("sql-transaction-gadget/migrations/001_init.sql"),
    )
    .expect("read the migration");
    let (bridge, _collector) = sql_transaction_bridge_on(
        runtime,
        tmp.path(),
        migration,
        std::time::Duration::from_secs(10),
    );
    bridge.enable().expect("the fixture enables");
    let instance = bridge.current_instance().expect("the gadget runs");
    let started = std::time::Instant::now();

    // The call is given up at its 300 ms limit plus the grace, and the
    // statement runs on after that, unwaited for. 120 terms take about
    // 1.2 s on an M4 Pro, twice the moment of the give-up.
    let answer = bridge.guest_result(&instance, instance.probe("run", &loop_free_statement(120)));

    let elapsed = started.elapsed();
    let error = answer.expect_err("the call traps");
    assert!(
        elapsed < std::time::Duration::from_millis(1500),
        "the call ended after {elapsed:?}, not near its 300 ms"
    );
    assert!(
        format!("{error:#}").contains("ran longer than its time limit of 300 ms"),
        "{error:#}"
    );
    assert!(
        !bridge.instance_is_some(),
        "the gadget whose statement was given up is turned off"
    );
}

/// A row of nine values of 16 MB each needs more than the 128 MiB a
/// gadget's connection may hold, so SQLite runs out of memory building
/// it, and the gadget is turned off like one past its memory limit.
#[test]
fn a_gadget_whose_statement_needs_more_than_its_memory_is_turned_off() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = sql_transaction_bridge(tmp.path());
    bridge.enable().expect("the fixture enables");
    let instance = bridge.current_instance().expect("the gadget runs");
    let wide_row = format!("SELECT {}", ["hex(zeroblob(8000000))"; 9].join(", "));

    let answer = bridge.guest_result(&instance, instance.probe("run", &wide_row));

    let error = answer.expect_err("the call traps");
    assert!(
        format!("{error:#}")
            .contains("needed more than the 128 MiB of memory its database may use"),
        "{error:#}"
    );
    assert!(
        !bridge.instance_is_some(),
        "the gadget past its memory is turned off"
    );
}

/// Construct a WASM bridge with a `[storage.sql]` block
/// declared in its manifest. `source_root` is where the
/// gadget files are written (typically a tempdir owned
/// by the caller so the on-disk layout can be inspected
/// before cleanup). The single migration creates a
/// trivial `probe` table; tests do not care about the
/// contents, only that the path is correct.
fn bridge_with_sql(
    gadget_id: &str,
    source_root: &std::path::Path,
    app_data_dir: &std::path::Path,
) -> anyhow::Result<WasmGadgetBridge> {
    let gadget_dir = source_root.join(gadget_id);
    std::fs::create_dir_all(gadget_dir.join("migrations")).expect("mkdir");

    let wasm_src = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
    std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

    std::fs::write(
        gadget_dir.join("migrations/001_init.sql"),
        "CREATE TABLE IF NOT EXISTS probe (id INTEGER PRIMARY KEY);",
    )
    .expect("write migration");
    std::fs::write(
        gadget_dir.join("manifest.toml"),
        format!(
            r#"
[gadget]
id = "{gadget_id}"
name = "SQL Gadget"
description = "gadget with sql config"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"
api = "0.18"

[storage.sql]
migrations = ["migrations/001_init.sql"]
"#
        ),
    )
    .expect("write manifest");

    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        quiet_console(),
        source,
        app_data_dir,
        compile_cache,
        test_caps(),
    )
}

/// The host-managed storage path must follow the
/// `gadget-home/<id>/sql/storage.sqlite3` layout.
/// This is a structural guarantee for both gadget
/// authors (who reason about where their data lives)
/// and the uninstall flow (which deletes the
/// `gadget-home/<id>/` subtree to clean up).
#[test]
fn sql_config_uses_gadget_home_layout() {
    let source_root = tempfile::tempdir().expect("source tempdir");
    let app_data = tempfile::tempdir().expect("app data tempdir");
    let bridge =
        bridge_with_sql("layout-gadget", source_root.path(), app_data.path()).expect("bridge");

    match bridge.sql_config_for_tests() {
        SqlConfig::Configured { db_path, .. } => {
            let expected = app_data
                .path()
                .join("gadget-home")
                .join("layout-gadget")
                .join("sql")
                .join("storage.sqlite3");
            assert_eq!(db_path, &expected);
        }
        SqlConfig::None => panic!("expected SqlConfig::Configured"),
    }
}

/// Gadget IDs that share a textual prefix (e.g. `foo` vs
/// `foo-bar`) must land in separate directories. A bug
/// that used the ID as a flat filename prefix instead of
/// a directory segment would let `foo-bar` stomp on
/// `foo`'s storage.
#[test]
fn sql_config_path_isolated_by_gadget_id() {
    let short_root = tempfile::tempdir().expect("short source tempdir");
    let long_root = tempfile::tempdir().expect("long source tempdir");
    let app_data = tempfile::tempdir().expect("app data tempdir");
    let short = bridge_with_sql("foo", short_root.path(), app_data.path()).expect("short bridge");
    let long = bridge_with_sql("foo-bar", long_root.path(), app_data.path()).expect("long bridge");

    let (SqlConfig::Configured { db_path: short, .. }, SqlConfig::Configured { db_path: long, .. }) =
        (short.sql_config_for_tests(), long.sql_config_for_tests())
    else {
        panic!("both bridges must have SqlConfig::Configured");
    };

    assert_ne!(short, long);
    // Directory containment also differs — the `foo`
    // tree must not contain anything from `foo-bar`.
    let short_root = short.parent().and_then(|p| p.parent()).expect("foo root");
    let long_root = long
        .parent()
        .and_then(|p| p.parent())
        .expect("foo-bar root");
    assert_ne!(short_root, long_root);
}

/// A gadget with no `[storage.sql]` block must not cause
/// any `gadget-home/` directory to be created: the bridge
/// constructor is a no-op for storage in that case.
#[test]
fn no_sql_config_creates_no_directory() {
    let app_data = tempfile::tempdir().expect("app data tempdir");
    let _bridge = test_bridge("minimal-gadget", app_data.path()).expect("bridge construction");

    let gadget_home = app_data.path().join("gadget-home");
    assert!(
        !gadget_home.exists(),
        "gadget-home/ must not be created for a gadget without [storage.sql]"
    );
}

// ---- records while the migrations run ------------------

/// Timers a test fires by hand, oldest first.
#[derive(Default)]
struct HandTimers {
    jobs: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
}

impl super::super::runtime::lane::Timers for HandTimers {
    fn after(
        &self,
        _delay: std::time::Duration,
        job: Box<dyn FnOnce() + Send>,
    ) -> super::super::runtime::lane::TimerCancel {
        self.jobs.lock().expect("not poisoned").push(job);
        super::super::runtime::lane::TimerCancel::none()
    }
}

impl HandTimers {
    /// Fires the oldest armed timer. `false` when none is armed.
    fn fire(&self) -> bool {
        let job = {
            let mut jobs = self.jobs.lock().expect("not poisoned");
            if jobs.is_empty() {
                return false;
            }
            jobs.remove(0)
        };
        job();
        true
    }
}

/// A gadget whose database runs `migrations` within `limit` on its start,
/// and whose migration records run on hand timers. `during` runs right
/// before the migrations, with the timers and the start's cut flag.
fn migrating_bridge(
    tmp: &std::path::Path,
    migrations: Vec<String>,
    limit: std::time::Duration,
    during: impl FnOnce(&HandTimers, &AtomicBool) + Send + 'static,
) -> (
    WasmGadgetBridge,
    torchsnap_base::console::Collector,
    Arc<HandTimers>,
) {
    let storage = Arc::new(torchsnap_gadget_services::caps::SqlStorageCap::new(
        tmp.join("storage.sqlite3"),
        migrations,
        limit,
    ));
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("lifecycle-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let timers = Arc::new(HandTimers::default());
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        context,
        source,
        tmp,
        compile_cache,
        test_caps_with_sql(Some(Arc::clone(&storage))),
    )
    .expect("bridge construction")
    .with_migration_timers(Arc::clone(&timers) as _);
    let (bridge, probe) = probed(bridge);
    let hand = Arc::clone(&timers);
    let cut = Arc::clone(&bridge.slot.abort_requested);
    let during = Mutex::new(Some(during));
    *probe.before_database.lock().expect("not poisoned") = Some(Box::new(move |_| {
        if let Some(during) = during.lock().expect("not poisoned").take() {
            during(&hand, &cut);
        }
    }));
    (bridge, collector, timers)
}

/// The records of the database's open, as level and message.
fn migration_records(collector: &torchsnap_base::console::Collector) -> Vec<(Level, String)> {
    collector
        .records()
        .into_iter()
        .filter(|record| {
            record.target == "gadget.cap.sql"
                && (record.message.contains("migrations") || record.message.contains("database"))
        })
        .map(|record| (record.level, record.message.clone()))
        .collect()
}

fn one_table() -> Vec<String> {
    vec!["CREATE TABLE notes (text TEXT);".to_owned()]
}

#[test]
fn migrations_that_run_long_write_a_record_and_one_when_the_database_opened() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, _cut| assert!(timers.fire(), "a record is armed"),
    );

    Gadget::enable(&bridge).expect("enables");

    let records = migration_records(&collector);
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[0].0, Level::Info);
    assert!(
        records[0].1.contains("migrations have run for"),
        "{records:?}"
    );
    assert_eq!(records[1].0, Level::Info);
    assert!(records[1].1.contains("opened after"), "{records:?}");
    bridge.disable();
}

/// The open of the database is one operation, so the notes about its
/// migrations and the record of its end are found together under one id.
#[test]
fn the_migration_notes_and_the_end_of_the_open_share_one_operation() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, _cut| assert!(timers.fire(), "a record is armed"),
    );

    Gadget::enable(&bridge).expect("enables");

    let notes: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| {
            record.target == "gadget.cap.sql"
                && (record.message.contains("migrations") || record.message.contains("database"))
        })
        .collect();
    assert_eq!(notes.len(), 2, "{notes:?}");
    let open = record_saying(&collector, "gadget.database", "database");
    assert!(open.op.is_some(), "an enabled console numbers the open");
    assert_eq!(notes[0].op, open.op);
    assert_eq!(notes[1].op, open.op);
    bridge.disable();
}

/// A turn-off cuts the open: its closing note and the end of the operation
/// still belong together.
#[test]
fn the_note_of_a_cut_open_joins_the_operation_of_the_open() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, cut| {
            assert!(timers.fire(), "a record is armed");
            cut.store(true, Ordering::SeqCst);
        },
    );

    Gadget::enable(&bridge).expect_err("the start was cut");

    let open = record_saying(&collector, "gadget.database", "database");
    let closing = record_saying(&collector, "gadget.cap.sql", "Stopped the migrations");
    assert!(open.op.is_some());
    assert_eq!(closing.op, open.op);
}

#[test]
fn migrations_that_run_on_write_a_record_each_time_and_one_at_the_end() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, _cut| {
            assert!(timers.fire(), "the first record is armed");
            assert!(timers.fire(), "the first record armed the next");
        },
    );

    Gadget::enable(&bridge).expect("enables");

    let messages: Vec<String> = migration_records(&collector)
        .into_iter()
        .map(|(_, message)| message)
        .collect();
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert!(messages[2].contains("opened after"), "{messages:?}");
    bridge.disable();
}

#[test]
fn migrations_that_end_in_time_write_no_record_even_when_a_timer_fires_late() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |_timers, _cut| {},
    );

    Gadget::enable(&bridge).expect("enables");
    assert!(timers.fire(), "the first record stayed armed");

    assert_eq!(migration_records(&collector), []);
    bridge.disable();
}

#[test]
fn migrations_cut_by_a_turn_off_close_with_an_info_record() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, cut| {
            assert!(timers.fire(), "a record is armed");
            cut.store(true, Ordering::SeqCst);
        },
    );

    Gadget::enable(&bridge).expect_err("the start was cut");

    let records = migration_records(&collector);
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[1].0, Level::Info);
    assert!(
        records[1].1.contains("Stopped the migrations"),
        "{records:?}"
    );
}

/// An open that unwinds ends its records too: the armed timer may not
/// write "still running" records for an open that is gone.
#[test]
fn migrations_that_panic_leave_no_record_armed() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, timers) = migrating_bridge(
        tmp.path(),
        one_table(),
        std::time::Duration::from_secs(10),
        |timers, _cut| {
            assert!(timers.fire(), "a record is armed");
            panic!("the open fails in host code");
        },
    );

    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        torchsnap_base::panics::recovering(|| Gadget::enable(&bridge))
    }));
    assert!(unwound.is_err(), "the open unwound");
    let before = migration_records(&collector).len();
    timers.fire();

    assert_eq!(
        migration_records(&collector).len(),
        before,
        "no record after the open is gone"
    );
}

#[test]
fn migrations_past_their_limit_close_with_a_warning() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector, _timers) = migrating_bridge(
        tmp.path(),
        vec![
            "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
                 (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                .to_owned(),
        ],
        std::time::Duration::from_millis(200),
        |timers, _cut| assert!(timers.fire(), "a record is armed"),
    );

    Gadget::enable(&bridge).expect_err("the migration never ends");

    let records = migration_records(&collector);
    let closing = records.last().expect("a closing record");
    assert_eq!(closing.0, Level::Warn, "{records:?}");
    assert!(closing.1.contains("failed after"), "{records:?}");
}

/// The bounds fixture under `limits`, enabled, whose host notes go to
/// the returned notes.
fn noted_bridge(
    tmp: &std::path::Path,
    limits: crate::runtime::limits::GuestLimits,
) -> (
    Arc<WasmGadgetBridge>,
    Arc<torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore>,
) {
    let (bridge, collector, _causes) = cutting_bridge_under(
        tmp,
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
    );
    let notes =
        Arc::new(torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore::default());
    Gadget::set_host_notes(
        &*bridge,
        torchsnap_gadget_services::host_api::gadget_status::HostNotes::new(
            &gid("bounds-gadget"),
            Arc::clone(&notes),
            collector.log(),
        ),
    );
    (bridge, notes)
}

fn slow_note_of(
    notes: &torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore,
) -> Option<String> {
    torchsnap_gadget_services::host_api::gadget_status::notes_of(
        notes,
        &torchsnap_gadget_manifest::test_support::gid("bounds-gadget"),
    )
    .into_iter()
    .find(|(kind, _)| {
        *kind == torchsnap_gadget_services::host_api::gadget_status::HostNoteKind::SlowCall
    })
    .map(|(_, text)| text)
}

#[test]
fn a_slow_call_of_a_running_gadget_shows_on_its_card_until_it_ends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, notes) = noted_bridge(
        tmp.path(),
        crate::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_secs(5),
            quick_slow: std::time::Duration::from_millis(20),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        },
    );
    let searching = Arc::clone(&bridge);
    let search = std::thread::spawn(move || {
        searching.search("sleep-300ms", None, SearchOrder::of_a_first_search())
    });

    let since = std::time::Instant::now();
    let shown = loop {
        if let Some(text) = slow_note_of(&notes) {
            break text;
        }
        assert!(!search.is_finished(), "the call ended without a note");
        assert!(
            since.elapsed() < std::time::Duration::from_secs(10),
            "no note"
        );
        std::thread::yield_now();
    };
    search.join().expect("the search ends");

    assert!(
        shown.starts_with("Its search has run for more than 20 ms."),
        "{shown}"
    );
    assert_eq!(slow_note_of(&notes), None, "the call is over");
    bridge.disable();
}

#[test]
fn a_crash_at_the_backstop_leaves_no_slow_note() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, notes) = noted_bridge(
        tmp.path(),
        crate::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_millis(300),
            quick_slow: std::time::Duration::from_millis(20),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        },
    );

    assert!(
        bridge
            .search("loop", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(!bridge.instance_is_some(), "the loop crashed the gadget");
    assert_eq!(slow_note_of(&notes), None);
}

#[test]
fn the_host_notes_handle_reaches_the_gadgets_sql_storage() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let storage = Arc::new(torchsnap_gadget_services::caps::SqlStorageCap::new(
        tmp.path().join("storage.sqlite3"),
        Vec::new(),
        std::time::Duration::from_secs(10),
    ));
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("lifecycle-only-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        quiet_console(),
        source,
        tmp.path(),
        compile_cache,
        test_caps_with_sql(Some(Arc::clone(&storage))),
    )
    .expect("bridge construction");
    assert!(bridge.host_notes().is_none());
    assert!(storage.host_notes().is_none());

    let notes =
        Arc::new(torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore::default());
    Gadget::set_host_notes(
        &bridge,
        torchsnap_gadget_services::host_api::gadget_status::HostNotes::new(
            &gid("lifecycle-only-gadget"),
            Arc::clone(&notes),
            torchsnap_base::console::Collector::new(true).log(),
        ),
    );
    storage
        .host_notes()
        .expect("the storage has the handle")
        .set(
            torchsnap_gadget_services::host_api::gadget_status::HostNoteKind::SqlWorker,
            "A worker runs on",
        );
    bridge.host_notes().expect("the bridge has the handle").set(
        torchsnap_gadget_services::host_api::gadget_status::HostNoteKind::SlowCall,
        "Its calls are slow",
    );
    let kept = torchsnap_gadget_services::host_api::gadget_status::notes_of(
        &notes,
        &gid("lifecycle-only-gadget"),
    );
    assert_eq!(kept.len(), 2);
}

// ---- the host's own records and error texts --------------------------

#[test]
fn a_failed_lane_call_reads_as_the_text_its_caller_can_use() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");
    let read = |error: LaneError| bridge.lane_failure("search", error).to_string();

    assert_eq!(
        read(LaneError::Failed("the index is gone".into())),
        "gadget search() returned error: the index is gone"
    );
    assert_eq!(read(LaneError::Closed), "the gadget was turned off");
    assert_eq!(
        read(LaneError::NotStarted),
        "the gadget did not answer in time"
    );
    assert_eq!(
        read(LaneError::NoAnswer),
        "the gadget is still working on it"
    );
    assert_eq!(
        read(LaneError::Panicked),
        "the gadget's call failed in the host"
    );

    // A call that crashed the gadget has its one line as the text.
    bridge.slot.crashed.store(true, Ordering::Relaxed);
    assert_eq!(read(LaneError::Failed("wasm trap".into())), "wasm trap");
}

#[test]
fn a_settings_action_on_a_gadget_that_is_off_is_an_error() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");

    let error = Gadget::settings_action(&bridge, "refresh", None).expect_err("the gadget is off");

    assert_eq!(
        error.to_string(),
        "settings_action() called on disabled gadget"
    );
}

// ---- the start meets a cut --------------------------------------------

#[test]
fn a_cut_that_lands_while_the_instance_is_built_ends_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
    let (bridge, probe) = probed(bridge);
    let cut = Arc::clone(&bridge.slot.abort_requested);
    *probe.instantiating.lock().expect("not poisoned") =
        Some(Box::new(move || cut.store(true, Ordering::SeqCst)));

    let error = Gadget::enable(&bridge).expect_err("the start was cut");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
    assert_eq!(
        guest_disables(&collector),
        0,
        "the guest never started, so it has nothing to disable"
    );
}

#[test]
fn a_start_whose_instance_left_the_slot_meanwhile_opens_no_lane() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = test_bridge_collecting("minimal-gadget", tmp.path());
    let (bridge, probe) = probed(bridge);
    *probe.after_guest_start.lock().expect("not poisoned") = Some(Box::new(|bridge| {
        drop(bridge.take_instance());
    }));

    torchsnap_base::best_effort::discard(
        Gadget::enable(&bridge),
        "the start's outcome is not what the test looks at, the empty slot is",
    );

    assert_start_undone(&bridge);
}

// ---- polling ---------------------------------------------------------------

/// Polls `condition` every 10 ms until it holds or `limit` passes.
fn eventually(limit: std::time::Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + limit;
    while !condition() {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    true
}

// ---- the lane's target over a real instance -------------------------------

/// Stands in for the slot: keeps what the target hands it.
#[derive(Default)]
struct RecordedLinks {
    honoured: Mutex<
        Vec<(
            Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
            Vec<Effect>,
        )>,
    >,
    /// The operation each of the `honoured` calls named.
    honoured_ops: Mutex<Vec<Option<torchsnap_base::console::OpId>>>,
    failures: Mutex<Vec<String>>,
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

struct TargetRig {
    target: GuestTarget,
    /// `None` when the target was built over links that are gone.
    links: Option<Arc<RecordedLinks>>,
    table: Arc<RequestTable>,
    collector: torchsnap_base::console::Collector,
    bridge: Arc<WasmGadgetBridge>,
    _tmp: tempfile::TempDir,
}

impl TargetRig {
    fn honoured(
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

    fn failures(&self) -> Vec<String> {
        self.links
            .as_ref()
            .expect("the links are alive")
            .failures
            .lock()
            .expect("not poisoned")
            .clone()
    }

    /// The records of `target` as level and message.
    fn records(&self, target: &str) -> Vec<(Level, String)> {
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
fn target_rig(fixture: &str, links_alive: bool) -> TargetRig {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge(fixture, tmp.path());
    target_rig_over(Arc::new(bridge), collector, tmp, links_alive)
}

fn target_rig_over(
    bridge: Arc<WasmGadgetBridge>,
    collector: torchsnap_base::console::Collector,
    tmp: tempfile::TempDir,
    links_alive: bool,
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
        TickSource {
            timers: Arc::new(torchsnap_base::recurring::RuntimeTimers),
            link: Arc::new(LaneLink::default()),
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

fn setting_event() -> Queued {
    Queued {
        event: Event::Setting {
            key: "theme".into(),
            value: "\"dark\"".into(),
        },
        stamp: None,
    }
}

/// An update whose effects are `effects`.
fn update_of(effects: Vec<crate::bindings::torchsnap::gadget::ui_types::Effect>) -> GuestUpdate {
    GuestUpdate {
        update: crate::bindings::exports::torchsnap::gadget::gadget_events::GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
        },
        op: None,
    }
}

fn fresh_stamp() -> torchsnap_gadget_services::host_api::user_stamp::UserStamp {
    torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 1,
        user_event_at: std::time::Instant::now(),
    }
}

#[test]
fn a_view_call_the_gadget_answers_with_an_error_is_the_sessions_error() {
    let rig = target_rig("minimal-gadget", true);
    let request = torchsnap_gadget_services::host_api::views::OpenView {
        surface: Default::default(),
        view: "list".into(),
        argument: None,
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    };

    let outcome = rig.target.open_session(
        torchsnap_gadget_services::host_api::views::SessionId(7),
        &request,
    );

    assert_eq!(
        outcome.reply.err().as_deref(),
        Some("the fixture has no views")
    );
    assert!(!outcome.wake_gadget, "an error wakes nobody");
}

#[test]
fn a_stats_call_that_traps_is_the_error_text_and_reaches_the_slot() {
    let rig = target_rig("trapping-calls-gadget", true);
    let instance = rig.bridge.current_instance().expect("enabled");
    instance
        .update(&[act("trap")])
        .expect_err("the call traps and poisons the store");

    let answer = rig.target.stats("anything");

    let Err(text) = answer else {
        panic!("the poisoned store cannot answer");
    };
    assert_eq!(
        text,
        "call the gadget's stats(): wasm trap: cannot enter component instance"
    );
    assert_eq!(rig.failures(), [text], "the slot heard of the failure");
}

#[test]
fn the_effects_of_a_background_call_with_no_meaning_there_are_counted_and_the_rest_honoured() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let update = update_of(vec![
        Wit::CloseView,
        Wit::Select(crate::bindings::torchsnap::gadget::ui_types::SelectTarget {
            stop_key_path: None,
            key: "row".into(),
        }),
        Wit::CloseView,
        Wit::RerunQuery,
    ]);

    rig.target.settle(&[setting_event()], None, &Ok(update));

    let warned: Vec<String> = rig
        .records("gadget.effect")
        .into_iter()
        .map(|(_, message)| message)
        .collect();
    assert_eq!(
        warned,
        [
            format!(
                "Dropped 2 {} effect(s) of a background call: they have no meaning there",
                Effect::CloseView.name()
            ),
            format!(
                "Dropped 1 {} effect(s) of a background call: they have no meaning there",
                Effect::Select("row".into()).name()
            ),
        ]
    );
    let record = rig
        .collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.effect")
        .expect("a record");
    let field = |wanted: &str| {
        record
            .fields
            .iter()
            .find(|(key, _)| key == wanted)
            .map(|(_, value)| value.to_string())
            .unwrap_or_else(|| panic!("the record has the field {wanted}"))
    };
    assert_eq!(field("effect"), Effect::CloseView.name());
    assert_eq!(field("count"), "2");
    assert_eq!(rig.honoured(), vec![(None, vec![Effect::RerunQuery])]);
}

#[test]
fn a_background_call_under_a_live_stamp_may_dismiss() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let stamp = fresh_stamp();
    let events = [Queued {
        event: Event::Completed(3),
        stamp: Some(stamp),
    }];

    rig.target
        .settle(&events, None, &Ok(update_of(vec![Wit::Dismiss])));

    assert_eq!(rig.honoured(), vec![(Some(stamp), vec![Effect::Dismiss])]);
    assert!(rig.records("gadget.effect").is_empty());
}

#[test]
fn effects_to_honour_after_the_gadget_was_torn_down_leave_a_debug_record() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", false);

    rig.target.settle(
        &[setting_event()],
        None,
        &Ok(update_of(vec![Wit::RerunQuery])),
    );

    assert_eq!(
        rig.records("gadget.lane"),
        [(
            Level::Debug,
            "the gadget was torn down before its effects were applied".to_owned()
        )]
    );
}

#[test]
fn a_late_answer_names_the_call_it_belongs_to() {
    let rig = target_rig("minimal-gadget", true);
    let took = std::time::Duration::from_millis(3_200);
    let call = |event| Queued { event, stamp: None };
    let cases = [
        (Event::Action("go".into()), "An action"),
        (Event::Shortcut("open".into()), "A shortcut"),
        (Event::SettingsAction("item".into()), "A settings action"),
        (
            Event::Setting {
                key: "k".into(),
                value: "1".into(),
            },
            "A call",
        ),
    ];

    for (event, what) in cases {
        rig.target
            .settle_late(&[call(event)], None, Err("too slow".into()), took);

        let last = rig.records("gadget.lane").pop().expect("a record");
        assert_eq!(
            last,
            (
                Level::Warn,
                format!(
                    "{what} answered with an error after 3.2 s, when its caller had \
                         stopped waiting: too slow"
                )
            )
        );
    }
}

#[test]
fn a_late_answer_applies_what_has_meaning_and_names_what_it_dropped() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let stamp = fresh_stamp();
    let events = [Queued {
        event: Event::Action("go".into()),
        stamp: Some(stamp),
    }];
    let took = std::time::Duration::from_millis(12_340);

    rig.target.settle_late(
        &events,
        None,
        Ok(update_of(vec![Wit::Dismiss, Wit::CloseView])),
        took,
    );

    assert_eq!(
        rig.records("gadget.lane"),
        [(
            Level::Warn,
            format!(
                "An action answered after 12.3 s, when its caller had stopped waiting; \
                     applied: {}; dropped: {}",
                Effect::Dismiss.name(),
                Effect::CloseView.name()
            )
        )]
    );
    assert_eq!(rig.honoured(), vec![(Some(stamp), vec![Effect::Dismiss])]);
}

#[test]
fn a_late_answer_with_nothing_to_apply_hands_nothing_on() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let events = [Queued {
        event: Event::Shortcut("open".into()),
        stamp: None,
    }];

    rig.target.settle_late(
        &events,
        None,
        Ok(update_of(vec![Wit::CloseView])),
        std::time::Duration::from_secs(5),
    );

    assert_eq!(
        rig.records("gadget.lane"),
        [(
            Level::Warn,
            format!(
                "A shortcut answered after 5.0 s, when its caller had stopped waiting; \
                     applied: none; dropped: {}",
                Effect::CloseView.name()
            )
        )]
    );
    assert!(rig.honoured().is_empty(), "no empty list reaches the slot");
}

#[test]
fn a_late_answer_after_the_gadget_was_torn_down_leaves_a_debug_record() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", false);
    let events = [Queued {
        event: Event::Action("go".into()),
        stamp: Some(fresh_stamp()),
    }];

    rig.target.settle_late(
        &events,
        None,
        Ok(update_of(vec![Wit::Dismiss])),
        std::time::Duration::from_secs(1),
    );

    let debug: Vec<String> = rig
        .records("gadget.lane")
        .into_iter()
        .filter(|(level, _)| *level == Level::Debug)
        .map(|(_, message)| message)
        .collect();
    assert_eq!(
        debug,
        ["the gadget was torn down before its effects were applied"]
    );
}

#[test]
fn a_dropped_completion_cancels_its_request() {
    use crate::runtime::requests::{Kind, Outcome, RequestOwner, Stop, Work};
    let rig = target_rig("minimal-gadget", true);
    let id = rig
        .table
        .start(
            Work::new(Kind::Sleep, std::future::pending::<Outcome>(), Stop::Drop),
            None,
            RequestOwner::Gadget,
        )
        .expect("the table takes the request");
    assert_eq!(rig.table.open_requests(), 1);

    rig.target.drop_completion(id);

    assert_eq!(rig.table.open_requests(), 0);
}

#[test]
fn the_effects_of_a_view_reach_the_slot_without_a_stamp_or_a_debug_record_when_it_is_gone() {
    let rig = target_rig("minimal-gadget", true);
    rig.target
        .honour_view_effects(None, vec![Effect::RerunQuery, Effect::Dismiss]);
    assert_eq!(
        rig.honoured(),
        vec![(None, vec![Effect::RerunQuery, Effect::Dismiss])]
    );

    let gone = target_rig("minimal-gadget", false);
    gone.target
        .honour_view_effects(None, vec![Effect::RerunQuery]);
    assert_eq!(
        gone.records("gadget.lane"),
        [(
            Level::Debug,
            "the gadget was torn down before its effects were applied".to_owned()
        )]
    );
}

#[test]
fn a_close_the_guest_never_finishes_reports_the_failure_to_the_slot() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = views_bridge_under(
        tmp.path(),
        crate::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_millis(200),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        },
    );
    let (id, _received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");
    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"StickOnClose\"".into()),
        None,
    );
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    let rig = target_rig_over(
        Arc::clone(&bridge),
        torchsnap_base::console::Collector::new(true),
        tmp,
        true,
    );

    rig.target.close_session(id);

    assert_eq!(rig.failures().len(), 1, "the cut close reached the slot");
    Gadget::disable(&*bridge);
}

// ---- the link from the timers and requests to the lane ------------------

#[test]
fn a_tick_ends_its_timer_when_the_lane_is_unbound_or_closed() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = collecting_bridge("minimal-gadget", tmp.path());
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    let link = LaneLink::default();
    assert!(!link.tick("poll"), "no lane is bound yet");

    link.bind(&lane);
    assert!(link.tick("poll"), "an open lane takes the tick");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    Gadget::disable(&bridge);

    assert!(lane.is_closed());
    assert!(!link.tick("poll"), "a closed lane ends the timer");
}

#[test]
fn a_completion_for_a_lane_that_was_never_bound_is_dropped() {
    use crate::runtime::requests::{Completion, RequestOwner};

    LaneLink::default().completed(Completion {
        id: 1,
        owner: RequestOwner::Gadget,
        stamp: None,
    });
}

fn session_thread(number: u64) -> torchsnap_base::console::ThreadKey {
    torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Session, number)
}

/// The threads of the records `target` wrote to the console whose message
/// holds `part`.
fn threads_of_records(
    collector: &torchsnap_base::console::Collector,
    target: &str,
    part: &str,
) -> Vec<Vec<torchsnap_base::console::ThreadKey>> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == target && record.message.contains(part))
        .map(|record| record.threads.clone())
        .collect()
}

/// The open, the updates and the close of a view are in the thread of its
/// session, so two sessions of one view are told apart by their threads.
#[test]
fn the_open_the_updates_and_the_close_of_a_session_are_in_its_thread() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge("views-gadget", tmp.path());
    let lane = bridge.lane().expect("lane");
    let sessions = Gadget::view_sessions(&bridge).expect("sessions");
    let (first, _first_received) = open_list(&bridge);
    sessions.send(
        first,
        torchsnap_gadget_services::host_api::views::UiEvent::Query("x".into()),
        None,
    );
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    sessions.close(first);
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    let (second, _second_received) = open_list(&bridge);
    assert_ne!(first, second);
    sessions.close(second);
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let first_thread = session_thread(first.0);
    let second_thread = session_thread(second.0);
    let opens = threads_of_records(&collector, "gadget.ui.open", "");
    assert_eq!(opens, [[first_thread.clone()], [second_thread.clone()]]);
    let updates = threads_of_records(&collector, "gadget.ui.update", "");
    assert!(!updates.is_empty());
    assert!(
        updates
            .iter()
            .any(|threads| threads == std::slice::from_ref(&first_thread))
    );
    assert!(updates.iter().all(|threads| threads.len() == 1));
    let closes = threads_of_records(&collector, "gadget.ui.close", "");
    assert_eq!(closes, [[first_thread], [second_thread]]);
}

// ----- the records after a call are written under its operation ------------

/// The operation of the newest record the gadget's `update` calls wrote.
fn last_update_op(
    collector: &torchsnap_base::console::Collector,
) -> Option<torchsnap_base::console::OpId> {
    collector
        .records()
        .iter()
        .rfind(|record| record.target == "gadget.update")
        .expect("an update call wrote a record")
        .op
}

/// The newest record of `target` that has the message `text`.
fn record_saying(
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

/// An operation of the rig's console that a call could have run under.
fn some_call(
    rig: &TargetRig,
) -> (
    torchsnap_base::console::Operation,
    torchsnap_base::console::OpId,
) {
    let call = rig.collector.log().op("gadget.update");
    let id = call
        .id()
        .expect("an enabled console numbers its operations");
    (call, id)
}

/// The records of `target` the rig's console collected.
fn collected(rig: &TargetRig, target: &str) -> Vec<Arc<torchsnap_base::console::Record>> {
    rig.collector
        .records()
        .into_iter()
        .filter(|record| record.target == target)
        .collect()
}

#[test]
fn the_records_of_a_failed_tick_and_of_a_failed_setting_join_the_call() {
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);
    let tick = [Queued {
        event: Event::Tick("nightly".into()),
        stamp: None,
    }];

    rig.target
        .settle(&tick, Some(op), &Err("the disk is full".into()));
    rig.target
        .settle(&[setting_event()], Some(op), &Err("it failed".into()));
    call.finish("done");

    let lane = collected(&rig, "gadget.lane");
    assert_eq!(
        lane.iter().map(|record| record.op).collect::<Vec<_>>(),
        [Some(op), Some(op)]
    );
}

#[test]
fn the_drops_of_the_effects_of_a_tick_join_the_call() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);
    let tick = [Queued {
        event: Event::Tick("nightly".into()),
        stamp: None,
    }];

    rig.target.settle(
        &tick,
        Some(op),
        &Ok(update_of(vec![Wit::CloseView, Wit::RerunQuery])),
    );
    call.finish("done");

    let dropped = collected(&rig, "gadget.effect");
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert_eq!(dropped[0].op, Some(op));
    let links = rig.links.as_ref().expect("the links are alive");
    assert_eq!(
        *links.honoured_ops.lock().expect("not poisoned"),
        [Some(op)]
    );
}

#[test]
fn the_records_of_a_late_answer_join_the_call() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);
    let action = [Queued {
        event: Event::Action("go".into()),
        stamp: Some(fresh_stamp()),
    }];
    let took = std::time::Duration::from_secs(2);

    rig.target
        .settle_late(&action, Some(op), Err("too slow".into()), took);
    rig.target.settle_late(
        &action,
        Some(op),
        Ok(update_of(vec![Wit::Dismiss, Wit::CloseView])),
        took,
    );
    call.finish("done");

    let lane = collected(&rig, "gadget.lane");
    assert_eq!(lane.len(), 2, "{lane:?}");
    assert!(lane.iter().all(|record| record.op == Some(op)), "{lane:?}");
    let links = rig.links.as_ref().expect("the links are alive");
    assert_eq!(
        *links.honoured_ops.lock().expect("not poisoned"),
        [Some(op)]
    );
}

#[test]
fn a_call_without_an_operation_writes_its_records_without_one() {
    let rig = target_rig("minimal-gadget", true);
    let tick = [Queued {
        event: Event::Tick("nightly".into()),
        stamp: None,
    }];

    rig.target
        .settle(&tick, None, &Err("the disk is full".into()));

    assert_eq!(collected(&rig, "gadget.lane")[0].op, None);
}

#[test]
fn the_effect_drops_of_a_view_call_join_its_operation() {
    use crate::bindings::torchsnap::gadget::ui_types::{Effect as Wit, Extension, ViewUpdate};
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);
    let update = ViewUpdate {
        render: None,
        images: Vec::new(),
        effects: vec![Wit::Extension(Extension {
            kind: "later".into(),
            args: Vec::new(),
        })],
        subscriptions: Vec::new(),
        wake: Vec::new(),
        wake_gadget: false,
    };

    rig.target.session_outcome(
        torchsnap_gadget_services::host_api::views::SessionId(1),
        crate::runtime::instance::Traced {
            result: Ok(Ok(update)),
            op: Some(op),
        },
    );
    call.finish("done");

    let dropped = collected(&rig, "gadget.effect");
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert_eq!(dropped[0].op, Some(op));
}

// ----- timers are threads ----------------------------------------

fn timer_thread(key: &str) -> torchsnap_base::console::ThreadKey {
    torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Timer, key)
}

#[test]
fn the_call_of_a_timer_tick_is_in_the_thread_of_its_key() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let bridge = async_bridge_in(tmp.path(), context).0;
    let lane = bridge.lane().expect("enabled");

    lane.enqueue(Queued {
        event: Event::Tick("fast".into()),
        stamp: None,
    });
    log_after_idle(&bridge);

    let call = record_saying(&collector, "gadget.update", "took 1 events");
    assert_eq!(call.threads, [timer_thread("fast")]);
}

#[test]
fn two_ticks_of_a_timer_share_its_thread_and_another_timer_has_its_own() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let bridge = async_bridge_in(tmp.path(), context).0;
    let lane = bridge.lane().expect("enabled");

    for key in ["fast", "fast", "slow"] {
        lane.enqueue(Queued {
            event: Event::Tick(key.into()),
            stamp: None,
        });
        log_after_idle(&bridge);
    }

    let threads: Vec<_> = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.update")
        .filter(|record| {
            record
                .threads
                .iter()
                .any(|thread| thread.kind == torchsnap_base::console::ThreadKind::Timer)
        })
        .map(|record| record.threads.clone())
        .collect();
    assert_eq!(
        threads,
        [
            vec![timer_thread("fast")],
            vec![timer_thread("fast")],
            vec![timer_thread("slow")]
        ]
    );
}

#[test]
fn a_call_with_no_timer_event_is_in_no_thread() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let bridge = async_bridge_in(tmp.path(), context).0;

    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
    log_after_idle(&bridge);

    let call = record_saying(&collector, "gadget.update", "took 1 events");
    assert_eq!(call.threads, []);
}

#[test]
fn the_warning_for_a_timer_tick_the_gadget_could_not_take_is_in_the_thread_of_the_timer() {
    let rig = target_rig("minimal-gadget", true);
    let tick = Queued {
        event: Event::Tick("fast".into()),
        stamp: None,
    };

    rig.target
        .settle(&[tick], None, &Err("it failed".to_owned()));

    let warned = collected(&rig, "gadget.lane");
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[0].threads, [timer_thread("fast")]);
}

#[test]
fn a_warning_about_a_session_is_in_its_thread_and_any_other_is_in_none() {
    let rig = target_rig("minimal-gadget", true);

    rig.target.warn_session(
        torchsnap_gadget_services::host_api::views::SessionId(4),
        "about a view",
    );
    rig.target.warn("about the gadget");

    let threads: Vec<_> = collected(&rig, "gadget.lane")
        .iter()
        .map(|record| (record.message.clone(), record.threads.clone()))
        .collect();
    assert_eq!(
        threads,
        [
            (
                "about a view".to_owned(),
                vec![torchsnap_gadget_services::host_api::views::session_thread(
                    torchsnap_gadget_services::host_api::views::SessionId(4)
                )]
            ),
            ("about the gadget".to_owned(), vec![]),
        ]
    );
}

#[test]
fn the_gadget_wide_effects_of_a_view_call_reach_the_slot_under_its_operation() {
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);

    rig.target
        .honour_view_effects(Some(op), vec![Effect::RerunQuery]);
    call.finish("done");

    let links = rig.links.as_ref().expect("the links are alive");
    assert_eq!(
        *links.honoured_ops.lock().expect("not poisoned"),
        [Some(op)]
    );
}
