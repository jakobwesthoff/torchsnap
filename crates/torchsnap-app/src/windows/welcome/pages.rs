// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What each page of the welcome says: headings, the forward button's
//! label and the texts of the third page.

use std::time::Duration;

use torchsnap_platform::Features;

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

    /// The page's heading on a platform with `features`, when the
    /// shortcut works (`shortcut_works`) and when it does not. Only the
    /// last page tells the two apart. Without a login item the third page
    /// holds only the update switch.
    pub fn heading_for(self, shortcut_works: bool, features: Features) -> &'static str {
        match self {
            Self::Choices if !features.login_item => "Updates",
            Self::Done if !shortcut_works => "Almost set",
            other => other.heading(),
        }
    }

    /// The label of the forward button, which names the page it leads
    /// to on a platform with `features`. The last page has none.
    pub fn forward_label(self, features: Features) -> Option<&'static str> {
        match self {
            Self::Welcome => Some("Choose your shortcut"),
            Self::Shortcut if !features.login_item => Some("Next: Updates"),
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
/// The note under the update switch alone, without a login item.
pub const CHOICES_NOTE_UPDATES_ONLY: &str = "This can be changed later in Settings.";

pub const DONE_BEFORE_KEYS: &str = "Press";
pub const DONE_AFTER_KEYS: &str = "now to open the launcher.";
/// The last page's instruction where the app registers no global shortcut
/// and the desktop's shortcut opens the launcher.
pub const DONE_DESKTOP_SHORTCUT: &str =
    "Press the shortcut you set in your desktop to open the launcher.";
pub const OPEN_LAUNCHER: &str = "Open the launcher";
pub const GO_BACK_TO_SHORTCUT: &str = "Go back to choose another shortcut";

/// How long a page takes to fade in.
pub const PAGE_FADE_DURATION: Duration = Duration::from_millis(280);

/// What a screen reader is told when `page` appears.
///
/// The window is not rebuilt between pages, so nothing else tells a
/// reader that the content changed.
pub fn announcement(page: Page, shortcut_works: bool, features: Features) -> String {
    format!(
        "Page {} of {}: {}",
        page.number(),
        Page::COUNT,
        page.heading_for(shortcut_works, features)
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
#[path = "pages_tests.rs"]
mod tests;
