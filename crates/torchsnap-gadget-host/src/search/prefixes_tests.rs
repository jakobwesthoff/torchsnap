// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::Route;
use crate::lifecycle::GadgetSlot;
use crate::search::prefixes::{find_prefix_match, prefix_claims, route_of};
use crate::test_support::mock_gadget::{MockGadget, gadget_slots, test_slot};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::gadget_contract::PrefixClaim;

// =======================================================
// find_prefix_match() tests
// =======================================================

#[test]
fn no_gadgets_no_match() {
    let gadgets = gadget_slots(vec![]);
    assert!(find_prefix_match(&gadgets, "=2+2").is_none());
}

#[test]
fn no_prefix_gadgets_no_match() {
    let gadgets = gadget_slots(vec![MockGadget::new("a"), MockGadget::new("b")]);
    assert!(find_prefix_match(&gadgets, "hello").is_none());
}

#[test]
fn single_prefix_match() {
    let gadgets = gadget_slots(vec![MockGadget::new("calc").with_prefixes(&["="])]);
    let (gadget, prefix) = find_prefix_match(&gadgets, "=2+2").unwrap();
    assert_eq!(gadget.id(), "calc");
    assert_eq!(prefix, "=");
}

#[test]
fn longest_prefix_wins() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("short").with_prefixes(&["!"]),
        MockGadget::new("long").with_prefixes(&["!g"]),
    ]);

    // "!google" matches both "!" and "!g" — longest wins.
    let (gadget, prefix) = find_prefix_match(&gadgets, "!google").unwrap();
    assert_eq!(gadget.id(), "long");
    assert_eq!(prefix, "!g");
}

#[test]
fn prefix_must_be_at_start() {
    let gadgets = gadget_slots(vec![MockGadget::new("calc").with_prefixes(&["="])]);
    // "hello =" doesn't start with "=".
    assert!(find_prefix_match(&gadgets, "hello =").is_none());
}

#[test]
fn disabled_gadget_prefix_skipped() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("calc")
            .with_prefixes(&["="])
            .with_enabled(false),
    ]);
    assert!(find_prefix_match(&gadgets, "=2+2").is_none());
}

#[test]
fn disabled_gadget_skipped_fallback_to_shorter() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("disabled-long")
            .with_prefixes(&["!g"])
            .with_enabled(false),
        MockGadget::new("enabled-short").with_prefixes(&["!"]),
    ]);

    let (gadget, prefix) = find_prefix_match(&gadgets, "!google").unwrap();
    assert_eq!(gadget.id(), "enabled-short");
    assert_eq!(prefix, "!");
}

// =======================================================
// Who owns a prefix two gadgets claim
// =======================================================

fn kind_slot(id: &str, prefixes: &[&str], kind: GadgetSourceKind) -> GadgetSlot {
    test_slot(Arc::new(MockGadget::new(id).with_prefixes(prefixes)), kind)
}

#[test]
fn a_bundled_gadget_keeps_a_prefix_a_user_gadget_claims_too() {
    let slots = vec![
        kind_slot("user", &["!"], GadgetSourceKind::User),
        kind_slot("bundled", &["!"], GadgetSourceKind::System),
    ];

    let (gadget, prefix) = find_prefix_match(&slots, "!x").expect("someone owns it");

    assert_eq!(gadget.id(), "bundled");
    assert_eq!(prefix, "!");
}

#[test]
fn of_two_user_gadgets_the_one_that_started_first_keeps_the_prefix() {
    let slots = vec![
        kind_slot("later", &["!"], GadgetSourceKind::User),
        kind_slot("earlier", &["!"], GadgetSourceKind::User),
    ];
    slots[1].start_order.store(1, Ordering::SeqCst);
    slots[0].start_order.store(2, Ordering::SeqCst);

    let (gadget, _) = find_prefix_match(&slots, "!x").expect("someone owns it");

    assert_eq!(gadget.id(), "earlier");
}

