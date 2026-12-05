// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{Clipboard, PlatformResult};

use super::Fake;

impl Clipboard for Fake {
    fn write_text(&self, text: &str) -> PlatformResult<()> {
        self.record("Clipboard::write_text", text)?;
        self.state().clipboard = Some(text.to_owned());
        Ok(())
    }

    fn has_type(&self, type_name: &str) -> PlatformResult<bool> {
        self.record("Clipboard::has_type", type_name)?;
        Ok(self.state().clipboard_types.contains(type_name))
    }
}
