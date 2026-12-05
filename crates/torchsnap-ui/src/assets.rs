// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fonts and Heroicons, embedded in the binary.
//!
//! The Inter faces ship as two static instances in `assets/fonts/`, made
//! from `assets/fonts/Inter-Variable.woff2` next to them (Inter 4.001,
//! SIL Open Font License 1.1, `assets/fonts/LICENSE.txt`,
//! https://github.com/rsms/inter) with
//! fontTools 4.68's instancer at `wght` 400 and 600, name IDs 16/17 set to
//! `Inter` and the style. GPUI cannot load woff2. The windows use no other
//! weight.
//!
//! The Heroicons are SVGs from Heroicons v2.2.0 (MIT,
//! `assets/heroicons/LICENSE`), converted from
//! `@heroicons/react/24/outline`. `build.rs` lists them into a sorted
//! table, served to `svg()` through [`HeroIconAssets`]. Gadget manifests
//! name icons freely, so a name is looked up in that table and never
//! joined onto a directory.

use std::borrow::Cow;

use gpui::{App, AssetSource, SharedString};

include!(concat!(env!("OUT_DIR"), "/heroicons.rs"));

/// The text font of every window.
pub const FONT_FAMILY: &str = "Inter";

/// Key caps use `font-mono`, which is SF Mono in WebKit; Menlo is the
/// monospace face AppKit exposes by name.
pub const MONO_FONT_FAMILY: &str = "Menlo";

/// Inter Regular and Inter SemiBold.
static FONT_FACES: [&[u8]; 2] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
];

/// Registers the fonts, the start step of this module. Without them the
/// system font stands in.
pub fn init(cx: &mut App) {
    if let Err(error) = load_fonts(cx) {
        log::warn!("{error}; the system font stands in");
    }
}

/// Registers the embedded Inter faces.
pub fn load_fonts(cx: &App) -> Result<(), String> {
    cx.text_system()
        .add_fonts(FONT_FACES.iter().map(|face| Cow::Borrowed(*face)).collect())
        .map_err(|error| format!("register fonts: {error}"))
}

/// Serves `heroicons/<name>.svg` from the embedded table.
#[derive(Debug, Clone, Copy, Default)]
pub struct HeroIconAssets;

impl HeroIconAssets {
    pub fn new() -> Self {
        Self
    }

    /// The names of the embedded icons, sorted.
    pub fn names() -> impl ExactSizeIterator<Item = &'static str> {
        HEROICONS.iter().map(|(name, _)| *name)
    }

    fn icon(name: &str) -> Option<&'static [u8]> {
        HEROICONS
            .binary_search_by(|(candidate, _)| (*candidate).cmp(name))
            .ok()
            .map(|index| HEROICONS[index].1)
    }
}

impl AssetSource for HeroIconAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let name = path
            .strip_prefix("heroicons/")
            .and_then(|file| file.strip_suffix(".svg"));
        Ok(name.and_then(Self::icon).map(Cow::Borrowed))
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
pub fn hero_icon_path(_assets: &HeroIconAssets, name: &str) -> SharedString {
    if HeroIconAssets::icon(name).is_some() {
        format!("heroicons/{name}.svg").into()
    } else {
        FALLBACK_ICON_PATH.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_icons_fall_back_to_command_line() {
        let assets = HeroIconAssets::new();
        assert_eq!(hero_icon_path(&assets, "power"), "heroicons/power.svg");
        assert_eq!(
            hero_icon_path(&assets, "no-such-icon"),
            "heroicons/command-line.svg"
        );
    }

    #[test]
    fn the_icons_come_from_the_binary_and_paths_cannot_leave_the_set() {
        let assets = HeroIconAssets::new();
        let svg = assets
            .load("heroicons/power.svg")
            .expect("no io error")
            .expect("power is embedded");
        assert!(svg.starts_with(b"<svg"), "an SVG document");
        for path in [
            "heroicons/../../Cargo.toml",
            "heroicons/nope.svg",
            "power.svg",
        ] {
            assert!(assets.load(path).expect("no io error").is_none(), "{path}");
        }
    }

    #[test]
    fn the_fallback_icon_is_embedded() {
        let assets = HeroIconAssets::new();
        assert!(assets.load(FALLBACK_ICON_PATH).expect("no io").is_some());
    }

    #[test]
    fn every_embedded_icon_is_listed_once_in_order() {
        let names: Vec<_> = HeroIconAssets::names().collect();
        assert!(names.len() > 300, "the whole outline set is embedded");
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn the_fonts_are_embedded_faces_of_inter() {
        assert_eq!(FONT_FACES.len(), 2);
        for face in FONT_FACES {
            assert_eq!(&face[..4], &[0, 1, 0, 0], "a TrueType file");
        }
    }
}
