// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the install review says, as plain data.
//!
//! One function turns the request under review into the title, the
//! lines and the buttons; the modal only draws them. The permission
//! lines come from core's `group_permissions`, which words every grant
//! the way ADR 0021 binds it: a command rule's folder and variables as
//! written, "Any arguments" and "Any value" tags where the rule leaves a
//! value to the gadget.

use torchsnap_gadget_runtime::manifest::GadgetId;
use torchsnap_install::InstallRequestView;
use torchsnap_install::decision::VersionRelation;
use torchsnap_install::permission_groups::{
    ChangeSummary, PermissionGroup, Platform, change_summary, group_permissions,
};
use torchsnap_install::provenance::Provenance;
use torchsnap_install::queue::RequestStateView;
use torchsnap_install::review::{InstallReview, ReviewAction};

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
    pub id: GadgetId,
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
                .then(|| {
                    summary_text(&change_summary(
                        &review.permissions,
                        removed,
                        Platform::current(),
                    ))
                })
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
#[path = "review_tests.rs"]
mod tests;
