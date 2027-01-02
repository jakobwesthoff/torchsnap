// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The icon a `.desktop` file names in its `Icon=` key, found in the
//! current icon theme.
//!
//! A name is looked up with `freedesktop-icons`, which searches the theme,
//! its parents, `hicolor`, then `/usr/share/pixmaps`, preferring an SVG:
//! an SVG draws sharp at the 256 pixels the icon cache stores. The crate
//! reads the list of installed themes once per process, so a theme
//! installed while Torchsnap runs is found after a restart.
//!
//! A `-symbolic` icon of the freedesktop icon naming specification is a
//! one-colour SVG meant to be filled with the text colour, such as the
//! icons of GNOME's settings panes. It is handed out as the SVG file, a
//! [`IconImage::TemplateIcon`], which the UI fills itself.

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use freedesktop_desktop_entry::DesktopEntry;

use crate::watched::Watched;
use crate::{IconImage, Icons, PlatformError, PlatformResult};

/// Finds the file of icon `name` in `theme` at `size` pixels.
type Lookup = Box<dyn Fn(&str, &str, u32) -> Option<PathBuf> + Send + Sync>;

pub struct XdgIcons {
    theme: Watched<String>,
    lookup: Lookup,
}

impl XdgIcons {
    pub fn new(theme: Watched<String>) -> Self {
        Self {
            theme,
            lookup: Box::new(|name, theme, size| {
                freedesktop_icons::lookup(name)
                    .with_theme(theme)
                    .with_size(u16::try_from(size).unwrap_or(u16::MAX))
                    .force_svg()
                    .find()
            }),
        }
    }

    fn icon_of(&self, desktop_file: &Path, size: u32) -> anyhow::Result<IconImage> {
        let entry = DesktopEntry::from_path(desktop_file, None::<&[&str]>)
            .with_context(|| format!("read {}", desktop_file.display()))?;
        let icon = entry
            .icon()
            .filter(|icon| !icon.is_empty())
            .with_context(|| format!("{} names no icon", desktop_file.display()))?;
        let file = if Path::new(icon).is_absolute() {
            PathBuf::from(icon)
        } else {
            let theme = self.theme.get();
            (self.lookup)(icon, &theme, size)
                .with_context(|| format!("find the icon {icon} in the theme {theme}"))?
        };
        image_of(&file, size)
    }
}

impl Icons for XdgIcons {
    fn file_icon(&self, path: &Path, size: u32) -> PlatformResult<IconImage> {
        self.icon_of(path, size)
            .map_err(|source| PlatformError::failed("Icons::file_icon", source))
    }

    fn icon_theme(&self) -> Option<String> {
        Some(self.theme.get())
    }
}

/// The icon in `file`: a symbolic SVG as it is, another SVG drawn as PNG
/// of `size` pixels, a PNG as it is. The icon cache scales the PNG.
fn image_of(file: &Path, size: u32) -> anyhow::Result<IconImage> {
    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("svg") if is_symbolic(file) => Ok(IconImage::TemplateIcon(file.to_owned())),
        Some("svg") => {
            let svg = std::fs::read(file).with_context(|| format!("read {}", file.display()))?;
            draw_svg(&svg, size).with_context(|| format!("draw {}", file.display()))
        }
        Some("png") => Ok(IconImage::Png(
            std::fs::read(file).with_context(|| format!("read {}", file.display()))?,
        )),
        _ => anyhow::bail!("{} is no SVG or PNG icon", file.display()),
    }
}

/// Whether `file` is a symbolic icon by the naming specification.
fn is_symbolic(file: &Path) -> bool {
    file.file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.ends_with("-symbolic"))
}

/// `svg` drawn into a square of `size` pixels, centred and scaled to fit,
/// as PNG.
///
/// The file comes from an installed application, which already runs as the
/// user, so it is drawn without the allowlist that the SVG of a gadget or
/// a website passes (ADR 106).
fn draw_svg(svg: &[u8], size: u32) -> anyhow::Result<IconImage> {
    use resvg::{tiny_skia, usvg};

    let tree = usvg::Tree::from_data(svg, &usvg::Options::default(), &usvg::Resolvers::default())
        .context("parse the SVG")?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size).context("make a canvas of that size")?;
    let drawn = tree.size();
    let scale = size as f32 / drawn.width().max(drawn.height());
    let offset_x = (size as f32 - drawn.width() * scale) / 2.0;
    let offset_y = (size as f32 - drawn.height() * scale) / 2.0;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale).post_translate(offset_x, offset_y),
        &mut pixmap.as_mut(),
    );
    Ok(IconImage::Png(
        pixmap.encode_png().context("encode the PNG")?,
    ))
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
