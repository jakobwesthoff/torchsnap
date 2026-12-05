// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::harness::{open_story, story_bounds};

#[gpui::test]
fn every_story_is_drawn_and_the_open_ones_show_their_list(cx: &mut TestAppContext) {
    for story in STORIES {
        let cx = open_story(cx, *story);
        cx.run_until_parked();
        assert!(
            story_bounds(cx, story).is_some(),
            "{} / {}",
            story.group,
            story.name
        );
        let is_open = story.name.ends_with("open");
        assert_eq!(
            cx.debug_bounds("popover-content").is_some(),
            is_open,
            "{} / {}",
            story.group,
            story.name
        );
    }
}
