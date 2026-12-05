// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fonts and Heroicons, read from this crate's `assets/` directory.
//!
//! The Inter faces ship as two static instances in `assets/fonts/`, made
//! from the repository's `public/fonts/Inter-Variable.woff2` (Inter 4.001,
//! SIL Open Font License 1.1, https://github.com/rsms/inter) with
//! fontTools 4.68's instancer at `wght` 400 and 600, name IDs 16/17 set to
//! `Inter` and the style. GPUI cannot load woff2.
//!
//! The Heroicons are SVGs from Heroicons v2.2.0 (MIT,
//! `assets/heroicons/LICENSE`), converted from
//! `@heroicons/react/24/outline`, served to `svg()` through
//! [`HeroIconAssets`].
//!
//! TODO: embed both with `include_bytes!` so a release binary needs no
//! checkout (F2b).

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use gpui::{App, AssetSource, SharedString};

/// The text font of every window.
pub const FONT_FAMILY: &str = "Inter";

/// Key caps use `font-mono`, which is SF Mono in WebKit; Menlo is the
/// monospace face AppKit exposes by name.
pub const MONO_FONT_FAMILY: &str = "Menlo";

/// This crate's `assets/` directory in the checkout it was built from.
pub fn assets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets")
}

/// Registers the fonts, the start step of this module. Without them the
/// system font stands in.
pub fn init(cx: &mut App) {
    if let Err(error) = load_fonts(cx) {
        log::warn!("{error}; the system font stands in");
    }
}

/// Registers the Inter faces from `assets/fonts/`.
pub fn load_fonts(cx: &App) -> Result<(), String> {
    load_fonts_from(&assets_dir().join("fonts"), cx)
}

fn load_fonts_from(dir: &Path, cx: &App) -> Result<(), String> {
    let fonts = ["Inter-Regular.ttf", "Inter-SemiBold.ttf"]
        .iter()
        .map(|name| {
            std::fs::read(dir.join(name))
                .map(Cow::Owned)
                .map_err(|error| format!("read {name}: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    cx.text_system()
        .add_fonts(fonts)
        .map_err(|error| format!("register fonts: {error}"))
}

/// Serves `heroicons/<name>.svg` from an `assets/` directory.
pub struct HeroIconAssets {
    root: PathBuf,
}

impl HeroIconAssets {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

impl AssetSource for HeroIconAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        // Only plain relative paths: icon names come from gadgets.
        if path.split('/').any(|part| part == "..") {
            return Ok(None);
        }
        Ok(std::fs::read(self.root.join(path)).ok().map(Cow::Owned))
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// The icon of an entry without one, of an unknown hero icon name and of
/// an image that failed to load.
pub const FALLBACK_ICON_PATH: &str = "heroicons/command-line.svg";

/// The asset path of a hero icon, with the fallback for names the set
/// does not have.
pub fn hero_icon_path(assets: &HeroIconAssets, name: &str) -> SharedString {
    let path = format!("heroicons/{name}.svg");
    if assets.root.join(&path).exists() {
        path.into()
    } else {
        FALLBACK_ICON_PATH.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_icons_fall_back_to_command_line() {
        let assets = HeroIconAssets::new(assets_dir());
        assert_eq!(hero_icon_path(&assets, "power"), "heroicons/power.svg");
        assert_eq!(
            hero_icon_path(&assets, "no-such-icon"),
            "heroicons/command-line.svg"
        );
        assert!(
            assets
                .load("heroicons/../../Cargo.toml")
                .expect("no io error")
                .is_none()
        );
        assert!(
            assets
                .load("heroicons/power.svg")
                .expect("no io error")
                .is_some()
        );
    }
}
