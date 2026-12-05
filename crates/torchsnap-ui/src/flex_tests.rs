// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Display, FlexDirection, Styled};

use super::*;

#[test]
fn a_row_is_a_flex_container_with_the_default_direction() {
    let mut row = h_flex();
    let style = row.style();
    assert_eq!(style.display, Some(Display::Flex));
    assert_eq!(style.flex_direction, None);
}

#[test]
fn a_column_is_a_flex_container_in_column_direction() {
    let mut column = v_flex();
    let style = column.style();
    assert_eq!(style.display, Some(Display::Flex));
    assert_eq!(style.flex_direction, Some(FlexDirection::Column));
}
