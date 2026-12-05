// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, TestAppContext};

use super::*;
use crate::a11y::Role;
use crate::test_support::laid_out_height;

#[gpui::test]
fn a_section_header_is_28_points_high(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        SectionHeader::new("header", "Yesterday").into_any_element()
    });
    assert_eq!(height, SectionHeader::HEIGHT);
    assert_eq!(SectionHeader::HEIGHT, 28.0);
}

/// The caller names the group around the section's rows with the
/// title, so the header itself stays out of what a reader walks and
/// the title is heard once, on entering the group.
#[test]
fn the_header_is_left_to_the_group_it_names() {
    let header = SectionHeader::new("header", "Yesterday");
    let accessible = header.accessible();
    assert!(accessible.hidden);
    assert_eq!(SectionHeader::group("Yesterday").role, Role::Group);
    assert_eq!(
        SectionHeader::group("Yesterday").label.as_deref(),
        Some("Yesterday")
    );
}
