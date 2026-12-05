// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `h_flex` and `v_flex`: a flex container laid out in a row or in a
//! column. Every row and column of the windows and components starts here
//! instead of spelling out `div().flex()` and `.flex_col()`.

use gpui::{Div, Styled, div};

/// A container that lays its children out in a row.
pub fn h_flex() -> Div {
    div().flex()
}

/// A container that lays its children out in a column.
pub fn v_flex() -> Div {
    div().flex().flex_col()
}

#[cfg(test)]
#[path = "flex_tests.rs"]
mod tests;
