// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Icon Infrastructure
//
// Platform-independent icon caching, processing, and
// identifier-based resolution. Icon extraction itself is
// platform-specific and happens behind `AppLookup`, which the
// embedding application implements; everything here works with
// the decoded images it produces.
// =========================================================

mod app_icon;
mod icon_cache;
mod icon_processing;
mod template_icon;

pub use app_icon::{AppIconResolver, AppLookup, ResolveAppIcon};
pub use icon_cache::CachedIcon;
pub use icon_cache::IconCache;
pub use icon_cache::source_changed_at;
pub use icon_processing::process_icon;
pub use template_icon::TemplateIcon;
