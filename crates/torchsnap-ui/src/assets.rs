// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fonts and Heroicons, embedded in the binary.
//!
//! The Inter faces ship as five static instances in `assets/fonts/`.
//! Regular, Medium and SemiBold are made from
//! `assets/fonts/Inter-Variable.woff2` next to them (Inter 4.001, SIL
//! Open Font License 1.1, `assets/fonts/LICENSE.txt`,
//! <https://github.com/rsms/inter>) with fontTools 4.68's instancer at
//! `wght` 400, 500 and 600, name IDs 16/17 set to `Inter` and the style.
//! Italic and SemiBold Italic are instances of `InterVariable-Italic.woff2`
//! from the Inter v4.1 release (also 4.001) at `wght` 400 and 600 and
//! `opsz` 14, with the name table reduced to `Inter` and the style. GPUI
//! cannot load woff2.
//!
//! The monospace faces are Geist Mono 1.9.0 (SIL Open Font License 1.1,
//! `assets/fonts/GeistMono-OFL.txt`, <https://github.com/vercel/geist-font>):
//! `GeistMono-Regular.ttf`, `GeistMono-SemiBold.ttf`,
//! `GeistMono-Italic.ttf` and `GeistMono-SemiBoldItalic.ttf` from the
//! `GeistMono/ttf/` folder of the v1.9.0 release, unmodified.
//!
//! The Heroicons are SVGs from Heroicons v2.2.0 (MIT,
//! `assets/heroicons/LICENSE`), converted from
//! `@heroicons/react/24/outline`. `build.rs` lists them into a sorted
//! table, served to `svg()` through [`HeroIconAssets`]. Gadget manifests
//! name icons freely, so a name is looked up in that table and never
//! joined onto a directory.

use std::borrow::Cow;

use anyhow::Context as _;
use gpui::{App, AssetSource, FontStyle, FontWeight, SharedString};

include!(concat!(env!("OUT_DIR"), "/heroicons.rs"));

/// The text font of every window.
pub const FONT_FAMILY: &str = "Inter";

/// The monospace font of key caps, code and the developer console: the
/// embedded Geist Mono faces of [`MONO_FONT_FACES`].
pub const MONO_FONT_FAMILY: &str = "Geist Mono";

/// One embedded font file and the weight and style GPUI selects it for.
pub struct FontFace {
    pub weight: FontWeight,
    pub style: FontStyle,
    bytes: &'static [u8],
}

/// The Inter faces of the app. GPUI synthesises neither italics nor
/// weights, so text that asks for a style the table lacks gets the
/// nearest face instead.
pub static FONT_FACES: [FontFace; 5] = [
    FontFace {
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
        bytes: include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    },
    FontFace {
        weight: FontWeight::MEDIUM,
        style: FontStyle::Normal,
        bytes: include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    },
    FontFace {
        weight: FontWeight::SEMIBOLD,
        style: FontStyle::Normal,
        bytes: include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    },
    FontFace {
        weight: FontWeight::NORMAL,
        style: FontStyle::Italic,
        bytes: include_bytes!("../assets/fonts/Inter-Italic.ttf"),
    },
    FontFace {
        weight: FontWeight::SEMIBOLD,
        style: FontStyle::Italic,
        bytes: include_bytes!("../assets/fonts/Inter-SemiBoldItalic.ttf"),
    },
];

/// The Geist Mono faces: the weights and styles that mono text asks for.
pub static MONO_FONT_FACES: [FontFace; 4] = [
    FontFace {
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
        bytes: include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    },
    FontFace {
        weight: FontWeight::SEMIBOLD,
        style: FontStyle::Normal,
        bytes: include_bytes!("../assets/fonts/GeistMono-SemiBold.ttf"),
    },
    FontFace {
        weight: FontWeight::NORMAL,
        style: FontStyle::Italic,
        bytes: include_bytes!("../assets/fonts/GeistMono-Italic.ttf"),
    },
    FontFace {
        weight: FontWeight::SEMIBOLD,
        style: FontStyle::Italic,
        bytes: include_bytes!("../assets/fonts/GeistMono-SemiBoldItalic.ttf"),
    },
];

/// Registers the fonts, the start step of this module. Without them the
/// system font stands in.
pub fn init(cx: &mut App) {
    if let Err(error) = load_fonts(cx) {
        log::warn!("{error:#}; the system font stands in");
    }
}

