// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_base::error::SharedError;
use torchsnap_updates::location::LocationProblem;
use torchsnap_updates::state::Available;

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
        download_url: step
            .retries_install()
            .then(|| "https://example.invalid/Torchsnap.dmg".into()),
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
        [
            "Skip This Version",
            "Later",
            "Download in Browser",
            "Install and Restart"
        ]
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
    assert_eq!(
        labels(&phase),
        ["Skip This Version", "Later", "Download in Browser"]
    );
    assert_eq!(primary(&phase), Some(Choice::Download));
}

#[test]
fn a_failed_install_step_offers_the_download_beside_the_retry() {
    for step in [
        FailedStep::Download,
        FailedStep::Verify,
        FailedStep::Extract,
        FailedStep::Install,
    ] {
        let phase = failed(step, "x");
        assert_eq!(
            labels(&phase),
            ["Close", "Download in Browser", "Try Again"],
            "{step:?}"
        );
        assert_eq!(primary(&phase), Some(Choice::Retry), "{step:?}");
        assert_eq!(
            download_url(&phase),
            Some("https://example.invalid/Torchsnap.dmg")
        );
    }
}

#[test]
fn a_failed_check_or_restart_offers_no_download() {
    for step in [FailedStep::Check, FailedStep::Relaunch] {
        let phase = failed(step, "x");
        assert_eq!(labels(&phase), ["Close", "Try Again"], "{step:?}");
        assert_eq!(download_url(&phase), None, "{step:?}");
    }
}

#[test]
fn skip_and_later_stand_left_and_the_rest_right() {
    let left: Vec<_> = choices(&Phase::Available(available(None, 0)))
        .into_iter()
        .filter(|choice| choice.stands_left())
        .collect();
    assert_eq!(left, [Choice::SkipVersion, Choice::Later]);
    for phase in [Phase::Idle, failed(FailedStep::Download, "x")] {
        assert!(
            choices(&phase)
                .into_iter()
                .all(|choice| !choice.stands_left())
        );
    }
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
