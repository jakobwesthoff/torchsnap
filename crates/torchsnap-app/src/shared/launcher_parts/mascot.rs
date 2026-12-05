// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snappy above the card: the facts the launcher needs about a variant,
//! where it goes, and its pixels.
//!
//! Which variant to show is decided elsewhere: the draw lives in
//! `torchsnap_core::mascot` and the launcher's lifecycle in
//! `windows/launcher/mascot_lifecycle.rs`. Placement follows
//! `src/launcher/placement.ts`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::RenderImage;
use serde::Deserialize;
use torchsnap_platform::{ResourceName, Resources};

use self::error_context::Context as _;

/// How far the centre mascot's feet reach below the card's top edge.
const CENTER_FEET_Y: f32 = 10.1;
/// How far the sidekick's feet reach below the card's top edge.
const SIDEKICK_FEET_Y: f32 = 11.0;
/// Distance of the sidekick's anchor from the card's right edge.
const SIDEKICK_ANCHOR_INSET: f32 = 48.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MascotMode {
    Center,
    Sidekick,
    Off,
}

impl MascotMode {
    /// The `mascotMode` setting; unknown values fall back to the default.
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("sidekick") => Self::Sidekick,
            Some("off") => Self::Off,
            _ => Self::Center,
        }
    }

    /// Displayed size in points.
    pub fn size(self) -> f32 {
        match self {
            Self::Center | Self::Off => 192.0,
            Self::Sidekick => 96.0,
        }
    }
}

// =========================================================
// Data
// =========================================================

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Anchor {
    pub x: f32,
    pub y: f32,
}

/// The fields of a `mascots.json` entry the launcher reads. The draw's
/// own view of the same file is `torchsnap_core::mascot::pools`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MascotInfo {
    /// Shown by the info overlay.
    #[serde(default)]
    pub alt: String,
    pub character: String,
    pub group: String,
    pub nsfw: bool,
    /// Seasonal groups the variant joins besides its own group.
    #[serde(default)]
    pub occasions: Vec<String>,
    pub ground_anchor: Option<Anchor>,
    pub box_left: Option<f32>,
}

/// The two directories of the mascot export.
#[derive(Debug, Clone)]
pub struct MascotDirs {
    pub images: PathBuf,
    pub derived: PathBuf,
}

impl MascotDirs {
    /// `None` when either directory exists nowhere.
    pub fn from_resources(resources: &dyn Resources) -> Option<Self> {
        Some(Self {
            images: resources.resolve(ResourceName::MascotImages)?,
            derived: resources.resolve(ResourceName::MascotDerived)?,
        })
    }
}

// =========================================================
// Placement
// =========================================================

/// The image's box relative to the card's top left corner, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MascotPlacement {
    pub left: f32,
    pub top: f32,
    pub size: f32,
    /// Sidekick only: distance from the card's right edge to the anchor,
    /// where the Escape pill centres itself.
    pub anchor_from_right: Option<f32>,
}

/// Puts the variant's ground anchor on the feet line below the card's top
/// edge: on the card's centre, or as the mirrored sidekick at a fixed inset
/// from the right edge. A missing anchor counts as bottom centre.
pub fn place(mode: MascotMode, info: Option<&MascotInfo>, card_width: f32) -> MascotPlacement {
    let anchor = info
        .and_then(|info| info.ground_anchor)
        .unwrap_or(Anchor { x: 0.5, y: 1.0 });
    let size = mode.size();
    match mode {
        MascotMode::Center | MascotMode::Off => MascotPlacement {
            left: card_width / 2.0 - size * anchor.x,
            top: CENTER_FEET_Y - size * anchor.y,
            size,
            anchor_from_right: None,
        },
        MascotMode::Sidekick => {
            // Mirrored, a source x lies `size * x` from the image's right
            // edge. Wide figures move left until their mirrored visible
            // edge sits on the card edge.
            let box_left = info.and_then(|info| info.box_left).unwrap_or(0.0);
            let right = (SIDEKICK_ANCHOR_INSET - size * anchor.x).max(-size * box_left);
            MascotPlacement {
                left: card_width - right - size,
                top: SIDEKICK_FEET_Y - size * anchor.y,
                size,
                anchor_from_right: Some(right + size * anchor.x),
            }
        }
    }
}

// =========================================================
// Pixels
// =========================================================

/// The export's sizes; each variant exists in all three.
const FILE_SIZES: [u32; 3] = [96, 192, 384];

/// The smallest exported file that covers `size` points at `scale` pixels
/// per point, which is what a browser's `1x, 2x` srcset picks.
pub fn file_size_for(size: f32, scale: f32) -> u32 {
    let needed = (size * scale).ceil() as u32;
    FILE_SIZES
        .into_iter()
        .find(|file_size| *file_size >= needed)
        .unwrap_or(FILE_SIZES[FILE_SIZES.len() - 1])
}

/// The file of `variant` at `file_size` in the export's image directory.
pub fn image_path(images_dir: &Path, variant: &str, file_size: u32) -> PathBuf {
    images_dir.join(format!("snappy-{variant}-{file_size}.webp"))
}

/// Decodes one mascot file into the BGRA frame GPUI paints. `mirrored`
/// flips it for the sidekick, since GPUI elements have no transforms.
pub fn decode(path: &Path, mirrored: bool) -> Result<Arc<RenderImage>, String> {
    let bytes = std::fs::read(path).context(|| format!("read {}", path.display()))?;
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP)
        .context(|| format!("decode {}", path.display()))?;
    let mut rgba = decoded.into_rgba8();
    if mirrored {
        image::imageops::flip_horizontal_in_place(&mut rgba);
    }
    Ok(Arc::new(
        crate::shared::launcher_parts::icons::render_image_from_rgba(rgba),
    ))
}

