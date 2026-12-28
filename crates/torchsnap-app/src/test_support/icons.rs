// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Icons for tests that need one of the host's own making.

#![expect(
    clippy::disallowed_types,
    reason = "only an icon cache builds a cached icon"
)]

use std::path::Path;

use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::images::icons::IconCache;

/// An icon the host's icon cache in `dir` encoded.
pub fn cached_icon(dir: &Path) -> EntryIcon {
    let cached = IconCache::new(dir.to_path_buf())
        .ensure_icon(
            &super::ids::gid("test"),
            &torchsnap_storage::StorageKey::new("app"),
            None,
            || Ok(Some(image::DynamicImage::new_rgba8(4, 4))),
        )
        .expect("the icon is cached");
    EntryIcon::Cached(cached)
}
