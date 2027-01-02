// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the update window says and which buttons it offers for each
//! phase. Pure functions of the `Phase`, so the render code and the
//! snapshot read the same words.

use torchsnap_updates::state::{Available, FailedStep, Phase};

/// A button of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Closes the window. The phase keeps what it was.
    Close,
    /// Closes the window of an offered update; the tray then names the
    /// update.
    Later,
    /// Closes the window of a finished check.
    Ok,
    CheckNow,
    /// After a failure: installs the offered update again when the failed
    /// step was part of the install, otherwise starts a new check.
    Retry,
    SkipVersion,
    Install,
    /// Opens the browser on the file of the new version, to install it by
    /// hand.
    Download,
}

impl Choice {
    pub fn label(self) -> &'static str {
        match self {
            Self::Close => "Close",
            Self::Later => "Later",
            Self::Ok => "OK",
            Self::CheckNow => "Check Now",
            Self::Retry => "Try Again",
            Self::SkipVersion => "Skip This Version",
            Self::Install => "Install and Restart",
            Self::Download => "Download in Browser",
        }
    }

    /// The part of an element id and a debug selector.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Close => "close",
            Self::Later => "later",
            Self::Ok => "ok",
            Self::CheckNow => "check-now",
            Self::Retry => "retry",
            Self::SkipVersion => "skip",
            Self::Install => "install",
            Self::Download => "download",
        }
    }

    /// Whether the button stands at the left of the window, apart from the
    /// ones that act on the update.
    pub fn stands_left(self) -> bool {
        matches!(self, Self::SkipVersion | Self::Later)
    }
}

/// The address [`Choice::Download`] opens in `phase`, `None` where the
/// phase offers no download.
pub fn download_url(phase: &Phase) -> Option<&str> {
    match phase {
        Phase::Available(available) => Some(&available.download_url),
        Phase::Failed { download_url, .. } => download_url.as_deref(),
        _ => None,
    }
}

/// The buttons of `phase` from left to right.
pub fn choices(phase: &Phase) -> Vec<Choice> {
    match phase {
        Phase::Idle => vec![Choice::Close, Choice::CheckNow],
        Phase::Checking => vec![Choice::Close],
        Phase::UpToDate { .. } | Phase::Unsupported { .. } => vec![Choice::Ok],
        Phase::Failed { download_url, .. } => match download_url {
            Some(_) => vec![Choice::Close, Choice::Download, Choice::Retry],
            None => vec![Choice::Close, Choice::Retry],
        },
        Phase::Available(available) => {
            let mut choices = vec![Choice::SkipVersion, Choice::Later, Choice::Download];
            if available.location_problem.is_none() {
                choices.push(Choice::Install);
            }
            choices
        }
        Phase::Downloading { .. } | Phase::Installing { .. } => vec![],
    }
}

/// The button Return presses, `None` while Return does nothing. Always
/// the last button.
pub fn primary(phase: &Phase) -> Option<Choice> {
    match phase {
        Phase::Checking | Phase::Downloading { .. } | Phase::Installing { .. } => None,
        _ => choices(phase).last().copied(),
    }
}

/// The name of the phase in the snapshot.
pub fn state_name(phase: &Phase) -> &'static str {
    match phase {
        Phase::Idle => "idle",
        Phase::Checking => "checking",
        Phase::UpToDate { .. } => "up_to_date",
        Phase::Available(_) => "available",
        Phase::Unsupported { .. } => "unsupported",
        Phase::Downloading { .. } => "downloading",
        Phase::Installing { .. } => "installing",
        Phase::Failed { .. } => "failed",
    }
}

pub fn title(phase: &Phase) -> String {
    match phase {
        Phase::Idle => "Check for Updates".to_owned(),
        Phase::Checking => "Checking for updates...".to_owned(),
        Phase::UpToDate { .. } => "You're up to date".to_owned(),
        Phase::Available(available) => format!("Torchsnap {} is available", available.version),
        Phase::Unsupported {
            version,
            needs_macos,
        } => {
            format!("Torchsnap {version} needs macOS {needs_macos}")
        }
        Phase::Downloading { version, .. } => format!("Downloading Torchsnap {version}"),
        Phase::Installing { version } => format!("Installing Torchsnap {version}"),
        Phase::Failed { step, .. } => match step {
            FailedStep::Check => "The update check did not work",
            FailedStep::Download => "The download did not work",
            FailedStep::Verify => "The update could not be verified",
            FailedStep::Extract => "The update could not be unpacked",
            FailedStep::Install => "The update could not be installed",
            FailedStep::Relaunch => "The update is installed, but Torchsnap did not restart",
        }
        .to_owned(),
    }
}

/// Whether "Try Again" installs the offered update again. After any
/// other failure it starts a new check.
pub fn retry_runs_install(phase: &Phase) -> bool {
    matches!(phase, Phase::Failed { step, .. } if step.retries_install())
}

/// The line under the title, `None` when the title says it all.
pub fn subtitle(phase: &Phase) -> Option<String> {
    match phase {
        Phase::Idle => Some("Look for a newer version of Torchsnap.".to_owned()),
        Phase::UpToDate { installed } => {
            Some(format!("Torchsnap {installed} is the newest version."))
        }
        Phase::Available(available) => Some(format!("You have {}.", available.installed)),
        Phase::Unsupported { needs_macos, .. } => Some(format!(
            "This Mac cannot take the update. It needs macOS {needs_macos} or newer. \
             The version you have keeps working."
        )),
        Phase::Installing { .. } => {
            Some("Torchsnap restarts as soon as the update is in place.".to_owned())
        }
        Phase::Checking | Phase::Downloading { .. } | Phase::Failed { .. } => None,
    }
}

/// "Restarting also applies 2 pending gadget changes.", `None` for none.
/// A copy that cannot install shows its location problem instead, so
/// this hint is not shown for it.
pub fn gadget_hint(available: &Available) -> Option<String> {
    if available.location_problem.is_some() {
        return None;
    }
    match available.pending_gadget_changes {
        0 => None,
        1 => Some("Restarting also applies 1 pending gadget change.".to_owned()),
        count => Some(format!(
            "Restarting also applies {count} pending gadget changes."
        )),
    }
}

/// The share of the download that is done, `None` without a length.
pub fn download_fraction(downloaded: u64, total: Option<u64>) -> Option<f32> {
    let total = total.filter(|total| *total > 0)?;
    Some((downloaded as f64 / total as f64).clamp(0.0, 1.0) as f32)
}

/// "42%" with a length, "12.3 MB" without. Megabytes are 1,000,000 bytes.
pub fn download_progress(downloaded: u64, total: Option<u64>) -> String {
    match download_fraction(downloaded, total) {
        Some(fraction) => format!("{}%", (fraction * 100.0).floor()),
        None => format!("{:.1} MB", downloaded as f64 / 1_000_000.0),
    }
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
