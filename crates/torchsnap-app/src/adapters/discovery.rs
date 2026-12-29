// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The icons the platform draws for files, in the form the icon cache
//! takes them.

use std::path::Path;

use anyhow::Context;
use image::DynamicImage;
use torchsnap_builtin_gadgets::ports::icon::SystemIcon;
use torchsnap_platform::{IconImage, Icons};

/// The side in pixels icons are drawn at: the size core's icon cache
/// stores them at (`TARGET_SIZE` in `icons/icon_processing.rs`).
const ICON_SIZE: u32 = 256;

/// The platform's icon for `path`: a picture decoded for core's icon
/// cache, or a template icon as its SVG file.
pub(super) fn system_icon(icons: &dyn Icons, path: &Path) -> anyhow::Result<SystemIcon> {
    match icons
        .file_icon(path, ICON_SIZE)
        .with_context(|| format!("draw the icon of {}", path.display()))?
    {
        IconImage::Png(png) => image::load_from_memory(&png)
            .map(SystemIcon::Picture)
            .with_context(|| format!("decode the icon of {}", path.display())),
        IconImage::TemplateIcon(svg) => Ok(SystemIcon::TemplateIcon(svg)),
    }
}

/// The platform's icon for `path` as a picture, for an icon that must
/// be one: a template icon has no colours of its own to show.
pub(super) fn file_icon(icons: &dyn Icons, path: &Path) -> anyhow::Result<DynamicImage> {
    match system_icon(icons, path)? {
        SystemIcon::Picture(picture) => Ok(picture),
        SystemIcon::TemplateIcon(svg) => anyhow::bail!(
            "the icon of {} is the template icon {}, which is no picture",
            path.display(),
            svg.display()
        ),
    }
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
