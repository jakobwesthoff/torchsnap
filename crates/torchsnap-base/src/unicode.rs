// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::Serialize;

/// The highlighted positions of a `ScoredEntry`, as UTF-16 code unit
/// offsets into the shown text. The gadget UI matcher produces them in
/// this unit (`docs/spec/gadget-ui.md`).
#[derive(Debug, Clone, Serialize)]
pub struct Utf16Positions(pub Vec<u32>);

impl Utf16Positions {
    pub fn empty() -> Self {
        Self(Vec::new())
    }
}
