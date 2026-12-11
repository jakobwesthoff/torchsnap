// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Linux implementations. A service without one yet is the
//! [`Unsupported`](crate::unsupported::Unsupported) one of
//! [`Platform::unsupported`] and [`MainThreadPlatform::unsupported`].

mod session;

use std::sync::Arc;

use crate::{InstallLayout, MainThreadPlatform, Platform, PlatformSinks, ResourceLookup};

pub use session::{DisplayServer, LinuxSession};

/// The Linux services, chosen once from `session`. The only place that
/// chooses a Linux implementation.
pub fn build(_session: &LinuxSession, sinks: &PlatformSinks) -> (Platform, MainThreadPlatform) {
    let platform = Platform {
        resources: Arc::new(ResourceLookup::for_process(InstallLayout::UNIX_PREFIX)),
        single_instance: crate::unix::single_instance::attached(sinks),
        ..Platform::unsupported()
    };
    (platform, MainThreadPlatform::unsupported())
}

#[cfg(test)]
mod tests;
