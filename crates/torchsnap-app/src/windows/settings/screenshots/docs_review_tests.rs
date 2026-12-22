// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_install::review::{Change, ReviewAction};

use super::*;

fn review_of(view: InstallRequestView) -> InstallReview {
    match view.state {
        RequestStateView::Ready { review } => *review,
        other => panic!("the request is ready for review, not {other:?}"),
    }
}

fn added(review: &InstallReview) -> Vec<String> {
    review
        .permissions
        .iter()
        .filter(|item| item.change == Change::Added)
        .map(|item| format!("{:?}", item.permission))
        .collect()
}

#[test]
fn the_fresh_review_is_the_repository_s_zerotier_from_a_neutral_folder() {
    let review = review_of(fresh_install());

    assert_eq!(review.gadget.name, "ZeroTier");
    assert_eq!(
        review.gadget.version,
        manifest_of("app-torchsnap-zerotier").gadget.version,
        "the version is the manifest's"
    );
    assert_eq!(review.action, ReviewAction::Install);
    assert_eq!(
        review.source_path,
        "/Users/example/Downloads/app-torchsnap-zerotier.torchsnap"
    );
    assert!(!review.permissions.is_empty());
}

#[test]
fn the_fresh_review_asks_for_what_the_manifest_declares() {
    let permissions = format!("{:?}", review_of(fresh_install()).permissions);

    for expected in ["localhost:9993", "authtoken.secret", "Clipboard"] {
        assert!(
            permissions.contains(expected),
            "{expected} in {permissions}"
        );
    }
}

#[test]
fn the_replacing_review_upgrades_zerotier_from_the_manifest_s_version_to_0_3_0() {
    let review = review_of(replacing_install());

    assert_eq!(review.gadget.version, "0.3.0");
    assert_eq!(
        review.action,
        ReviewAction::Replace {
            previous_version: manifest_of("app-torchsnap-zerotier").gadget.version,
            relation: VersionRelation::Upgrade,
        }
    );
}

#[test]
fn the_replacing_review_marks_one_file_the_new_version_reads_as_new_and_removes_nothing() {
    let review = review_of(replacing_install());

    let added = added(&review);
    assert_eq!(added.len(), 1, "{added:?}");
    assert!(added[0].contains("local.conf"), "{}", added[0]);
    assert!(review.removed_permissions.is_empty());
}

#[test]
fn the_new_version_keeps_every_permission_of_the_installed_one() {
    let review = review_of(replacing_install());
    let kept = review
        .permissions
        .iter()
        .filter(|item| item.change == Change::Unchanged)
        .count();

    assert_eq!(
        kept,
        review_of(fresh_install()).permissions.len(),
        "the unchanged items are the fresh review's"
    );
}

#[test]
fn an_edit_that_does_not_apply_is_an_error_not_a_picture_of_the_old_manifest() {
    let result = std::panic::catch_unwind(|| replace_once("a = 1", "b", "c"));

    assert!(result.is_err());
}
