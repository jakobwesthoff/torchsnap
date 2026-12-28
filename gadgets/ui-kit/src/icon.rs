// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::{Deserialize, Serialize};

/// An icon, of a row or of an `icon` primitive.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    HeroIcon(String),
    DataUrl(String),
    /// A path relative to the gadget root, or a `torchsnap-favicon://`
    /// reference the host handed out.
    AssetIcon(String),
    Emoji(String),
    /// A platform application identifier, such as a macOS bundle id.
    AppIcon(String),
}

impl Icon {
    /// Whether the icon is a picture the host has to load, rather than a
    /// glyph or an emoji it draws from the name alone.
    pub fn is_picture(&self) -> bool {
        match self {
            Self::DataUrl(_) | Self::AssetIcon(_) | Self::AppIcon(_) => true,
            Self::HeroIcon(_) | Self::Emoji(_) => false,
        }
    }
}

#[cfg(test)]
#[path = "icon_tests.rs"]
mod tests;
