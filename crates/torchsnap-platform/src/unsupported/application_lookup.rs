// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;

use crate::{ApplicationLookup, PlatformError, PlatformResult};

use super::Unsupported;

impl ApplicationLookup for Unsupported {
    fn path_for_bundle_identifier(&self, _identifier: &str) -> PlatformResult<Option<PathBuf>> {
        Err(PlatformError::Unsupported {
            operation: "ApplicationLookup::path_for_bundle_identifier",
        })
    }
}
