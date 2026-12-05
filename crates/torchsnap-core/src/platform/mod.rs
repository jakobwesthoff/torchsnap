// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Platform Abstraction
//
// Platform-specific behavior is expressed through traits. The
// clipboard and the app icon lookup are implemented here per
// platform and re-exported via cfg dispatch so the rest of the
// codebase stays platform-agnostic.
//
// The app and settings discovery traits are implemented by the
// embedding application (the GPUI app over the platform crate)
// and handed to `gadget_loader::register_builtin_gadgets`.
// =========================================================

pub mod app_discovery;
pub mod clipboard;
pub mod settings_discovery;

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "macos")]
pub use macos::MacosClipboard as PlatformClipboard;
#[cfg(target_os = "macos")]
pub use macos::app_path_for_identifier;
#[cfg(target_os = "macos")]
pub use macos::icon_image_for_path;

#[cfg(not(target_os = "macos"))]
mod fallback;
#[cfg(not(target_os = "macos"))]
pub use fallback::FallbackClipboard as PlatformClipboard;
#[cfg(not(target_os = "macos"))]
pub use fallback::app_path_for_identifier;
#[cfg(not(target_os = "macos"))]
pub use fallback::icon_image_for_path;

/// The platform's answers to the two questions behind an application
/// icon, for [`crate::icons::IconCache::with_app_lookup`].
pub struct PlatformAppLookup;

impl crate::icons::AppLookup for PlatformAppLookup {
    fn path_for_identifier(&self, identifier: &str) -> Option<String> {
        app_path_for_identifier(identifier)
    }

    fn icon_for_path(&self, path: &str) -> anyhow::Result<Option<image::DynamicImage>> {
        icon_image_for_path(path)
    }
}
