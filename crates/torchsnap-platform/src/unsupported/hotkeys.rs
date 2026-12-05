// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;

use crate::{HotkeyBinding, Hotkeys, PlatformError, PlatformResult};

use super::Unsupported;

impl Hotkeys for Unsupported {
    fn replace(&self, bindings: Vec<HotkeyBinding>) -> BTreeMap<String, PlatformError> {
        bindings
            .into_iter()
            .map(|binding| {
                (
                    binding.key,
                    PlatformError::Unsupported {
                        operation: "Hotkeys::replace",
                    },
                )
            })
            .collect()
    }
    fn pause(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "Hotkeys::pause",
        })
    }
    fn resume(&self) -> PlatformResult<BTreeMap<String, PlatformError>> {
        Err(PlatformError::Unsupported {
            operation: "Hotkeys::resume",
        })
    }
}
