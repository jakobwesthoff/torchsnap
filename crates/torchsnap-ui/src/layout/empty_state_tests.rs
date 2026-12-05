// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, TestAppContext};

use super::*;
use crate::a11y::{Accessible, Role};
use crate::icon::Icon;
use crate::test_support::laid_out_height;
use crate::traits::Selectable;

#[test]
fn an_empty_state_is_an_option_named_by_its_title() {
    let empty = EmptyState::new("empty", "No calculations yet");
    assert_eq!(
        empty.accessible(),
        Accessible::labelled(Role::ListBoxOption, "No calculations yet").selected(false)
    );
}

#[test]
fn the_description_is_read_after_the_title() {
    let empty =
        EmptyState::new("empty", "No calculations yet").description("Copied results show up here");
    assert_eq!(
        empty.accessible(),
        Accessible::labelled(Role::ListBoxOption, "No calculations yet")
            .described("Copied results show up here")
            .selected(false)
    );
}

#[test]
fn a_selected_empty_state_is_reported_selected() {
    let empty = EmptyState::new("empty", "No matches").selected(true);
    assert!(empty.is_selected());
    assert_eq!(empty.accessible().selected, Some(true));
}

#[gpui::test]
fn an_empty_state_grows_with_its_description_and_icon(cx: &mut TestAppContext) {
    let title_only = laid_out_height(cx, || {
        EmptyState::new("empty", "No matches").into_any_element()
    });
    let full = laid_out_height(cx, || {
        EmptyState::new("empty", "No calculations yet")
            .description("Copied results show up here")
            .icon(Icon::fallback().list_box())
            .into_any_element()
    });
    assert!(title_only > 0.0);
    assert!(full > title_only, "{full} against {title_only}");
}
