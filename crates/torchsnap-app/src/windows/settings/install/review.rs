// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the install review says, as plain data.
//!
//! One function turns the request under review into the title, the
//! lines and the buttons; the modal only draws them. The permission
//! lines come from core's `group_permissions`, which words every grant
//! the way ADR 0066 binds it: a command rule's folder and variables as
//! written, "Any arguments" and "Any value" tags where the rule leaves a
//! value to the gadget.

use torchsnap_core::gadget_install::InstallRequestView;
use torchsnap_core::gadget_install::decision::VersionRelation;
use torchsnap_core::gadget_install::permission_groups::{
    ChangeSummary, PermissionGroup, Platform, change_summary, group_permissions,
};
use torchsnap_core::gadget_install::provenance::Provenance;
use torchsnap_core::gadget_install::queue::RequestStateView;
use torchsnap_core::gadget_install::review::{InstallReview, ReviewAction};

/// The review of one request, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewView {
    pub title: String,
    pub body: Body,
    /// The label of the button that installs, or `None` when nothing
    /// can be installed.
    pub primary: Option<&'static str>,
    /// The label of the button that leaves the review.
    pub cancel: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// The archive is being copied and read.
    Reading {
        file_name: String,
    },
    /// The archive cannot be installed, for a reason core reports.
    Failed {
        file_name: String,
        message: String,
    },
    /// A gadget core refuses to install, with the sentence for the
    /// person and the technical error behind it.
    Rejected {
        identity: Identity,
        reason: String,
        detail: Option<String>,
    },
    Reviewed(Reviewed),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name_and_version: String,
    pub id: String,
    pub description: Option<String>,
    pub source_path: String,
    pub provenance: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reviewed {
    pub identity: Identity,
    /// What replacing does to the installed version.
    pub notice: Option<Notice>,
    /// What a replacing version adds and drops, when it does either.
    pub summary: Option<String>,
    pub groups: Vec<PermissionGroup>,
    /// Added and removed entries carry markers on a replace only.
    pub show_changes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    /// A downgrade is a warning, the other replaces are information.
    pub warning: bool,
}

/// The review of `request`: the copy of the file, the refusal or the
/// install the person confirms.
pub fn describe(request: &InstallRequestView) -> ReviewView {
    let file_name = file_name(&request.source_path);
    match &request.state {
        RequestStateView::Staging => ReviewView {
            title: "Reading gadget".to_owned(),
            body: Body::Reading { file_name },
            primary: None,
            cancel: "Cancel",
        },
        RequestStateView::Failed { message } => ReviewView {
            title: "This file can't be installed".to_owned(),
            body: Body::Failed {
                file_name,
                message: message.clone(),
            },
            primary: None,
            cancel: "Dismiss",
        },
        RequestStateView::Ready { review } => describe_review(review),
    }
}

fn describe_review(review: &InstallReview) -> ReviewView {
    let name = &review.gadget.name;
    let identity = identity(review);
    match &review.action {
        ReviewAction::Reject { reason, detail } => ReviewView {
            title: format!("{name} can't be installed"),
            body: Body::Rejected {
                identity,
                reason: reason.clone(),
                detail: detail.clone(),
            },
            primary: None,
            cancel: "Dismiss",
        },
        action => {
            let replace = matches!(action, ReviewAction::Replace { .. });
            let removed: &[_] = if replace {
                &review.removed_permissions
            } else {
                &[]
            };
            let summary = replace
                .then(|| summary_text(&change_summary(&review.permissions, removed)))
                .flatten();
            ReviewView {
                title: if replace {
                    format!("Replace {name}?")
                } else {
                    format!("Install {name}?")
                },
                body: Body::Reviewed(Reviewed {
                    identity,
                    notice: notice(review),
                    summary,
                    groups: group_permissions(&review.permissions, removed, Platform::current()),
                    show_changes: replace,
                }),
                primary: Some(if replace { "Replace" } else { "Install" }),
                cancel: "Cancel",
            }
        }
    }
}

