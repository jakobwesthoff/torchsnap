// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::harness::{open_story, story_bounds};

#[gpui::test]
fn every_modal_story_draws_its_card_inside_the_story(cx: &mut TestAppContext) {
    for story in STORIES {
        let cx = open_story(cx, *story);
        let bounds = story_bounds(cx, story).expect("the story is drawn");
        assert_eq!(f32::from(bounds.size.height), 300.0, "{}", story.name);
        assert!(cx.debug_bounds("modal-card").is_some(), "{}", story.name);
    }
}
