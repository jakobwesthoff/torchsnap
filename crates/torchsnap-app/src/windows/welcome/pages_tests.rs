// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn each_forward_button_names_the_page_it_leads_to() {
    assert_eq!(Page::Welcome.forward_label(), Some("Choose your shortcut"));
    assert_eq!(
        Page::Shortcut.forward_label(),
        Some("Next: Startup and updates")
    );
    assert_eq!(Page::Choices.forward_label(), Some("Next: Try it"));
    assert_eq!(Page::Done.forward_label(), None);
}

#[test]
fn the_way_back_to_the_shortcut_is_named() {
    assert_eq!(GO_BACK_TO_SHORTCUT, "Go back to choose another shortcut");
}

#[test]
fn a_page_is_announced_with_its_number_and_heading() {
    assert_eq!(
        announcement(Page::Shortcut, true),
        "Page 2 of 4: Your shortcut"
    );
    assert_eq!(announcement(Page::Done, true), "Page 4 of 4: You're set");
}

#[test]
fn the_announcement_of_the_last_page_follows_its_heading() {
    assert_eq!(announcement(Page::Done, false), "Page 4 of 4: Almost set");
}

#[test]
fn the_last_page_is_headed_almost_set_when_the_shortcut_failed() {
    assert_eq!(Page::Done.heading_for(true), "You're set");
    assert_eq!(Page::Done.heading_for(false), "Almost set");
}

#[test]
fn the_other_pages_keep_their_heading_whatever_the_shortcut_does() {
    for page in [Page::Welcome, Page::Shortcut, Page::Choices] {
        assert_eq!(page.heading_for(false), page.heading(), "{page:?}");
        assert_eq!(page.heading_for(true), page.heading(), "{page:?}");
    }
}

#[test]
fn the_headings_are_those_of_the_pages() {
    let headings: Vec<&str> = [Page::Welcome, Page::Shortcut, Page::Choices, Page::Done]
        .into_iter()
        .map(Page::heading)
        .collect();
    assert_eq!(
        headings,
        [
            "Welcome to Torchsnap",
            "Your shortcut",
            "Startup and updates",
            "You're set"
        ]
    );
}

#[test]
fn the_update_text_says_what_the_request_carries() {
    assert!(CHECKS_DESCRIPTION.contains("asks torchsnap.app"));
    assert!(
        CHECKS_DESCRIPTION
            .contains("The request carries your IP address and nothing else about you")
    );
}

#[test]
fn a_page_fades_in_over_280_ms_from_six_points_below() {
    assert_eq!(PAGE_FADE_DURATION, Duration::from_millis(280));
    assert_eq!(fade_step(0.0), (0.0, 6.0));
    assert_eq!(fade_step(1.0), (1.0, 0.0));
    let (opacity, offset) = fade_step(0.5);
    assert!(opacity > 0.5, "ease-out is ahead of linear: {opacity}");
    assert!((offset - 6.0 * (1.0 - opacity)).abs() < 1e-6);
}

#[test]
fn a_progress_outside_the_range_is_clamped() {
    assert_eq!(fade_step(-1.0), fade_step(0.0));
    assert_eq!(fade_step(2.0), fade_step(1.0));
}
