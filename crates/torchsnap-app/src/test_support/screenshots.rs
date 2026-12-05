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

/// The environment variable that names the directory the docs gallery
/// writes its pictures to.
pub const DOCS_GALLERY_DIR_VARIABLE: &str = "TORCHSNAP_DOCS_GALLERY_DIR";

/// Where `just docs-gallery` leaves its pictures: the directory
/// [`DOCS_GALLERY_DIR_VARIABLE`] names, or `docs-gallery` next to the
/// workspace's other build output.
pub fn docs_gallery_dir() -> PathBuf {
    match std::env::var_os(DOCS_GALLERY_DIR_VARIABLE) {
        Some(directory) => PathBuf::from(directory),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/docs-gallery"),
    }
}

/// The folder of the gallery directory that holds the pictures under the
/// docs site's own file names, so that one copy of it fills the site's
/// `src/assets/screenshots/`.
pub fn site_dir(gallery: &Path) -> PathBuf {
    gallery.join("site")
}

/// Writes the pictures of the docs site's `name` into the gallery's
/// [`site_dir`], light and dark.
pub fn write_site(name: &str, image: impl Fn(WindowAppearance) -> RgbaImage) {
    write_both(&site_dir(&docs_gallery_dir()), name, image);
}

/// Renders the window `image` draws in both appearances and writes
/// `<name>-light.png` and `<name>-dark.png` into `directory`, which it
/// creates. The docs gallery compares nothing: the pictures are for the
/// docs site, so no reference exists and no pixel can fail.
pub fn write_both(directory: &Path, name: &str, image: impl Fn(WindowAppearance) -> RgbaImage) {
    std::fs::create_dir_all(directory).expect("the gallery directory can be created");
    for (appearance, suffix) in [
        (WindowAppearance::Light, "light"),
        (WindowAppearance::Dark, "dark"),
    ] {
        image(appearance)
            .save(directory.join(format!("{name}-{suffix}.png")))
            .expect("the PNG can be written");
    }
}

#[cfg(test)]
#[path = "screenshots_tests.rs"]
mod tests;
