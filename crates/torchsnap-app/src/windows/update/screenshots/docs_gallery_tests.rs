// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn offer() -> Available {
    match docs_available() {
        Phase::Available(offer) => offer,
        other => panic!("the offer is an available phase, not {other:?}"),
    }
}

#[test]
fn the_offer_goes_from_the_version_the_docs_install_to_the_next_one() {
    let offer = offer();

    assert_eq!(offer.installed, "0.17.0");
    assert_eq!(offer.version, "0.18.0");
}

#[test]
fn the_offer_carries_the_notes_of_the_offered_version_only() {
    let offer = offer();

    assert_eq!(
        offer
            .releases
            .iter()
            .map(|release| release.version.as_str())
            .collect::<Vec<_>>(),
        ["0.18.0"],
        "no release between 0.17.0 and 0.18.0 has notes of its own"
    );
}

#[test]
fn the_release_notes_hold_no_link() {
    for release in offer().releases {
        for marker in ["http", "](", "www."] {
            assert!(
                !release.notes.contains(marker),
                "a link would have to exist: {}",
                release.notes
            );
        }
    }
}

#[test]
fn the_offer_names_no_pending_gadget_change() {
    assert_eq!(offer().pending_gadget_changes, 0);
}

#[test]
fn the_failed_update_stops_at_the_download_and_names_why() {
    match docs_failed() {
        Phase::Failed { step, error, .. } => {
            assert_eq!(step, FailedStep::Download);
            assert!(
                error.to_string().contains("connection reset by peer"),
                "{error}"
            );
        }
        other => panic!("a failed phase, not {other:?}"),
    }
}
