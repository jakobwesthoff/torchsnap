// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{TestAppContext, px};

use super::*;
use crate::harness::{open_story, story_bounds};

fn story(group: &'static str, name: &'static str) -> Story {
    Story {
        group,
        name,
        size: None,
        tab_stops: 0,
        render: |_, _| div().h(px(40.)).into_any_element(),
    }
}

#[test]
fn the_registry_has_no_duplicate_stories() {
    assert_eq!(first_duplicate(&stories()), None);
}

#[test]
fn a_repeated_group_and_name_is_found() {
    let list = [story("Button", "default"), story("Switch", "default")];
    assert_eq!(first_duplicate(&list), None);
    let list = [
        story("Button", "default"),
        story("Switch", "default"),
        story("Button", "default"),
    ];
    assert_eq!(first_duplicate(&list), Some(("Button", "default")));
}

#[test]
fn the_registry_lists_every_component_group() {
    let groups: Vec<&str> = stories().iter().map(|story| story.group).collect();
    for expected in [
        "Theme",
        "Button",
        "Switch",
        "Filter pill",
        "Banner",
        "Section",
        "Row",
        "Stat row",
        "Sidebar",
        "Window chrome",
        "Disclosure",
        "Drop zone",
        "Tooltip",
        "Scroll view",
        "Virtual list",
        "Slider",
        "MarkdownView",
        "Modal",
        "ShortcutRecorder",
        "Select",
        "Popover",
        "Text field",
        "Shared states",
        "Section header",
        "Empty state",
    ] {
        assert!(groups.contains(&expected), "no story for {expected}");
    }
}

#[gpui::test]
fn every_registered_story_is_drawn_with_a_height(cx: &mut TestAppContext) {
    for story in stories() {
        let (group, name) = (story.group, story.name);
        let bounds = story_bounds(open_story(cx, story), &story)
            .unwrap_or_else(|| panic!("{group} / {name} is not drawn"));
        assert!(
            f32::from(bounds.size.height) > 0.0,
            "{group} / {name} is empty"
        );
    }
}