fn identity(review: &InstallReview) -> Identity {
    let gadget = &review.gadget;
    Identity {
        name_and_version: format!("{} {}", gadget.name, gadget.version),
        id: gadget.id.clone(),
        description: (!gadget.description.is_empty()).then(|| gadget.description.clone()),
        source_path: review.source_path.clone(),
        provenance: review.provenance.as_ref().and_then(provenance_text),
    }
}

fn notice(review: &InstallReview) -> Option<Notice> {
    let ReviewAction::Replace {
        previous_version,
        relation,
    } = &review.action
    else {
        return None;
    };
    let version = &review.gadget.version;
    let (text, warning) = match relation {
        VersionRelation::Downgrade => (
            format!(
                "This is an older version than the installed {previous_version}. Its data and \
                 settings are kept, but may have been changed by the newer version."
            ),
            true,
        ),
        VersionRelation::Upgrade => (
            format!(
                "Updates version {previous_version} to {version}. Its data and settings are kept."
            ),
            false,
        ),
        VersionRelation::Same => (
            format!("Reinstalls version {version}. Its data and settings are kept."),
            false,
        ),
        VersionRelation::Unknown => (
            format!(
                "Replaces version {previous_version} with {version}. Its data and settings are kept."
            ),
            false,
        ),
    };
    Some(Notice { text, warning })
}

fn summary_text(summary: &ChangeSummary) -> Option<String> {
    let parts: Vec<String> = [("Adds", &summary.adds), ("Drops", &summary.drops)]
        .into_iter()
        .filter(|(_, entries)| !entries.is_empty())
        .map(|(label, entries)| format!("{label}: {}", entries.join(", ")))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Where the file came from, as far as macOS recorded it.
fn provenance_text(provenance: &Provenance) -> Option<String> {
    let url = provenance
        .download_url
        .as_deref()
        .or(provenance.referrer_url.as_deref());
    let host = url.and_then(host_of);
    match (host, provenance.downloaded_by.as_deref()) {
        (Some(host), Some(app)) => Some(format!("Downloaded from {host} with {app}")),
        (Some(host), None) => Some(format!("Downloaded from {host}")),
        (None, Some(app)) => Some(format!("Downloaded with {app}")),
        (None, None) => None,
    }
}

/// The host and port of an `http` or `https` URL. The review shows
/// where a download came from, so a text that is not such a URL says
/// nothing.
fn host_of(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_owned())
}

