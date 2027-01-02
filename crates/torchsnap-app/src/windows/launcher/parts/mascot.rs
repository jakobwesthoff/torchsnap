// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snappy above the card: the facts the launcher needs about a variant,
//! where it goes, and its pixels.
//!
//! Which variant to show is decided elsewhere: the draw lives in
//! `crate::mascot` and the launcher's lifecycle in
//! `windows/launcher/mascot_lifecycle.rs`. Placement follows
//! `src/launcher/placement.ts` at `7181e771`.

use std::sync::Arc;

use gpui::RenderImage;
use serde::Deserialize;
use torchsnap_base::error::Chain;
use torchsnap_platform::{MascotStore, ResourceName, Resources};

use anyhow::Context as _;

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
    /// The `mascot_mode` setting; unknown values fall back to the default.
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("sidekick") => Self::Sidekick,
            Some("off") => Self::Off,
            _ => Self::Center,
        }
    }

    /// The line the mascot's feet stand on, below the card's top edge.
    pub fn feet_y(self) -> f32 {
        match self {
            Self::Center | Self::Off => CENTER_FEET_Y,
            Self::Sidekick => SIDEKICK_FEET_Y,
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
/// own view of the same file is `crate::mascot::pools`.
#[derive(Debug, Clone, Deserialize)]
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

/// Opens the mascot set the resolver names: the pack of a bundle, or the
/// directory of a checkout in debug builds. `None` when it exists nowhere
/// or cannot be read; the launcher then shows no mascot.
pub fn open_store(resources: &dyn Resources) -> Option<Arc<MascotStore>> {
    let path = resources.resolve(ResourceName::Mascots)?;
    match MascotStore::open(&path) {
        Ok(store) => Some(Arc::new(store)),
        Err(error) => {
            log::warn!("the mascot set is unreadable: {}", Chain(&error));
            None
        }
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
            top: mode.feet_y() - size * anchor.y,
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
                top: mode.feet_y() - size * anchor.y,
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

/// The name of `variant` at `file_size` in the mascot store.
pub fn image_name(variant: &str, file_size: u32) -> String {
    format!("snappy-{variant}-{file_size}.webp")
}

/// Decodes one mascot file into the BGRA frame GPUI paints. `mirrored`
/// flips it for the sidekick, since GPUI elements have no transforms. The
/// decoder reads the store's bytes in place, so only this one image is
/// paged in from a pack.
pub fn decode(store: &MascotStore, name: &str, mirrored: bool) -> anyhow::Result<Arc<RenderImage>> {
    let bytes = store.read(name).with_context(|| format!("read {name}"))?;
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP)
        .with_context(|| format!("decode {name}"))?;
    let mut rgba = decoded.into_rgba8();
    if mirrored {
        image::imageops::flip_horizontal_in_place(&mut rgba);
    }
    Ok(Arc::new(torchsnap_ui::image::render_image_from_rgba(rgba)))
}

#[cfg(test)]
#[path = "mascot_tests.rs"]
mod tests;
