// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Building, enabling and disabling a bridge and its instance.

use super::super::*;
use super::support::*;
use torchsnap_base::console::testing::{collecting_console, quiet_console};
use torchsnap_gadget_services::gadget_source::source::DirectorySource;
use torchsnap_gadget_ui::Effect;

// ----- views the gadget describes --------------------------------

fn view_names(bridge: &WasmGadgetBridge) -> Vec<(String, Option<String>)> {
    Gadget::views(bridge)
        .iter()
        .map(|info| (info.name.clone(), info.prefix.clone()))
        .collect()
}

// =========================================================
// Building and enabling a bridge
// =========================================================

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

// =========================================================
// A start that fails
// =========================================================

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
    assert!(Gadget::view_sessions(&bridge).is_none());
    assert!(bridge.lane().is_none());
    assert!(bridge.current_instance().is_none());
    assert!(Gadget::search_prefixes(&bridge).is_empty());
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

// =========================================================
// The instance
// =========================================================

#[test]
fn a_disabled_gadget_has_no_lane_and_the_old_lane_takes_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    Gadget::disable(&bridge);

    assert!(Gadget::view_sessions(&bridge).is_none());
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
api = "0.19"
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
