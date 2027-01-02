// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Update window's pictures of the docs site: the window in a macOS
//! frame with the title bar the system draws for it, light and dark.
//!
//! The pictures show a Torchsnap that has 0.17.0 and is offered 0.18.0,
//! with release notes written for the picture. They name no feature and hold
//! no link, since a link in a picture would have to exist.

use torchsnap_updates::state::{Available, FailedStep, Phase};

use super::{release, update_image};
use crate::test_support::docs_window::{TrafficLights, write_framed_samples};

const DOCS_DOWNLOAD_URL: &str =
    "https://github.com/jakobwesthoff/torchsnap/releases/download/v0.18.0/Torchsnap.dmg";

fn docs_available() -> Phase {
    Phase::Available(Available {
        installed: "0.17.0".into(),
        version: "0.18.0".into(),
        releases: vec![release(
            "0.18.0",
            Some("2026-12-01"),
            "### Added\n\n- Faster startup.\n\n### Fixed\n\n- Fixes for the launcher's keyboard \
             navigation.",
        )],
        pending_gadget_changes: 0,
        location_problem: None,
        download_url: DOCS_DOWNLOAD_URL.into(),
    })
}

fn docs_failed() -> Phase {
    Phase::Failed {
        step: FailedStep::Download,
        error: torchsnap_base::error::SharedError::from(anyhow::anyhow!(
            "connection reset by peer (os error 54)"
        )),
        download_url: Some(DOCS_DOWNLOAD_URL.into()),
    }
}

/// Writes the docs site's picture `name`: the window as it moves from the
/// offer to `phase`.
fn write_site(name: &str, phase: fn() -> Phase) {
    write_framed_samples(
        &crate::test_support::screenshots::site_dir(
            &crate::test_support::screenshots::docs_gallery_dir(),
        ),
        name,
        TrafficLights::standard(),
        |appearance| update_image(appearance, docs_available(), phase()),
    );
}

#[test]
#[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
fn docs_gallery_site_update_available() {
    write_site("update-available", docs_available);
}

#[test]
#[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
fn docs_gallery_site_update_failed() {
    write_site("update-failed", docs_failed);
}

#[cfg(test)]
#[path = "docs_gallery_tests.rs"]
mod tests;
