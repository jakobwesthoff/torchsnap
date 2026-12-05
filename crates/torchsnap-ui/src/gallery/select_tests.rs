// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::gallery::Gallery;

#[gpui::test]
fn every_story_is_drawn_and_the_open_ones_show_their_list(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|window, cx| Gallery::new(STORIES.to_vec(), window, cx));
    cx.run_until_parked();
    for story in STORIES {
        // `debug_bounds` takes a `'static` name; a test may leak one.
        let selector: &'static str =
            Box::leak(format!("story-{}-{}", story.group, story.name).into_boxed_str());
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    assert!(cx.debug_bounds("popover-content").is_some());
}
