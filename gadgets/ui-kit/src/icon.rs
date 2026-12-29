// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::{Deserialize, Serialize};

/// An icon, of a row or of an `icon` primitive. Each variant names where the
/// icon comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    /// A Heroicon by name.
    Hero(String),
    Emoji(String),
    /// A path relative to the gadget root.
    Asset(String),
    /// A website's favicon, as the host handed it out with the site's
    /// metadata. Drawing it needs the `website-metadata` permission.
    Favicon(Favicon),
    /// The icon of an installed application, by the identifier the system
    /// knows it under: a bundle identifier such as `com.apple.Safari` on
    /// macOS, a desktop file ID such as `org.gnome.Nautilus.desktop` on
    /// Linux. Drawing it needs the `app-icons` permission.
    App(String),
    /// An image as a `data:` URL.
    Data(String),
    /// The icon of an application or a settings pane, as the `launchables`
    /// interface handed it out. Drawing it needs a grant of
    /// `[permissions] launchables`, and it is drawn in rows only.
    Launchable(LaunchableIcon),
}

/// The reference of a favicon in the host's store. Only the host's answer
/// to a metadata lookup gives a gadget one that draws.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Favicon(String);

impl Favicon {
    pub fn new(reference: impl Into<String>) -> Self {
        Self(reference.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The reference of a launchable's icon. Only a list of the `launchables`
/// interface gives a gadget one that draws.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LaunchableIcon(String);

impl LaunchableIcon {
    pub fn new(reference: impl Into<String>) -> Self {
        Self(reference.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Icon {
    /// Whether the icon is a picture the host has to load, rather than a
    /// glyph or an emoji it draws from the name alone.
    pub fn is_picture(&self) -> bool {
        match self {
            Self::Asset(_)
            | Self::Favicon(_)
            | Self::App(_)
            | Self::Data(_)
            | Self::Launchable(_) => true,
            Self::Hero(_) | Self::Emoji(_) => false,
        }
    }
}

#[cfg(test)]
#[path = "icon_tests.rs"]
mod tests;
