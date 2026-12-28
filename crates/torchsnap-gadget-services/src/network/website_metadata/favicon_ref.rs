// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Favicon references
//
// A favicon travels to a gadget and back as its file name in the store,
// `<64 hex>.<extension>`, which the gadget may replace with any text.
// Only `FaviconRef::parse` turns that text into a reference again.
// =========================================================

use torchsnap_storage::StorageKey;

/// The file extensions the favicon store writes: `webp` for converted
/// rasters, the rest from the content type of a favicon kept as sent.
pub const HOST_FAVICON_EXTENSIONS: [&str; 7] = ["webp", "svg", "png", "ico", "jpg", "gif", "bin"];

/// A favicon of the host's store: the key and extension of its file. Its
/// text form is `<64 hex>.<extension>` with an extension the store writes.
/// Nothing else can be turned into one, so nothing else reaches the cache
/// directory.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FaviconRef {
    key: StorageKey,
    extension: &'static str,
}

impl FaviconRef {
    pub fn parse(file_name: &str) -> Option<Self> {
        let (key, extension) = file_name.rsplit_once('.')?;
        Some(Self {
            key: StorageKey::parse(key)?,
            extension: HOST_FAVICON_EXTENSIONS
                .into_iter()
                .find(|known| *known == extension)?,
        })
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn extension(&self) -> &'static str {
        self.extension
    }
}

impl std::fmt::Display for FaviconRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.key(), self.extension)
    }
}

#[cfg(test)]
#[path = "favicon_ref_tests.rs"]
mod tests;
