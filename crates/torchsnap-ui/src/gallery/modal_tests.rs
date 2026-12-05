// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::gallery::Gallery;

#[gpui::test]
fn every_modal_story_draws_its_card_inside_the_story(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|window, cx| Gallery::new(STORIES.to_vec(), window, cx));
    for selector in [
        "story-Modal-confirm",
        "story-Modal-destructive",
        "story-Modal-primary disabled",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"));
        assert_eq!(f32::from(bounds.size.height), 300.0);
    }
    assert!(cx.debug_bounds("modal-card").is_some());
}
