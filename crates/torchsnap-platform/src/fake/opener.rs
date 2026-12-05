// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{Opener, PlatformResult};

use super::Fake;

impl Opener for Fake {
    fn open_url(&self, url: &str) -> PlatformResult<()> {
        self.record("Opener::open_url", url)
    }
    fn open_path(&self, path: &Path) -> PlatformResult<()> {
        self.record("Opener::open_path", path.display())
    }
    fn reveal_path(&self, path: &Path) -> PlatformResult<()> {
        self.record("Opener::reveal_path", path.display())
    }
}
