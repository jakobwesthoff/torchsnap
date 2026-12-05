// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What every window's screenshot tests share: where the references live
//! and the check of a window in both appearances.

use std::path::{Path, PathBuf};

use gpui::WindowAppearance;
use image::RgbaImage;
use torchsnap_ui::test_support::screenshot::{Tolerance, assert_both_appearances};

/// The directory of this crate's reference PNGs.
pub fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

/// Compares the window `image` draws, pixel-exact, with the references
/// `<name>-light` and `<name>-dark`.
pub fn check_both(name: &str, image: impl Fn(WindowAppearance) -> RgbaImage) {
    assert_both_appearances(&references(), name, Tolerance::EXACT, image);
}
