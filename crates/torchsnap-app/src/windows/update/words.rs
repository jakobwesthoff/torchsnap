// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the update window says and which buttons it offers for each
//! phase. Pure functions of the `Phase`, so the render code and the
//! snapshot read the same words.

use torchsnap_core::updates::state::{Available, FailedStep, Phase};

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
    /// Opens the download page for a copy that cannot update itself.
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
            Self::Download => "Download",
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
}

/// The buttons of `phase` from left to right.
pub fn choices(phase: &Phase) -> Vec<Choice> {
    match phase {
        Phase::Idle => vec![Choice::Close, Choice::CheckNow],
        Phase::Checking => vec![Choice::Close],
        Phase::UpToDate { .. } | Phase::Unsupported { .. } => vec![Choice::Ok],
        Phase::Failed { .. } => vec![Choice::Close, Choice::Retry],
        Phase::Available(available) => vec![
            Choice::SkipVersion,
            Choice::Later,
            if available.location_problem.is_some() {
                Choice::Download
            } else {
                Choice::Install
            },
        ],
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
        Phase::UpToDate { .. } => "upToDate",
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
mod tests {
    use torchsnap_core::error::SharedError;
    use torchsnap_core::updates::location::LocationProblem;
    use torchsnap_core::updates::state::Available;

    use super::*;

    fn available(problem: Option<LocationProblem>, gadgets: usize) -> Available {
        Available {
            installed: "0.16.0".into(),
            version: "0.17.0".into(),
            releases: vec![],
            pending_gadget_changes: gadgets,
            location_problem: problem,
            download_url: "https://example.invalid/Torchsnap.dmg".into(),
        }
    }

    fn failed(step: FailedStep, message: &str) -> Phase {
        Phase::Failed {
            step,
            error: SharedError::from(anyhow::anyhow!("{message}")),
        }
    }

    #[test]
    fn a_failure_names_its_step_in_the_title() {
        let cases = [
            (FailedStep::Check, "The update check did not work"),
            (FailedStep::Download, "The download did not work"),
            (FailedStep::Verify, "The update could not be verified"),
            (FailedStep::Extract, "The update could not be unpacked"),
            (FailedStep::Install, "The update could not be installed"),
            (
                FailedStep::Relaunch,
                "The update is installed, but Torchsnap did not restart",
            ),
        ];
        for (step, expected) in cases {
            assert_eq!(title(&failed(step, "x")), expected);
        }
    }

    #[test]
    fn try_again_runs_the_install_again_after_an_install_step_only() {
        for step in [
            FailedStep::Download,
            FailedStep::Verify,
            FailedStep::Extract,
            FailedStep::Install,
        ] {
            assert!(retry_runs_install(&failed(step, "x")), "{step:?}");
        }
        assert!(!retry_runs_install(&failed(FailedStep::Check, "x")));
        assert!(!retry_runs_install(&failed(FailedStep::Relaunch, "x")));
        assert!(!retry_runs_install(&Phase::Idle));
    }

    fn labels(phase: &Phase) -> Vec<&'static str> {
        choices(phase).into_iter().map(Choice::label).collect()
    }

    #[test]
    fn every_phase_offers_the_buttons_of_the_old_window() {
        assert_eq!(labels(&Phase::Idle), ["Close", "Check Now"]);
        assert_eq!(labels(&Phase::Checking), ["Close"]);
        assert_eq!(
            labels(&Phase::UpToDate {
                installed: "1".into()
            }),
            ["OK"]
        );
        assert_eq!(
            labels(&failed(FailedStep::Check, "no")),
            ["Close", "Try Again"]
        );
        assert_eq!(
            labels(&Phase::Available(available(None, 0))),
            ["Skip This Version", "Later", "Install and Restart"]
        );
        assert_eq!(
            labels(&Phase::Unsupported {
                version: "1".into(),
                needs_macos: "14.0".into()
            }),
            ["OK"]
        );
    }

    #[test]
    fn a_copy_that_cannot_update_offers_the_download() {
        let phase = Phase::Available(available(Some(LocationProblem::Translocated), 0));
        assert_eq!(labels(&phase), ["Skip This Version", "Later", "Download"]);
    }

    #[test]
    fn a_running_download_or_install_has_no_buttons() {
        let downloading = Phase::Downloading {
            version: "0.17.0".into(),
            downloaded: 1,
            total: None,
        };
        assert!(choices(&downloading).is_empty());
        assert!(
            choices(&Phase::Installing {
                version: "0.17.0".into()
            })
            .is_empty()
        );
    }

    #[test]
    fn return_presses_the_last_button_and_never_while_work_runs() {
        assert_eq!(primary(&Phase::Idle), Some(Choice::CheckNow));
        assert_eq!(
            primary(&Phase::Available(available(None, 0))),
            Some(Choice::Install)
        );
        assert_eq!(
            primary(&Phase::UpToDate {
                installed: "1".into()
            }),
            Some(Choice::Ok)
        );
        assert_eq!(primary(&Phase::Checking), None);
        assert_eq!(
            primary(&Phase::Installing {
                version: "1".into()
            }),
            None
        );
    }

    #[test]
    fn the_gadget_hint_counts_and_yields_to_a_location_problem() {
        assert_eq!(gadget_hint(&available(None, 0)), None);
        assert_eq!(
            gadget_hint(&available(None, 1)).as_deref(),
            Some("Restarting also applies 1 pending gadget change.")
        );
        assert_eq!(
            gadget_hint(&available(None, 3)).as_deref(),
            Some("Restarting also applies 3 pending gadget changes.")
        );
        assert_eq!(
            gadget_hint(&available(Some(LocationProblem::DiskImage), 3)),
            None
        );
    }

    #[test]
    fn progress_is_a_percent_with_a_length_and_megabytes_without() {
        assert_eq!(download_progress(420, Some(1000)), "42%");
        assert_eq!(download_progress(999, Some(1000)), "99%");
        assert_eq!(download_progress(12_300_000, None), "12.3 MB");
        assert_eq!(download_fraction(5, Some(0)), None);
        assert_eq!(download_fraction(2000, Some(1000)), Some(1.0));
    }

    #[test]
    fn an_unsupported_mac_hears_the_macos_it_needs() {
        let phase = Phase::Unsupported {
            version: "0.17.0".into(),
            needs_macos: "14.0".into(),
        };
        assert_eq!(title(&phase), "Torchsnap 0.17.0 needs macOS 14.0");
        assert!(subtitle(&phase).expect("a subtitle").contains("macOS 14.0"));
    }

    #[test]
    fn state_names_are_distinct() {
        let phases = [
            Phase::Idle,
            Phase::Checking,
            Phase::UpToDate {
                installed: "1".into(),
            },
            Phase::Available(available(None, 0)),
            Phase::Unsupported {
                version: "1".into(),
                needs_macos: "14.0".into(),
            },
            Phase::Downloading {
                version: "1".into(),
                downloaded: 0,
                total: None,
            },
            Phase::Installing {
                version: "1".into(),
            },
            failed(FailedStep::Check, "x"),
        ];
        let mut names: Vec<_> = phases.iter().map(state_name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), phases.len());
    }
}
