// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// System Icons
//
// The icon the platform has for an application or a settings
// pane, and the icon a launcher entry shows for it.
// =========================================================

use std::path::PathBuf;
use std::time::SystemTime;

use image::DynamicImage;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::images::icons::{IconCache, template_icon_url};
use torchsnap_storage::StorageKey;

/// An icon the platform has for an application or a settings pane.
#[derive(Debug, Clone)]
pub enum SystemIcon {
    /// A picture in its own colours. It may be any resolution: the icon
    /// cache scales and encodes it.
    Picture(DynamicImage),
    /// A one-colour SVG file that the launcher fills with its text
    /// colour, such as a freedesktop `-symbolic` icon.
    TemplateIcon(PathBuf),
}

/// The `AssetIcon` text of an entry's icon: the cached file of a picture
/// or the template icon URL of an SVG. `draw` runs when the cache holds
/// no valid picture under `key`, and a template icon is never cached, so
/// it is asked for on every pass. `None` when there is no icon or it
/// failed, which the icon cache logs.
pub(crate) fn entry_icon(
    icon_cache: &IconCache,
    gadget_id: &GadgetId,
    key: &StorageKey,
    source_mtime: Option<SystemTime>,
    draw: impl FnOnce() -> anyhow::Result<Option<SystemIcon>>,
) -> Option<String> {
    let mut template = None;
    let cached = icon_cache.ensure_icon(gadget_id, key, source_mtime, || {
        Ok(match draw()? {
            Some(SystemIcon::Picture(picture)) => Some(picture),
            Some(SystemIcon::TemplateIcon(svg)) => {
                template = Some(svg);
                None
            }
            None => None,
        })
    });
    template.map(|svg| template_icon_url(&svg)).or(cached)
}

/// The cache key of an icon whose `source` is drawn from `theme`: a
/// theme change leaves the icons of the old theme behind as stale keys,
/// which the gadget's cleanup deletes.
pub(crate) fn icon_key(source: &str, theme: Option<&str>) -> StorageKey {
    match theme {
        None => StorageKey::new(source),
        Some(theme) => StorageKey::new(&format!("{source}:{theme}")),
    }
}

#[cfg(test)]
#[path = "icon_tests.rs"]
mod tests;
