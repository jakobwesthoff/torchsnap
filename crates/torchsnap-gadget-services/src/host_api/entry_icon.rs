// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The icon of an entry as the host hands it to the launcher.
//!
//! A gadget writes `torchsnap_ui_kit::Icon`, which is text it chose. The
//! host checks that text once and keeps the answer in [`EntryIcon`], whose
//! variants say where the bytes come from. Each variant that reaches a file
//! wraps a type with a checking constructor, so nothing downstream reads a
//! path by the look of a string.

use torchsnap_gadget_manifest::GadgetId;

use super::commands::types::MAX_DATA_URL_BYTES;
use crate::images::icons::{CachedIcon, TemplateIcon};
use crate::network::website_metadata::favicon_url::FaviconRef;

/// What the launcher draws for an entry, or for an icon of a tree.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EntryIcon {
    /// A Heroicon by name.
    Hero(String),
    Emoji(String),
    Data(DataUrl),
    /// A file of the gadget's package.
    GadgetFile {
        gadget: GadgetId,
        path: GadgetAssetPath,
    },
    /// A website's favicon in the host's favicon store.
    Favicon(FaviconRef),
    /// A file of the host's icon cache, such as an application's icon.
    Cached(CachedIcon),
    /// A one-colour SVG file the launcher fills with its text colour.
    Template(TemplateIcon),
}

impl EntryIcon {
    /// Whether the icon is a picture that has to be read and decoded before
    /// it can be drawn.
    pub fn is_picture(&self) -> bool {
        match self {
            Self::Data(_) | Self::GadgetFile { .. } | Self::Favicon(_) | Self::Cached(_) => true,
            Self::Hero(_) | Self::Emoji(_) | Self::Template(_) => false,
        }
    }
}

/// A `data:` URL of at most [`MAX_DATA_URL_BYTES`]. What it holds is
/// checked where it is decoded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DataUrl(String);

impl DataUrl {
    /// `None` for a URL over the limit.
    pub fn new(url: String) -> Option<Self> {
        (url.len() <= MAX_DATA_URL_BYTES).then_some(Self(url))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A path that stays inside a gadget's package: relative, without a `..`
/// segment, a backslash, a scheme or a drive letter.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GadgetAssetPath(String);

/// Why a text is no path inside a gadget's package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetPathError {
    Absolute,
    QualifiedUrl,
    ParentSegment,
    Backslash,
    /// A `:` before the first `/`: a scheme or a drive letter.
    Colon,
}

impl GadgetAssetPath {
    pub fn parse(path: &str) -> Result<Self, AssetPathError> {
        if path.contains("://") {
            return Err(AssetPathError::QualifiedUrl);
        }
        if path.starts_with('/') {
            return Err(AssetPathError::Absolute);
        }
        let bytes = path.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/')
        {
            return Err(AssetPathError::Absolute);
        }
        // The archive reader's containment check also stops `..`; refusing
        // it here keeps the rule from resting on that one check.
        if path.split(['/', '\\']).any(|segment| segment == "..") {
            return Err(AssetPathError::ParentSegment);
        }
        // The containment check at read time would stop these too; the
        // rule here keeps a path inside the gadget's root without resting
        // on it.
        if path.contains('\\') {
            return Err(AssetPathError::Backslash);
        }
        let first_segment = path.split('/').next().unwrap_or_default();
        if first_segment.contains(':') {
            return Err(AssetPathError::Colon);
        }
        Ok(Self(path.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
#[path = "entry_icon_tests.rs"]
mod tests;
