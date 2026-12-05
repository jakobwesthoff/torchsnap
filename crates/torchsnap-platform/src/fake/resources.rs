// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;

use crate::Resources;

use super::Fake;

impl Resources for Fake {
    fn resource_dir(&self) -> Option<PathBuf> {
        self.state().resource_dir.clone()
    }
}

#[cfg(test)]
#[path = "resources_tests.rs"]
mod tests;