#[test]
fn the_loser_of_a_prefix_keeps_its_other_prefixes() {
    let slots = vec![
        kind_slot("user", &["!", "u:"], GadgetSourceKind::User),
        kind_slot("bundled", &["!"], GadgetSourceKind::System),
    ];

    let (gadget, prefix) = find_prefix_match(&slots, "u:x").expect("the user's own prefix");

    assert_eq!(gadget.id(), "user");
    assert_eq!(prefix, "u:");
    assert_eq!(
        find_prefix_match(&slots, "!x").expect("owned").0.id(),
        "bundled"
    );
}

fn claims(slots: &[GadgetSlot], id: &str) -> Vec<(String, Option<GadgetId>)> {
    prefix_claims(slots, &gid(id))
        .into_iter()
        .map(|claim| (claim.prefix, claim.lost_to))
        .collect()
}

// =======================================================
// Routing over search and view prefixes
// =======================================================

fn view_slot(
    id: &str,
    prefixes: &[&str],
    views: &[(&str, Option<&str>)],
    kind: GadgetSourceKind,
) -> GadgetSlot {
    test_slot(
        Arc::new(
            MockGadget::new(id)
                .with_prefixes(prefixes)
                .with_views(views),
        ),
        kind,
    )
}

#[test]
fn a_view_prefix_claim_carries_what_people_call_the_view() {
    let gadget = MockGadget::new("calc").with_views(&[("calc", Some("="))]);
    let mut gadget = gadget;
    gadget.views[0] = gadget.views[0]
        .clone()
        .with_title(Some("Calculator".into()));
    let slots = vec![test_slot(Arc::new(gadget), GadgetSourceKind::System)];

    let claims = prefix_claims(&slots, &gid("calc"));

    assert_eq!(claims[0].view.as_deref(), Some("calc"));
    assert_eq!(claims[0].view_title.as_deref(), Some("Calculator"));
}

fn view_route(gadget: &str, view: &str, prefix: &str) -> Route {
    Route::View {
        gadget: gid(gadget),
        view: view.to_owned(),
        prefix: prefix.to_owned(),
    }
}

fn search_route(gadget: &str, prefix: &str) -> Route {
    Route::Search {
        gadget: gid(gadget),
        prefix: prefix.to_owned(),
    }
}

#[test]
fn route_picks_the_longest_prefix_across_search_and_view_prefixes() {
    let slots = vec![
        view_slot(
            "notes",
            &["n:"],
            &[("list", Some("n:l ")), ("plain", None)],
            GadgetSourceKind::User,
        ),
        kind_slot("calc", &["="], GadgetSourceKind::System),
    ];

    assert_eq!(
        route_of(&slots, "n:l milk"),
        view_route("notes", "list", "n:l ")
    );
    assert_eq!(route_of(&slots, "n:l"), search_route("notes", "n:"));
    assert_eq!(route_of(&slots, "n:x"), search_route("notes", "n:"));
    assert_eq!(route_of(&slots, "=2+2"), search_route("calc", "="));
    assert_eq!(route_of(&slots, "milk"), Route::Plain);
    assert_eq!(route_of(&slots, ""), Route::Plain);
}

#[test]
fn a_disabled_gadget_routes_no_view() {
    let slots = vec![view_slot(
        "notes",
        &[],
        &[("list", Some("v "))],
        GadgetSourceKind::User,
    )];
    slots[0].enabled.store(false, Ordering::SeqCst);

    assert_eq!(route_of(&slots, "v milk"), Route::Plain);
}

#[test]
fn two_gadgets_with_one_view_prefix_route_to_the_bundled_one() {
    let slots = vec![
        view_slot("user", &[], &[("mine", Some("="))], GadgetSourceKind::User),
        view_slot(
            "calc",
            &[],
            &[("calc", Some("="))],
            GadgetSourceKind::System,
        ),
    ];

    assert_eq!(route_of(&slots, "=2"), view_route("calc", "calc", "="));
    let user = prefix_claims(&slots, &gid("user"));
    assert_eq!(
        user,
        [PrefixClaim {
            prefix: "=".into(),
            lost_to: Some(gid("calc")),
            view: Some("mine".into()),
            view_title: None,
        }]
    );
    assert_eq!(prefix_claims(&slots, &gid("calc"))[0].lost_to, None);
}

