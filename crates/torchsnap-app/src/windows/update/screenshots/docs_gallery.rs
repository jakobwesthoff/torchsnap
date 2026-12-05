// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Update window's pictures of the docs site: the window in a macOS
//! frame with the title bar the system draws for it, light and dark.
//!
//! The offer is the one the docs describe: a Torchsnap that has 0.17.0 and
//! is offered 0.18.0, with release notes written for the picture. They hold
//! no link, since a link in a picture would have to exist.

use torchsnap_updates::state::{Available, FailedStep, Phase};

use super::{release, update_image};
use crate::shell::spec::WindowId;
use crate::test_support::docs_window::{TrafficLights, with_title_bar, write_framed_samples};

fn docs_available() -> Phase {
    Phase::Available(Available {
        installed: "0.17.0".into(),
        version: "0.18.0".into(),
        releases: vec![release(
            "0.18.0",
            Some("2026-12-01"),
            "### Added\n\n- Clipboard history keeps entries for as many days as you choose.\n- \
             System Commands can lock the screen.\n\n### Fixed\n\n- A shortcut that another app \
             already uses is reported in Settings instead of failing silently.",
        )],
        pending_gadget_changes: 0,
        location_problem: None,
        download_url:
            "https://github.com/jakobwesthoff/torchsnap/releases/latest/download/Torchsnap.dmg"
                .into(),
    })
}

fn docs_failed() -> Phase {
    Phase::Failed {
        step: FailedStep::Download,
        error: torchsnap_core::error::SharedError::from(anyhow::anyhow!(
            "connection reset by peer (os error 54)"
        )),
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
        |appearance| {
            let window = update_image(appearance, docs_available(), phase());
            with_title_bar(&window, WindowId::Update.title(), appearance)
        },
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
