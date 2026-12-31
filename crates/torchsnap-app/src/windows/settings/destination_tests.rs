// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::test_support::gadgets::bundled;
use crate::test_support::ids::gid;

fn gadgets() -> Vec<GadgetDescription> {
    vec![
        bundled("app-torchsnap-calculator", "Calculator"),
        bundled("general", "Shadows a page"),
    ]
}

#[test]
fn every_fixed_page_resolves_from_its_id() {
    for page in Destination::FIXED {
        assert_eq!(Destination::resolve(page.id(), &[]), page);
    }
}

#[test]
fn the_developer_page_is_the_last_fixed_page() {
    assert_eq!(Destination::FIXED.last(), Some(&Destination::Developer));
    assert_eq!(Destination::Developer.id(), "developer");
    assert_eq!(Destination::Developer.fixed_label(), Some("Developer"));
    assert_eq!(Destination::Developer.fixed_icon(), Some("code-bracket"));
}

#[test]
fn a_listed_gadget_resolves_to_its_page() {
    assert_eq!(
        Destination::resolve("app-torchsnap-calculator", &gadgets()),
        Destination::Gadget(gid("app-torchsnap-calculator"))
    );
}

#[test]
fn an_unknown_id_falls_back_to_the_gadgets_page() {
    assert_eq!(
        Destination::resolve("no-such-page", &gadgets()),
        Destination::Gadgets
    );
    assert_eq!(Destination::resolve("", &gadgets()), Destination::Gadgets);
    for text in ["Calculator", "../calculator", "calculator "] {
        assert_eq!(
            Destination::resolve(text, &gadgets()),
            Destination::FALLBACK,
            "{text:?}"
        );
    }
}

#[test]
fn a_fixed_page_wins_over_a_gadget_with_its_id() {
    assert_eq!(
        Destination::resolve("general", &gadgets()),
        Destination::General
    );
}

#[test]
fn fixed_pages_have_a_label_and_an_icon_and_gadget_pages_neither() {
    for page in Destination::FIXED {
        assert!(page.fixed_label().is_some(), "{page:?}");
        assert!(page.fixed_icon().is_some(), "{page:?}");
    }
    let gadget = Destination::Gadget(gid("app-torchsnap-calculator"));
    assert_eq!(gadget.fixed_label(), None);
    assert_eq!(gadget.fixed_icon(), None);
    assert_eq!(gadget.id(), "app-torchsnap-calculator");
}
