// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;

use crate::{ApplicationLookup, PlatformResult};

use super::Fake;

impl ApplicationLookup for Fake {
    fn path_for_bundle_identifier(&self, identifier: &str) -> PlatformResult<Option<PathBuf>> {
        self.record("ApplicationLookup::path_for_bundle_identifier", identifier)?;
        Ok(self.state().applications.get(identifier).cloned())
    }
}
