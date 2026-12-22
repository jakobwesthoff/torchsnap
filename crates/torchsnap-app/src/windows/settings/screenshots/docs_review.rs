// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The install review of the docs site's pictures: ZeroTier, from the
//! repository's own manifest, once as a fresh install and once as the
//! replacement of the installed 0.2.0 by an invented 0.3.0. The new version
//! reads one more file, ZeroTier's `local.conf`, which the review marks as
//! new. The file lies under the config folder, which every system has, so
//! the mark shows on the system that renders the picture.

use std::path::Path;

use torchsnap_gadget_runtime::manifest::Manifest;
use torchsnap_install::InstallRequestView;
use torchsnap_install::decision::{InstallDecision, VersionRelation};
use torchsnap_install::queue::RequestStateView;
use torchsnap_install::review::{InstallReview, build_review};

use crate::test_support::install::request;
use crate::test_support::repository_gadgets::manifest_of;

/// Where the gadget file lies: the Downloads folder of a neutral user.
const FILE: &str = "/Users/example/Downloads/app-torchsnap-zerotier.torchsnap";

/// The file the invented 0.3.0 reads in addition to the manifest's.
const ADDED_FILE: &str = "${xdg-config}/ZeroTier/One/local.conf";

/// `source` with the one occurrence of `old` replaced by `new`. An edit
/// that finds nothing to replace fails, so a manifest that changed its
/// layout cannot leave the picture showing the manifest as it was.
fn replace_once(source: &str, old: &str, new: &str) -> String {
    assert_eq!(
        source.matches(old).count(),
        1,
        "the manifest holds `{old}` exactly once"
    );
    source.replacen(old, new, 1)
}

fn ready(review: InstallReview) -> InstallRequestView {
    let mut view = request("app-torchsnap-zerotier");
    view.state = RequestStateView::Ready {
        review: Box::new(review),
    };
    view
}

/// The review of a gadget that is not installed yet.
pub(super) fn fresh_install() -> InstallRequestView {
    ready(build_review(
        &manifest_of("app-torchsnap-zerotier"),
        Path::new(FILE),
        None,
        &InstallDecision::Fresh,
    ))
}

/// The review of version 0.3.0, which replaces the installed manifest's
/// version.
pub(super) fn replacing_install() -> InstallRequestView {
    let installed = manifest_of("app-torchsnap-zerotier");
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../gadgets/app-torchsnap-zerotier/manifest.toml"),
    )
    .expect("the manifest reads");
    let source = replace_once(
        &source,
        &format!("version = \"{}\"", installed.gadget.version),
        "version = \"0.3.0\"",
    );
    let source = replace_once(
        &source,
        "    \"${xdg-config}/ZeroTier/saved_networks.json\",\n]",
        &format!("    \"${{xdg-config}}/ZeroTier/saved_networks.json\",\n    \"{ADDED_FILE}\",\n]"),
    );
    let incoming = Manifest::parse(&source).expect("the edited manifest parses");
    ready(build_review(
        &incoming,
        Path::new(FILE),
        None,
        &InstallDecision::Replace {
            previous: Box::new(installed),
            relation: VersionRelation::Upgrade,
        },
    ))
}

#[cfg(test)]
#[path = "docs_review_tests.rs"]
mod tests;
