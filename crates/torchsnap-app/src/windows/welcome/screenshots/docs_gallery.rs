// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Welcome window's pictures of the docs site: the window in a macOS
//! frame, light and dark. The window has a transparent title bar and draws
//! its own title, so its frame is the one without a bar. Its close button
//! is disabled, since the window closes only through its last page.

use super::{Variant, welcome_image};
use crate::test_support::docs_window::{TrafficLights, write_framed_samples};

/// The forward presses that reach the last page of the window.
const LAST_PAGE: usize = 3;

/// The pictures: the site's name, the presses of the forward button and
/// what the scene has in its bundle. Only the last page shows a mascot,
/// which needs the pack.
const PAGES: [(&str, usize, Variant); 3] = [
    ("welcome-start", 0, Variant::Plain),
    ("welcome-startup-updates", 2, Variant::Plain),
    ("welcome-done", LAST_PAGE, Variant::WithMascot),
];

/// Writes the docs site's picture of the page after `forward` presses.
fn write_site(name: &str, forward: usize, variant: Variant) {
    write_framed_samples(
        &crate::test_support::screenshots::site_dir(
            &crate::test_support::screenshots::docs_gallery_dir(),
        ),
        name,
        TrafficLights::standard().with_close_disabled(),
        |appearance| welcome_image(appearance, forward, variant),
    );
}

#[test]
#[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
fn docs_gallery_site_welcome_pages() {
    for (name, forward, variant) in PAGES {
        write_site(name, forward, variant);
    }
}

#[cfg(test)]
#[path = "docs_gallery_tests.rs"]
mod tests;
