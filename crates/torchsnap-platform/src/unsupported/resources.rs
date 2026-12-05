// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;

use crate::Resources;

use super::Unsupported;

impl Resources for Unsupported {
    fn resource_dir(&self) -> Option<PathBuf> {
        None
    }
}
