// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Linux implementations. A service without one yet is the
//! [`Unsupported`](crate::unsupported::Unsupported) one of
//! [`Platform::unsupported`].

use std::sync::Arc;

use crate::{InstallLayout, Platform, PlatformSinks, ResourceLookup};

/// The `Send + Sync` services of Linux.
pub fn platform(sinks: &PlatformSinks) -> Platform {
    Platform {
        resources: Arc::new(ResourceLookup::for_process(InstallLayout::UNIX_PREFIX)),
        single_instance: crate::unix::single_instance::attached(sinks),
        ..Platform::unsupported()
    }
}

#[cfg(test)]
mod tests;
