// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{OpenLimit, Opener, PlatformResult};

use super::Fake;

// The fake answers at once, so no limit is ever reached.
impl Opener for Fake {
    fn open_url(&self, url: &str, _limit: &OpenLimit) -> PlatformResult<()> {
        self.record("Opener::open_url", url)
    }
    fn open_path(&self, path: &Path, _limit: &OpenLimit) -> PlatformResult<()> {
        self.record("Opener::open_path", path.display())
    }
    fn reveal_path(&self, path: &Path, _limit: &OpenLimit) -> PlatformResult<()> {
        self.record("Opener::reveal_path", path.display())
    }
}