/// Turns errors into `String`s with a short note of what failed.
mod error_context {
    pub trait Context<T> {
        fn context(self, what: impl FnOnce() -> String) -> Result<T, String>;
    }

    impl<T, E: std::fmt::Display> Context<T> for Result<T, E> {
        fn context(self, what: impl FnOnce() -> String) -> Result<T, String> {
            self.map_err(|error| format!("{}: {error}", what()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(character: &str, group: &str, nsfw: bool) -> MascotInfo {
        MascotInfo {
            alt: String::new(),
            occasions: Vec::new(),
            character: character.into(),
            group: group.into(),
            nsfw,
            ground_anchor: Some(Anchor { x: 0.5, y: 0.9 }),
            box_left: Some(0.1),
        }
    }

    // Expected values from `src/launcher/placement.test.ts` style maths:
    // centre `left = 340 - 192 x`, `top = 10.1 - 192 y`.
    #[test]
    fn centre_placement_puts_the_anchor_on_the_card_centre() {
        let mascot = info("a", "Heroes", false);
        let placement = place(MascotMode::Center, Some(&mascot), 680.0);
        assert!((placement.left - (340.0 - 96.0)).abs() < 1e-4);
        assert!((placement.top - (10.1 - 172.8)).abs() < 1e-4);
        assert_eq!(placement.size, 192.0);
        assert_eq!(placement.anchor_from_right, None);
    }

    #[test]
    fn sidekick_placement_insets_the_anchor_and_clamps_wide_figures() {
        let mascot = info("a", "Heroes", false);
        let placement = place(MascotMode::Sidekick, Some(&mascot), 680.0);
        // right = max(48 - 48, -9.6) = 0.
        assert!((placement.left - (680.0 - 96.0)).abs() < 1e-4);
        assert!((placement.top - (11.0 - 86.4)).abs() < 1e-4);
        assert_eq!(placement.anchor_from_right, Some(48.0));

        let wide = MascotInfo {
            ground_anchor: Some(Anchor { x: 0.9, y: 1.0 }),
            box_left: Some(0.1),
            ..mascot
        };
        // right = max(48 - 86.4, -9.6) = -9.6: the figure stops at the edge.
        let placement = place(MascotMode::Sidekick, Some(&wide), 680.0);
        assert!((placement.left - (680.0 + 9.6 - 96.0)).abs() < 1e-4);
        assert!((placement.anchor_from_right.expect("sidekick") - (-9.6 + 86.4)).abs() < 1e-4);
    }

    #[test]
    fn a_missing_anchor_is_bottom_centre() {
        let placement = place(MascotMode::Center, None, 680.0);
        assert_eq!(placement.left, 340.0 - 96.0);
        assert!((placement.top - (10.1 - 192.0)).abs() < 1e-4);
    }

    #[test]
    fn mode_comes_from_the_setting() {
        assert_eq!(MascotMode::from_setting(None), MascotMode::Center);
        assert_eq!(
            MascotMode::from_setting(Some("sidekick")),
            MascotMode::Sidekick
        );
        assert_eq!(MascotMode::from_setting(Some("off")), MascotMode::Off);
        assert_eq!(MascotMode::from_setting(Some("bogus")), MascotMode::Center);
    }

    #[test]
    fn file_size_matches_a_retina_srcset() {
        assert_eq!(file_size_for(192.0, 2.0), 384);
        assert_eq!(file_size_for(192.0, 1.0), 192);
        assert_eq!(file_size_for(96.0, 2.0), 192);
        assert_eq!(file_size_for(96.0, 1.0), 96);
        assert_eq!(file_size_for(192.0, 3.0), 384);
    }

    #[test]
    fn a_mirrored_decode_is_the_plain_decode_flipped_left_to_right() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public/images/mascot");
        let path = image_path(&dir, "original", 96);
        let plain = decode(&path, false).expect("the export has the file");
        let mirrored = decode(&path, true).expect("the export has the file");
        let size = plain.size(0);
        let (width, height) = (size.width.0 as usize, size.height.0 as usize);
        let (plain, mirrored) = (
            plain.as_bytes(0).expect("one frame"),
            mirrored.as_bytes(0).expect("one frame"),
        );
        assert_eq!(plain.len(), width * height * 4);
        for row in 0..height {
            for column in 0..width {
                let a = (row * width + column) * 4;
                let b = (row * width + (width - 1 - column)) * 4;
                assert_eq!(
                    plain[a..a + 4],
                    mirrored[b..b + 4],
                    "row {row} column {column}"
                );
            }
        }
        assert_ne!(plain, mirrored, "the figure is not symmetric");
    }

    #[test]
    fn the_dirs_come_from_the_resolver_by_name() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fake = torchsnap_platform::fake::Fake::new();
        assert!(MascotDirs::from_resources(&fake).is_none());
        for sub in ["mascot/images", "mascot/derived"] {
            std::fs::create_dir_all(tmp.path().join(sub)).expect("create dir");
        }
        fake.state().resource_dir = Some(tmp.path().to_owned());
        let dirs = MascotDirs::from_resources(&fake).expect("both directories exist");
        assert_eq!(dirs.images, tmp.path().join("mascot/images"));
        assert_eq!(dirs.derived, tmp.path().join("mascot/derived"));
    }

    #[test]
    fn an_image_path_names_the_variant_and_size() {
        assert_eq!(
            image_path(Path::new("/res/mascot/images"), "original", 192),
            Path::new("/res/mascot/images/snappy-original-192.webp")
        );
    }
}
