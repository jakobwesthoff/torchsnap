// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Result icons: decoded off the main thread at the size they are drawn,
//! held in a bounded cache, and dropped from the window's atlas on
//! eviction. GPUI's own image caches never evict, and an `img()` from
//! encoded bytes keeps the full decoded frame (256x256 for a host app
//! icon) for the life of the process.
//!
//! Hero icons are SVGs from Heroicons v2.2.0 (MIT, `assets/heroicons/`),
//! converted from `@heroicons/react/24/outline`, served to `svg()` through
//! [`HeroIconAssets`].

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AssetSource, RenderImage, SharedString, Window};
use image::{Frame, RgbaImage};
use smallvec::SmallVec;

use crate::backend::{EntryIcon, IconBytes, IconFormat};

/// Wraps RGBA pixels as the BGRA frame GPUI's renderer expects.
pub fn render_image_from_rgba(mut rgba: RgbaImage) -> RenderImage {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RenderImage::new(SmallVec::from_elem(Frame::new(rgba), 1))
}

/// Decodes an icon and scales it to `pixel_size` square. Runs on a
/// background thread.
pub fn decode_icon(icon: &IconBytes, pixel_size: u32) -> Option<RenderImage> {
    let format = match icon.format {
        IconFormat::Png => image::ImageFormat::Png,
        IconFormat::Webp => image::ImageFormat::WebP,
        IconFormat::Ico => image::ImageFormat::Ico,
    };
    let decoded = image::load_from_memory_with_format(&icon.bytes, format).ok()?;
    let rgba = if decoded.width() == pixel_size && decoded.height() == pixel_size {
        decoded.into_rgba8()
    } else {
        image::imageops::resize(
            &decoded.into_rgba8(),
            pixel_size,
            pixel_size,
            image::imageops::FilterType::Lanczos3,
        )
    };
    Some(render_image_from_rgba(rgba))
}

// =========================================================
// Hero icons
// =========================================================

/// Serves `heroicons/<name>.svg` from the crate's `assets/` directory.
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

/// The asset path of a hero icon, with the launcher's fallback for names
/// the set does not have.
pub fn hero_icon_path(assets: &HeroIconAssets, name: &str) -> SharedString {
    let path = format!("heroicons/{name}.svg");
    if assets.root.join(&path).exists() {
        path.into()
    } else {
        FALLBACK_ICON_PATH.into()
    }
}

// =========================================================
// Cache of decoded asset icons
// =========================================================

pub enum IconState {
    /// A decode is running.
    Loading,
    Ready(Arc<RenderImage>),
    /// Unreadable or undecodable; not retried until the cache is cleared.
    Failed,
}

/// Decoded icons by `EntryIcon`, least recently used first in `recency`.
pub struct IconCache {
    capacity: usize,
    recency: Vec<EntryIcon>,
    icons: HashMap<EntryIcon, IconState>,
}

impl IconCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            recency: Vec::new(),
            icons: HashMap::new(),
        }
    }

    /// The icon's state, marking it as used. `None` means nobody asked for
    /// it yet: the caller starts a decode and records `Loading`.
    pub fn get(&mut self, icon: &EntryIcon) -> Option<&IconState> {
        if self.icons.contains_key(icon) {
            self.recency.retain(|known| known != icon);
            self.recency.push(icon.clone());
        }
        self.icons.get(icon)
    }

    /// The icon's state without marking it as used, for drawing.
    pub fn peek(&self, icon: &EntryIcon) -> Option<&IconState> {
        self.icons.get(icon)
    }

    pub fn mark_loading(&mut self, icon: EntryIcon) {
        self.recency.push(icon.clone());
        self.icons.insert(icon, IconState::Loading);
    }

    /// Stores a finished decode and evicts the least recently used icons
    /// beyond the capacity, removing their textures from the atlas. A
    /// result this cache did not ask for is dropped.
    pub fn finish(
        &mut self,
        icon: EntryIcon,
        image: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !matches!(self.icons.get(&icon), Some(IconState::Loading)) {
            return;
        }
        let state = image.map_or(IconState::Failed, IconState::Ready);
        self.icons.insert(icon, state);
        while self.recency.len() > self.capacity {
            let evicted = self.recency.remove(0);
            if let Some(IconState::Ready(image)) = self.icons.remove(&evicted) {
                cx.drop_image(image, Some(window));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> IconBytes {
        let image = RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encoding to memory cannot fail");
        IconBytes {
            format: IconFormat::Png,
            bytes,
        }
    }

    #[test]
    fn decoding_scales_to_the_drawn_size_and_swaps_to_bgra() {
        let image = decode_icon(&png(256, 256), 72).expect("valid png");
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (72, 72));
        let bytes = image.as_bytes(0).expect("one frame");
        assert_eq!(&bytes[..4], &[30, 20, 10, 255]);
    }

    #[test]
    fn undecodable_bytes_give_none() {
        let broken = IconBytes {
            format: IconFormat::Webp,
            bytes: vec![1, 2, 3],
        };
        assert!(decode_icon(&broken, 72).is_none());
    }

    #[test]
    fn hero_icons_fall_back_to_command_line() {
        let assets = HeroIconAssets::new(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"));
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

    #[gpui::test]
    fn the_cache_evicts_the_least_recently_used(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = IconCache::new(2);
            let icon = |name: &str| EntryIcon::AssetIcon(PathBuf::from(name));
            let image = || decode_icon(&png(4, 4), 4).map(Arc::new);

            for name in ["a", "b"] {
                assert!(cache.get(&icon(name)).is_none());
                cache.mark_loading(icon(name));
                cache.finish(icon(name), image(), window, cx);
            }
            // Touching `a` makes `b` the oldest.
            assert!(matches!(cache.get(&icon("a")), Some(IconState::Ready(_))));
            cache.mark_loading(icon("c"));
            cache.finish(icon("c"), None, window, cx);

            assert_eq!(cache.icons.len(), 2);
            assert!(cache.get(&icon("b")).is_none());
            assert!(matches!(cache.get(&icon("c")), Some(IconState::Failed)));
        });
    }

    #[gpui::test]
    fn peeking_does_not_count_as_use(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut cache = IconCache::new(2);
            let icon = |name: &str| EntryIcon::AssetIcon(PathBuf::from(name));
            let image = || decode_icon(&png(4, 4), 4).map(Arc::new);

            for name in ["a", "b"] {
                cache.mark_loading(icon(name));
                cache.finish(icon(name), image(), window, cx);
            }
            // Peeking at `a` leaves it the oldest, so `c` evicts it.
            assert!(matches!(cache.peek(&icon("a")), Some(IconState::Ready(_))));
            assert!(cache.peek(&icon("z")).is_none());
            cache.mark_loading(icon("c"));
            cache.finish(icon("c"), image(), window, cx);

            assert!(cache.peek(&icon("a")).is_none());
            assert!(matches!(cache.peek(&icon("b")), Some(IconState::Ready(_))));
        });
    }
}
