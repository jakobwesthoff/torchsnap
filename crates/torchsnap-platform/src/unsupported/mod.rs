// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Implementations that refuse every call with
//! [`PlatformError::Unsupported`](crate::PlatformError::Unsupported), one
//! file per trait. Queries that cannot fail answer as a system without the
//! service would: no screens, no resources, no reduced motion.

mod alerts;
mod app_discovery;
mod app_launcher;
mod appearance;
mod application_lookup;
mod bundle;
mod clipboard;
mod clipboard_origin;
mod dark_mode;
mod disc_drive;
mod downloads;
mod hotkeys;
mod icons;
mod key_capture;
mod login_item;
mod opener;
mod overlay;
mod resources;
mod screen_saver;
mod single_instance;
mod system;
mod system_settings;
mod trash;
mod tray;
mod user_session;
mod window;

/// Stands in for every service on a platform without an implementation.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unsupported;
