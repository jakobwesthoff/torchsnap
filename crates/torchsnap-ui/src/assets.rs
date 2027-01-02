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
//! On Linux the text font has a colour emoji fallback, the bitmap (CBDT)
//! `NotoColorEmoji.ttf` of `googlefonts/noto-emoji` (`2D/fonts/`, release
//! `v2026-09-24-unicode18_0`, version 2.057, SIL Open Font License 1.1,
//! `assets/fonts/NotoColorEmoji-OFL.txt`, which names no Reserved Font
//! Name), with its family renamed to "Torchsnap Emoji" so that it wins
//! over a COLRv1 "Noto Color Emoji" the system has, which GPUI draws as
//! blanks. It is not embedded: the file `assets/fonts/TorchsnapEmoji.ttf`
//! ships in the resource directory of a Linux install
//! (`ResourceName::EmojiFont`) and `load_emoji_font` (Linux only)
//! registers it at start. GPUI's text system resolves a fallback family
//! only from faces whose character map has an "m", which the emoji font
//! lacks, so "m" is mapped to the empty "space" glyph. Made with
//! fontTools 4.69.1:
//!
//! ```text
//! font = TTFont("NotoColorEmoji.ttf")
//! for name_id, value in {1: "Torchsnap Emoji", 3: "Torchsnap Emoji",
//!                        4: "Torchsnap Emoji", 6: "TorchsnapEmoji"}.items():
//!     font["name"].setName(value, name_id, 3, 1, 0x409)  # Windows, English
//!     font["name"].setName(value, name_id, 1, 0, 0)      # Macintosh, Roman
//! for table in font["cmap"].tables:
//!     if table.format == 12:
//!         table.cmap[ord("m")] = table.cmap[0x20]
//! font.save("TorchsnapEmoji.ttf")
//! ```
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

/// The family of the shipped colour emoji font, named as a fallback after
/// [`FONT_FAMILY`] on Linux.
#[cfg(target_os = "linux")]
pub const EMOJI_FONT_FAMILY: &str = "Torchsnap Emoji";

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

/// Registers the fonts, this module's step of the start. Without them the
/// system font stands in.
pub fn init(cx: &mut App) {
    if let Err(error) = load_fonts(cx) {
        log::warn!(
            reason:% = format_args!("{error:#}");
            "Could not load the fonts, so the system font stands in: {error:#}"
        );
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

/// Registers the emoji font file at `path`. Without it emoji draw as blank
/// space, and the error says why.
#[cfg(target_os = "linux")]
pub fn load_emoji_font(cx: &App, path: &std::path::Path) -> gpui::Result<()> {
    register_emoji_font(path, |fonts| cx.text_system().add_fonts(fonts))
}

/// [`load_emoji_font`] with the text system's registration as `add`.
#[cfg(target_os = "linux")]
pub(crate) fn register_emoji_font(
    path: &std::path::Path,
    add: impl FnOnce(Vec<Cow<'static, [u8]>>) -> gpui::Result<()>,
) -> gpui::Result<()> {
    let bytes =
        std::fs::read(path).with_context(|| format!("read the emoji font {}", path.display()))?;
    add(vec![Cow::Owned(bytes)])
        .with_context(|| format!("register the emoji font {}", path.display()))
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

/// The name of the icon of an entry without one, of an unknown hero icon
/// name and of an image that failed to load.
pub const FALLBACK_ICON_NAME: &str = "command-line";

/// The asset path of [`FALLBACK_ICON_NAME`]'s file.
pub const FALLBACK_ICON_PATH: &str = "heroicons/command-line.svg";

/// The asset path of a hero icon, with the fallback for names the set
/// does not have.
pub fn hero_icon_path(name: &str) -> SharedString {
    if HeroIconAssets::icon(name).is_some() {
        format!("heroicons/{name}.svg").into()
    } else {
        FALLBACK_ICON_PATH.into()
    }
}

#[cfg(test)]
#[path = "assets_tests.rs"]
mod tests;
