// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The prefixes a gadget describes.

use super::super::*;
use super::support::*;
use torchsnap_base::console::testing::quiet_console;

fn list(prefixes: &[&str]) -> Vec<String> {
    prefixes.iter().map(|p| (*p).to_owned()).collect()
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

// =========================================================
// Described prefixes
// =========================================================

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

#[test]
fn the_described_prefixes_are_the_ones_the_host_routes_by() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge_edited(tmp.path(), quiet_console(), |_| {});

    assert_eq!(&*Gadget::search_prefixes(&bridge), ["as:"]);
}

#[test]
fn the_described_prefixes_stop_routing_when_the_gadget_is_turned_off() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());
    assert_eq!(&*Gadget::search_prefixes(&bridge), ["as:"]);

    Gadget::disable(&bridge);

    assert!(Gadget::search_prefixes(&bridge).is_empty());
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
