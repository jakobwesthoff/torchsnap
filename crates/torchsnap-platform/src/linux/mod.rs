// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Linux implementations. A service without one yet is the
//! [`Unsupported`](crate::unsupported::Unsupported) one of
//! [`Platform::unsupported`] and [`MainThreadPlatform::unsupported`].

mod entries;
mod icon_theme;
mod icons;
mod opener;
mod overlay;
mod session;

use std::rc::Rc;
use std::sync::Arc;

use crate::{InstallLayout, MainThreadPlatform, Platform, PlatformSinks, ResourceLookup};

pub use session::{DisplayServer, LinuxSession};

/// The Linux services, chosen once from `session`. The only place that
/// chooses a Linux implementation.
pub fn build(session: &LinuxSession, sinks: &PlatformSinks) -> (Platform, MainThreadPlatform) {
    let entries = entries::DesktopEntries::from_session(session);
    let platform = Platform {
        app_discovery: Arc::new(entries::apps::DesktopApps::new(entries)),
        icons: Arc::new(icons::XdgIcons::new(icon_theme::spawn(session))),
        opener: Arc::new(opener::XdgOpener::from_session(session)),
        resources: Arc::new(ResourceLookup::for_process(InstallLayout::UNIX_PREFIX)),
        single_instance: crate::unix::single_instance::attached(sinks),
        ..Platform::unsupported()
    };
    let mut main_thread = MainThreadPlatform::unsupported();
    if let Some(dialog) = overlay::DialogOverlay::from_session(session) {
        main_thread.overlay = Rc::new(dialog);
    }
    (platform, main_thread)
}

#[cfg(test)]
mod tests;
