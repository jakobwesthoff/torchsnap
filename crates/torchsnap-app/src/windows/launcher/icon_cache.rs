// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's bounded cache of decoded result icons, keyed by the
//! entry's icon and the pixel size, built on `torchsnap_ui::image`.
//! [`crate::services::icons`] decodes what goes into it.
//!
//! Hero icons are drawn by `svg()` from `torchsnap_ui::assets`, and
//! template icons by `svg()` from their file, neither through the cache.

use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_ui::image::{ImageCache, ImageKey, ImageState};

pub(super) type IconCache = ImageCache<EntryIcon>;
pub(super) type IconKey = ImageKey<EntryIcon>;
pub(super) type IconState = ImageState;