#[test]
fn two_gadgets_with_one_view_prefix_route_to_the_one_enabled_first() {
    let slots = vec![
        view_slot("later", &[], &[("a", Some("!"))], GadgetSourceKind::User),
        view_slot("earlier", &[], &[("b", Some("!"))], GadgetSourceKind::User),
    ];
    slots[1].start_order.store(1, Ordering::SeqCst);
    slots[0].start_order.store(2, Ordering::SeqCst);

    assert_eq!(route_of(&slots, "!x"), view_route("earlier", "b", "!"));
    assert_eq!(
        claims(&slots, "later"),
        [("!".into(), Some(gid("earlier")))]
    );
}

#[test]
fn a_view_prefix_competes_with_another_gadgets_search_prefix() {
    let slots = vec![
        view_slot("user", &[], &[("mine", Some(":"))], GadgetSourceKind::User),
        kind_slot("emoji", &[":"], GadgetSourceKind::System),
    ];

    assert_eq!(route_of(&slots, ":smile"), search_route("emoji", ":"));
    assert_eq!(claims(&slots, "user"), [(":".into(), Some(gid("emoji")))]);
}

#[test]
fn a_gadget_lists_its_search_prefixes_before_its_view_prefixes() {
    let slots = vec![view_slot(
        "notes",
        &["n:"],
        &[("list", Some("v ")), ("plain", None)],
        GadgetSourceKind::User,
    )];

    let listed: Vec<(String, Option<String>)> = prefix_claims(&slots, &gid("notes"))
        .into_iter()
        .map(|claim| (claim.prefix, claim.view))
        .collect();
    assert_eq!(
        listed,
        [("n:".into(), None), ("v ".into(), Some("list".into()))]
    );
}

#[test]
fn a_gadget_lists_the_prefixes_it_claims_and_owns() {
    let slots = vec![kind_slot("calc", &["=", "calc:"], GadgetSourceKind::System)];

    assert_eq!(
        claims(&slots, "calc"),
        [("=".to_string(), None), ("calc:".to_string(), None)]
    );
}

#[test]
fn the_loser_of_a_prefix_lists_it_with_the_gadget_that_owns_it() {
    let slots = vec![
        kind_slot("user", &["!", "u:"], GadgetSourceKind::User),
        kind_slot("bundled", &["!"], GadgetSourceKind::System),
    ];

    assert_eq!(
        claims(&slots, "user"),
        [
            ("!".to_string(), Some(gid("bundled"))),
            ("u:".to_string(), None)
        ]
    );
    assert_eq!(claims(&slots, "bundled"), [("!".to_string(), None)]);
}

#[test]
fn a_gadget_that_is_off_or_unknown_lists_no_prefixes() {
    let slots = vec![kind_slot("calc", &["="], GadgetSourceKind::System)];
    slots[0].enabled.store(false, Ordering::SeqCst);

    assert!(claims(&slots, "calc").is_empty());
    assert!(claims(&slots, "nobody").is_empty());
}

#[test]
fn multi_char_prefix() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("emoji").with_prefixes(&[":"]),
        MockGadget::new("http").with_prefixes(&["http://", "https://"]),
    ]);

    let (gadget, prefix) = find_prefix_match(&gadgets, "https://example.com").unwrap();
    assert_eq!(gadget.id(), "http");
    assert_eq!(prefix, "https://");
}

#[test]
fn exact_prefix_query() {
    // Query is exactly the prefix with nothing after it.
    let gadgets = gadget_slots(vec![MockGadget::new("emoji").with_prefixes(&[":"])]);
    let (gadget, prefix) = find_prefix_match(&gadgets, ":").unwrap();
    assert_eq!(gadget.id(), "emoji");
    assert_eq!(prefix, ":");
}

#[test]
fn multiple_prefixes_same_gadget() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("multi").with_prefixes(&["http://", "https://"]),
    ]);

    let (_, prefix) = find_prefix_match(&gadgets, "http://foo.com").unwrap();
    assert_eq!(prefix, "http://");

    let (_, prefix) = find_prefix_match(&gadgets, "https://foo.com").unwrap();
    assert_eq!(prefix, "https://");
}
