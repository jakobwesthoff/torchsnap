// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What each page of the welcome says: headings, the forward button's
//! label and the texts of the third page.

use std::time::Duration;

use super::model::Page;

impl Page {
    /// The page's heading.
    pub fn heading(self) -> &'static str {
        match self {
            Self::Welcome => "Welcome to Torchsnap",
            Self::Shortcut => "Your shortcut",
            Self::Choices => "Startup and updates",
            Self::Done => "You're set",
        }
    }

    /// The page's heading when the shortcut works (`shortcut_works`) and
    /// when it does not. Only the last page tells the two apart.
    pub fn heading_for(self, shortcut_works: bool) -> &'static str {
        match self {
            Self::Done if !shortcut_works => "Almost set",
            other => other.heading(),
        }
    }

    /// The label of the forward button, which names the page it leads
    /// to. The last page has none.
    pub fn forward_label(self) -> Option<&'static str> {
        match self {
            Self::Welcome => Some("Choose your shortcut"),
            Self::Shortcut => Some("Next: Startup and updates"),
            Self::Choices => Some("Next: Try it"),
            Self::Done => None,
        }
    }
}

pub const INTRO: &str = "Torchsnap is a launcher that lives in your menu bar. It opens on a \
    keyboard shortcut, you type what you are looking for, and it gets out of the way again. \
    Three short steps set it up.";

pub const SHORTCUT_INTRO: &str = "Torchsnap opens with this shortcut. Click Change to record a \
    different one, for example when another app already uses it.";

pub const LOGIN_LABEL: &str = "Launch at login";
pub const LOGIN_DESCRIPTION: &str =
    "Start Torchsnap when you log in, so the shortcut always works.";

pub const CHECKS_LABEL: &str = "Check for updates automatically";
pub const CHECKS_DESCRIPTION: &str = "Once a day, Torchsnap asks torchsnap.app for the newest \
    version. The request carries your IP address and nothing else about you. You can check by \
    hand from the menu bar at any time.";

pub const CHOICES_NOTE: &str = "Both can be changed later in Settings.";

pub const DONE_BEFORE_KEYS: &str = "Press";
pub const DONE_AFTER_KEYS: &str = "now to open the launcher.";
pub const OPEN_LAUNCHER: &str = "Open the launcher";
pub const GO_BACK_TO_SHORTCUT: &str = "Go back to choose another shortcut";

/// How long a page takes to fade in.
pub const FADE: Duration = Duration::from_millis(280);

/// What a screen reader is told when `page` appears.
///
/// The window is not rebuilt between pages, so nothing else tells a
/// reader that the content changed.
pub fn announcement(page: Page, shortcut_works: bool) -> String {
    format!(
        "Page {} of {}: {}",
        page.number(),
        Page::COUNT,
        page.heading_for(shortcut_works)
    )
}

/// How far below its place a page starts.
pub const FADE_OFFSET: f32 = 6.0;

/// A page's opacity and its distance below its place, `progress` of the
/// way through the fade (0 to 1), on an ease-out curve.
pub fn fade_step(progress: f32) -> (f32, f32) {
    let progress = progress.clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - progress).powi(3);
    (eased, FADE_OFFSET * (1.0 - eased))
}

#[cfg(test)]
mod tests {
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
        assert_eq!(FADE, Duration::from_millis(280));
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
}
