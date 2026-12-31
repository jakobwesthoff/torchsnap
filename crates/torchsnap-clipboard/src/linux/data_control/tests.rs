// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn text(value: &str) -> ClipContent {
    ClipContent::Text(value.to_owned())
}

#[test]
fn the_first_event_is_the_clipboard_at_start_and_skipped() {
    let mut events = EventFilter::default();
    assert!(!events.takes(EventKind::Changed));
    assert!(events.takes(EventKind::Changed));
}

#[test]
fn a_first_cleared_event_is_skipped_as_the_clipboard_at_start() {
    let mut events = EventFilter::default();
    assert!(!events.takes(EventKind::Cleared));
    assert!(events.takes(EventKind::Changed));
}

#[test]
fn a_later_cleared_event_is_ignored() {
    let mut events = EventFilter::default();
    assert!(!events.takes(EventKind::Changed));
    assert!(!events.takes(EventKind::Cleared));
    assert!(events.takes(EventKind::Changed));
}

#[test]
fn an_offer_with_the_marker_is_an_own_write_and_reads_nothing() {
    assert_eq!(
        plan_offer(&[
            "text/plain;charset=utf-8",
            "x-kde-passwordManagerHint",
            "app.torchsnap.clipboard-self-write",
        ]),
        OfferPlan {
            own_write: true,
            hint: false,
            content: Vec::new(),
        }
    );
}

#[test]
fn an_offer_with_the_hint_reads_it_first() {
    assert_eq!(
        plan_offer(&[
            "text/plain",
            "x-kde-passwordManagerHint",
            "text/plain;charset=utf-8",
        ]),
        OfferPlan {
            own_write: false,
            hint: true,
            content: vec![(ClipFormat::Text, "text/plain;charset=utf-8".to_owned())],
        }
    );
}

#[test]
fn each_format_receives_the_first_offered_type_of_its_row() {
    assert_eq!(
        plan_offer(&[
            "text/html",
            "text/plain",
            "image/png",
            "text/uri-list",
            "x-special/gnome-copied-files",
        ]),
        OfferPlan {
            own_write: false,
            hint: false,
            content: vec![
                (ClipFormat::Text, "text/plain".to_owned()),
                (ClipFormat::Files, "text/uri-list".to_owned()),
                (ClipFormat::Html, "text/html".to_owned()),
                (ClipFormat::Image, "image/png".to_owned()),
            ],
        }
    );
}

#[test]
fn an_offer_without_a_known_type_reads_nothing() {
    assert_eq!(
        plan_offer(&["application/x-kde-onlyReplaceEmpty"]),
        OfferPlan {
            own_write: false,
            hint: false,
            content: Vec::new(),
        }
    );
}

#[test]
fn a_change_with_no_readable_format_is_not_delivered() {
    assert_eq!(change_from_reads(Vec::new()), None);
    assert_eq!(
        change_from_reads(vec![(ClipFormat::Text, Ok(text("x")))]),
        Some(ClipboardChange {
            contents: vec![text("x")],
            origin: ContentOrigin::default(),
        })
    );
}

#[test]
fn a_format_whose_read_failed_is_missing() {
    assert_eq!(
        change_from_reads(vec![
            (ClipFormat::Text, Ok(text("x"))),
            (ClipFormat::Image, Err(ReadFailure::TimedOut)),
        ]),
        Some(ClipboardChange {
            contents: vec![text("x")],
            origin: ContentOrigin::default(),
        })
    );
    assert_eq!(
        change_from_reads(vec![(ClipFormat::Image, Err(ReadFailure::TimedOut))]),
        None
    );
}