fn file_name(source_path: &str) -> String {
    source_path
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(source_path)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use torchsnap_core::gadget_install::decision::InstallDecision;
    use torchsnap_core::gadget_install::permission_groups::GroupId;
    use torchsnap_core::gadget_install::review::build_review;
    use torchsnap_core::wasm::manifest::Manifest;

    use super::*;
    use crate::test_support::install::request;

    fn manifest(version: &str, extra: &str) -> Manifest {
        Manifest::parse(&format!(
            r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "{version}"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            {extra}
            "#
        ))
        .expect("the test manifest parses")
    }

    fn ready(
        incoming: &Manifest,
        provenance: Option<Provenance>,
        decision: &InstallDecision,
    ) -> InstallRequestView {
        let mut view = request("r1");
        view.state = RequestStateView::Ready {
            review: Box::new(build_review(
                incoming,
                Path::new("/Users/jane/Downloads/weather.torchsnap"),
                provenance,
                decision,
            )),
        };
        view
    }

    fn replace(previous: &str, relation: VersionRelation) -> InstallDecision {
        InstallDecision::Replace {
            previous: Box::new(manifest(previous, "")),
            relation,
        }
    }

    fn reviewed(view: &ReviewView) -> &Reviewed {
        match &view.body {
            Body::Reviewed(reviewed) => reviewed,
            other => panic!("expected a review, got {other:?}"),
        }
    }

    #[test]
    fn a_request_still_staging_names_its_file_and_offers_cancel() {
        let view = describe(&request("r1"));
        assert_eq!(view.title, "Reading gadget");
        assert_eq!(
            view.body,
            Body::Reading {
                file_name: "r1.torchsnap".to_owned()
            }
        );
        assert_eq!(view.primary, None);
        assert_eq!(view.cancel, "Cancel");
    }

    #[test]
    fn a_failed_request_gives_the_reason_and_only_dismiss() {
        let mut failed = request("r1");
        failed.state = RequestStateView::Failed {
            message: "not a zip archive".to_owned(),
        };
        let view = describe(&failed);
        assert_eq!(view.title, "This file can't be installed");
        assert_eq!(
            view.body,
            Body::Failed {
                file_name: "r1.torchsnap".to_owned(),
                message: "not a zip archive".to_owned()
            }
        );
        assert_eq!((view.primary, view.cancel), (None, "Dismiss"));
    }

    #[test]
    fn a_fresh_gadget_is_offered_for_install() {
        let view = describe(&ready(
            &manifest("1.0.0", ""),
            None,
            &InstallDecision::Fresh,
        ));
        assert_eq!(view.title, "Install Weather?");
        assert_eq!((view.primary, view.cancel), (Some("Install"), "Cancel"));
        let body = reviewed(&view);
        assert_eq!(body.identity.name_and_version, "Weather 1.0.0");
        assert_eq!(body.identity.id, "weather");
        assert_eq!(body.identity.description.as_deref(), Some("Forecasts"));
        assert_eq!(
            body.identity.source_path,
            "/Users/jane/Downloads/weather.torchsnap"
        );
        assert_eq!(body.notice, None);
        assert!(!body.show_changes);
    }

    #[test]
    fn a_rejected_gadget_gives_the_reason_and_the_detail_and_only_dismiss() {
        let decision = InstallDecision::Reject {
            reason: "weather is built in".to_owned(),
            detail: Some("id clash".to_owned()),
        };
        let view = describe(&ready(&manifest("1.0.0", ""), None, &decision));
        assert_eq!(view.title, "Weather can't be installed");
        assert_eq!((view.primary, view.cancel), (None, "Dismiss"));
        let Body::Rejected { reason, detail, .. } = &view.body else {
            panic!("expected a rejection");
        };
        assert_eq!(reason, "weather is built in");
        assert_eq!(detail.as_deref(), Some("id clash"));
    }

    #[test]
    fn each_replace_says_what_happens_to_the_installed_version() {
        let say = |previous: &str, incoming: &str, relation| {
            let view = describe(&ready(
                &manifest(incoming, ""),
                None,
                &replace(previous, relation),
            ));
            assert_eq!(view.title, "Replace Weather?");
            assert_eq!(view.primary, Some("Replace"));
            reviewed(&view).notice.clone().expect("a notice")
        };
        let upgrade = say("1.0.0", "2.0.0", VersionRelation::Upgrade);
        assert_eq!(
            upgrade.text,
            "Updates version 1.0.0 to 2.0.0. Its data and settings are kept."
        );
        assert!(!upgrade.warning);
        let same = say("1.0.0", "1.0.0", VersionRelation::Same);
        assert_eq!(
            same.text,
            "Reinstalls version 1.0.0. Its data and settings are kept."
        );
        let unknown = say("nightly", "2.0.0", VersionRelation::Unknown);
        assert_eq!(
            unknown.text,
            "Replaces version nightly with 2.0.0. Its data and settings are kept."
        );
        assert!(!unknown.warning);
    }

    #[test]
    fn a_downgrade_is_a_warning_that_names_the_installed_version() {
        let view = describe(&ready(
            &manifest("1.0.0", ""),
            None,
            &replace("2.0.0", VersionRelation::Downgrade),
        ));
        let notice = reviewed(&view).notice.clone().expect("a notice");
        assert!(notice.warning);
        assert_eq!(
            notice.text,
            "This is an older version than the installed 2.0.0. Its data and settings are kept, \
             but may have been changed by the newer version."
        );
    }

    #[test]
    fn a_replace_that_asks_for_more_and_less_summarises_both_and_marks_the_changes() {
        let previous = manifest("1.0.0", "[permissions]\nclipboard = true");
        let incoming = manifest("2.0.0", "[permissions]\nsettings = true");
        let decision = InstallDecision::Replace {
            previous: Box::new(previous),
            relation: VersionRelation::Upgrade,
        };
        let view = describe(&ready(&incoming, None, &decision));
        let body = reviewed(&view);
        let summary = body.summary.as_deref().expect("a summary");
        assert!(summary.starts_with("Adds: "), "{summary}");
        assert!(summary.contains(" · Drops: "), "{summary}");
        assert!(body.show_changes);
    }

    #[test]
    fn a_fresh_install_has_no_summary_and_no_removed_entries() {
        let view = describe(&ready(
            &manifest("1.0.0", "[permissions]\nclipboard = true"),
            None,
            &InstallDecision::Fresh,
        ));
        let body = reviewed(&view);
        assert_eq!(body.summary, None);
        let entries: usize = body.groups.iter().map(|group| group.entries.len()).sum();
        assert_eq!(entries, 1);
    }

    #[test]
    fn a_command_rule_is_shown_with_its_folder_variables_and_open_values_as_written() {
        let extra = r#"
            [[permissions.command]]
            binary = "git"
            cwd = "${home}/projects"
            argv = [{ kind = "literal", value = "log" }, { kind = "any-string" }]

            [permissions.command.env]
            GIT_AUTHOR_NAME = { kind = "any-string" }
        "#;
        let view = describe(&ready(
            &manifest("1.0.0", extra),
            None,
            &InstallDecision::Fresh,
        ));
        let programs = &reviewed(&view).groups[0];
        assert_eq!(programs.id, GroupId::Programs);
        assert!(programs.broad);
        assert_eq!(
            programs.note,
            Some("Each program runs outside the gadget's sandbox, with your rights.")
        );
        let entry = &programs.entries[0];
        assert_eq!(entry.text, "git");
        assert_eq!(entry.detail.as_deref(), Some("with \"log\", any text"));
        assert_eq!(entry.tags.len(), 1);
        assert_eq!(entry.tags[0].label, "Any arguments");
        assert_eq!(entry.lines[0].text, "in ~/projects or a folder inside it");
        assert_eq!(entry.lines[1].text, "sets GIT_AUTHOR_NAME to any text");
        assert_eq!(entry.lines[1].tags[0].label, "Any value");
    }

    #[test]
    fn where_the_file_came_from_names_the_host_and_the_app() {
        let provenance = |url: Option<&str>, by: Option<&str>| {
            let view = describe(&ready(
                &manifest("1.0.0", ""),
                Some(Provenance {
                    download_url: url.map(str::to_owned),
                    referrer_url: None,
                    downloaded_by: by.map(str::to_owned),
                }),
                &InstallDecision::Fresh,
            ));
            reviewed(&view).identity.provenance.clone()
        };
        assert_eq!(
            provenance(
                Some("https://example.com/a/weather.torchsnap"),
                Some("Safari")
            )
            .as_deref(),
            Some("Downloaded from example.com with Safari")
        );
        assert_eq!(
            provenance(Some("https://example.com/a"), None).as_deref(),
            Some("Downloaded from example.com")
        );
        assert_eq!(
            provenance(None, Some("Safari")).as_deref(),
            Some("Downloaded with Safari")
        );
        assert_eq!(provenance(Some("not a url"), None), None);
    }

    #[test]
    fn a_gadget_without_a_description_has_none_in_its_identity() {
        let mut bare = manifest("1.0.0", "");
        bare.gadget.description.clear();
        let view = describe(&ready(&bare, None, &InstallDecision::Fresh));
        assert_eq!(reviewed(&view).identity.description, None);
    }

    #[test]
    fn grants_for_paths_of_another_system_are_set_aside_in_their_group() {
        let extra = r#"
            [permissions.filesystem]
            read = ["${home}/notes/**", "C:\\Users\\jane\\notes\\**"]
        "#;
        let view = describe(&ready(
            &manifest("1.0.0", extra),
            None,
            &InstallDecision::Fresh,
        ));
        let files = reviewed(&view)
            .groups
            .iter()
            .find(|group| group.id == GroupId::Files)
            .expect("a files group");
        assert_eq!(files.entries.len(), 1, "the macOS path is listed");
        assert_eq!(
            files.other_systems.len(),
            1,
            "the Windows path is set aside"
        );
    }
}
