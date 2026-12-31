// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Template icons: one-colour SVG files the launcher fills with its text
//! colour, such as the `-symbolic` icons of GNOME's settings panes.
//!
//! Only the host makes one, for the entries of its list of launchables:
//! the gate every gadget icon passes has no way to make it. The icon is
//! never drawn into the icon cache: GPUI reads the file and draws it as a
//! mask.

use std::path::{Path, PathBuf};

/// The SVG file of a template icon.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TemplateIcon(PathBuf);

impl TemplateIcon {
    /// `None` for a relative path.
    pub fn new(svg: PathBuf) -> Option<Self> {
        svg.is_absolute().then_some(Self(svg))
    }

    pub fn file(&self) -> &Path {
        &self.0
    }
}

#[cfg(test)]
#[path = "template_icon_tests.rs"]
mod tests;
