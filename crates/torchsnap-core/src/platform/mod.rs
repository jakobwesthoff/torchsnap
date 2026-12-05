// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Platform Abstraction
//
// Platform-specific behavior is expressed through traits that
// each platform module implements. The traits are re-exported
// as `Platform*` type aliases via cfg dispatch so the rest of
// the codebase stays platform-agnostic.
//
// Currently abstracted:
//   - AppDiscovery: installed application scanning, icon
//     extraction, and launching
//   - SettingsDiscovery: system settings pane scanning, icon
//     rendering, and what to open for a pane
// =========================================================

pub mod app_discovery;
pub mod clipboard;
pub mod settings_discovery;

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "macos")]
pub use macos::MacosClipboard as PlatformClipboard;
#[cfg(target_os = "macos")]
pub use macos::MacosPaneIcon as PlatformPaneIcon;
#[cfg(target_os = "macos")]
pub use macos::MacosSettingsDiscovery as PlatformSettingsDiscovery;
#[cfg(target_os = "macos")]
pub use macos::MdfindDiscovery as PlatformAppDiscovery;
#[cfg(target_os = "macos")]
pub use macos::app_path_for_identifier;
#[cfg(target_os = "macos")]
pub use macos::icon_image_for_path;

#[cfg(not(target_os = "macos"))]
mod fallback;
#[cfg(not(target_os = "macos"))]
pub use fallback::FallbackClipboard as PlatformClipboard;
#[cfg(not(target_os = "macos"))]
pub use fallback::FallbackDiscovery as PlatformAppDiscovery;
#[cfg(not(target_os = "macos"))]
pub use fallback::FallbackPaneIcon as PlatformPaneIcon;
#[cfg(not(target_os = "macos"))]
pub use fallback::FallbackSettingsDiscovery as PlatformSettingsDiscovery;
#[cfg(not(target_os = "macos"))]
pub use fallback::app_path_for_identifier;
#[cfg(not(target_os = "macos"))]
pub use fallback::icon_image_for_path;
