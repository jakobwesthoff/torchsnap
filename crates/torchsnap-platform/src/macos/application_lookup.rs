// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where an application lives, by bundle identifier, through
//! LaunchServices. LaunchServices tracks every registered bundle by its
//! identifier whatever the user has moved, renamed or reinstalled, so a
//! gadget can name an application by an identifier that stays valid.

use std::path::PathBuf;

use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSString;

use crate::{ApplicationLookup, PlatformResult};

pub struct MacApplicationLookup;

impl ApplicationLookup for MacApplicationLookup {
    fn path_for_bundle_identifier(&self, identifier: &str) -> PlatformResult<Option<PathBuf>> {
        // Gadgets call this from worker threads that have no run loop to
        // drain their autorelease pool.
        objc2::rc::autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            let url =
                workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(identifier));
            Ok(url
                .and_then(|url| url.path())
                .map(|path| PathBuf::from(path.to_string())))
        })
    }
}

#[cfg(test)]
#[path = "application_lookup_tests.rs"]
mod tests;