/// Registers the embedded Inter and Geist Mono faces. Each family goes in
/// a call of its own, so a file the text system refuses takes only its
/// own family down.
pub fn load_fonts(cx: &App) -> gpui::Result<()> {
    let text_system = cx.text_system();
    register_fonts("Inter", |fonts| text_system.add_fonts(fonts), &FONT_FACES)?;
    register_fonts(
        "Geist Mono",
        |fonts| text_system.add_fonts(fonts),
        &MONO_FONT_FACES,
    )
}

/// Hands the bytes of `faces` to `add`, the text system's registration,
/// and says which family was being registered when it refuses.
fn register_fonts(
    family: &str,
    add: impl FnOnce(Vec<Cow<'static, [u8]>>) -> gpui::Result<()>,
    faces: &[FontFace],
) -> gpui::Result<()> {
    let fonts = faces.iter().map(|face| Cow::Borrowed(face.bytes)).collect();
    add(fonts).with_context(|| format!("register the {family} fonts"))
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
    use std::collections::BTreeSet;
    use std::path::Path;

    use gpui::PlatformTextSystem;

    use super::*;

    #[test]
    fn a_font_registration_the_text_system_refuses_keeps_its_cause() {
        let refusal = |_: Vec<Cow<'static, [u8]>>| Err(anyhow::anyhow!("no face in the file"));

        let error =
            register_fonts("Inter", refusal, &FONT_FACES).expect_err("the text system refuses");

        assert_eq!(error.to_string(), "register the Inter fonts");
        assert_eq!(
            format!("{error:#}"),
            "register the Inter fonts: no face in the file"
        );
    }

    #[test]
    fn a_refused_family_is_named_in_the_error() {
        let refusal = |_: Vec<Cow<'static, [u8]>>| Err(anyhow::anyhow!("bad"));

        let error = register_fonts("Geist Mono", refusal, &MONO_FONT_FACES)
            .expect_err("the text system refuses");

        assert_eq!(error.to_string(), "register the Geist Mono fonts");
    }

    #[gpui::test]
    fn the_embedded_fonts_register(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| load_fonts(cx))
            .expect("the crate ships its fonts");
    }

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
    fn the_mono_fonts_are_embedded_truetype_faces() {
        for face in &MONO_FONT_FACES {
            assert_eq!(&face.bytes[..4], &[0, 1, 0, 0], "a TrueType file");
        }
    }

    #[test]
    fn the_mono_faces_cover_regular_and_semibold_upright_and_italic() {
        let mut have: Vec<(u32, FontStyle)> = MONO_FONT_FACES
            .iter()
            .map(|face| (face.weight.0 as u32, face.style))
            .collect();
        have.sort_by_key(|(weight, style)| (*weight, *style as u8));
        assert_eq!(
            have,
            [
                (400, FontStyle::Normal),
                (400, FontStyle::Italic),
                (600, FontStyle::Normal),
                (600, FontStyle::Italic),
            ]
        );
    }

    /// The faces are registered in a text system of their own, so a
    /// system-installed font of the same name cannot answer for a broken
    /// embed. The advance of Geist Mono is 0.6 em in every face.
    #[test]
    fn gpui_selects_each_mono_face_and_the_family_is_monospace_at_0_6_em() {
        let text_system = gpui_apple::AppleTextSystem::new();
        text_system
            .add_fonts(
                MONO_FONT_FACES
                    .iter()
                    .map(|face| Cow::Borrowed(face.bytes))
                    .collect(),
            )
            .expect("the embedded mono faces are valid fonts");
        let mut selected = Vec::new();
        for face in &MONO_FONT_FACES {
            let mut font = gpui::font(MONO_FONT_FAMILY);
            font.weight = face.weight;
            font.style = face.style;
            let id = text_system
                .font_id(&font)
                .expect("the mono family is registered");
            let glyph = text_system
                .glyph_for_char(id, 'm')
                .expect("the face has an m");
            let advance = text_system
                .advance(id, glyph)
                .expect("m has an advance")
                .width
                / text_system.font_metrics(id).units_per_em as f32;
            assert!(
                (advance - 0.6).abs() < 0.001,
                "{:?} {:?}: advance {advance} em",
                face.weight,
                face.style
            );
            selected.push(id);
        }
        let mut distinct = selected.clone();
        distinct.sort_by_key(|id| id.0);
        distinct.dedup();
        assert_eq!(distinct.len(), MONO_FONT_FACES.len(), "{selected:?}");
    }

    #[test]
    fn the_fonts_are_embedded_faces_of_inter() {
        for face in &FONT_FACES {
            assert_eq!(&face.bytes[..4], &[0, 1, 0, 0], "a TrueType file");
        }
    }

    /// The weights and the italic style the source of the workspace asks
    /// for, found by scanning `crates/*/src` for GPUI's style calls.
    fn requested_styles() -> (BTreeSet<u32>, bool) {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut weights = BTreeSet::new();
        let mut italic = false;
        let mut pending = vec![crates];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(&dir).expect("the workspace is readable") {
                let path = entry.expect("a directory entry").path();
                let name = path.file_name().and_then(|name| name.to_str());
                if path.is_dir() && name != Some("target") && name != Some("tests") {
                    pending.push(path);
                } else if path.extension().is_some_and(|ext| ext == "rs")
                    && path.file_name() != Some(std::ffi::OsStr::new("assets.rs"))
                {
                    let source = std::fs::read_to_string(&path).expect("a UTF-8 source file");
                    italic |= source.contains(".italic()") || source.contains("FontStyle::Italic");
                    for (at, key) in source.match_indices("FontWeight::") {
                        let constant: String = source[at + key.len()..]
                            .chars()
                            .take_while(|c| c.is_ascii_uppercase() || *c == '_')
                            .collect();
                        if let Some(weight) = weight_of(&constant) {
                            weights.insert(weight);
                        }
                    }
                }
            }
        }
        (weights, italic)
    }

    fn weight_of(constant: &str) -> Option<u32> {
        Some(match constant {
            "THIN" => 100,
            "EXTRA_LIGHT" => 200,
            "LIGHT" => 300,
            "NORMAL" => 400,
            "MEDIUM" => 500,
            "SEMIBOLD" => 600,
            "BOLD" => 700,
            "EXTRA_BOLD" => 800,
            "BLACK" => 900,
            _ => return None,
        })
    }

    #[test]
    fn every_weight_and_style_the_ui_asks_for_has_a_face() {
        let (weights, italic) = requested_styles();
        assert!(weights.contains(&600), "the scan found the semibold uses");

        let missing: Vec<u32> = weights
            .into_iter()
            .filter(|weight| {
                !FONT_FACES
                    .iter()
                    .any(|face| face.weight.0 as u32 == *weight)
            })
            .collect();
        assert!(missing.is_empty(), "weights without a face: {missing:?}");

        // Markdown emphasis sits in running text and in strong text, which
        // are Regular and SemiBold. Without an italic face of the same
        // weight, GPUI takes another italic face and the weight is lost.
        let italic_weights: Vec<u32> = if italic { vec![400, 600] } else { Vec::new() };
        let missing: Vec<u32> = italic_weights
            .into_iter()
            .filter(|weight| {
                !FONT_FACES
                    .iter()
                    .any(|face| face.style == FontStyle::Italic && face.weight.0 as u32 == *weight)
            })
            .collect();
        assert!(
            missing.is_empty(),
            "italic weights without a face: {missing:?}"
        );
    }

    #[test]
    fn gpui_selects_each_face_for_its_weight_and_style() {
        let text_system = gpui_apple::AppleTextSystem::new();
        text_system
            .add_fonts(
                FONT_FACES
                    .iter()
                    .map(|face| Cow::Borrowed(face.bytes))
                    .collect(),
            )
            .expect("the embedded faces are valid fonts");
        let mut selected = Vec::new();
        for face in &FONT_FACES {
            let mut font = gpui::font(FONT_FAMILY);
            font.weight = face.weight;
            font.style = face.style;
            selected.push(text_system.font_id(&font).expect("Inter is registered"));
        }
        let mut distinct = selected.clone();
        distinct.sort_by_key(|id| id.0);
        distinct.dedup();
        assert_eq!(distinct.len(), FONT_FACES.len(), "{selected:?}");
    }

    /// `svg()` draws these through GPUI's renderer, whose image resolver
    /// reads files. That is safe only while no embedded icon references
    /// another picture.
    #[test]
    fn no_heroicon_references_another_picture() {
        for (name, bytes) in HEROICONS {
            let text = std::str::from_utf8(bytes).expect("an SVG is UTF-8");
            for needle in ["<image", "<feImage", "href"] {
                assert!(!text.contains(needle), "{name} contains {needle}");
            }
        }
    }
}
