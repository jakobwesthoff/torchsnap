// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{TestAppContext, px};

use super::*;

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
    let list = stories();
    let (_, cx) = cx.add_window_view(|window, cx| Gallery::new(list.clone(), window, cx));
    for story in list {
        // `debug_bounds` wants a `'static` selector. A test run may leak it.
        let selector: &'static str =
            Box::leak(format!("story-{}-{}", story.group, story.name).into_boxed_str());
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"));
        assert!(f32::from(bounds.size.height) > 0.0, "{selector} is empty");
    }
}

#[gpui::test]
fn every_story_is_drawn_under_its_name(cx: &mut TestAppContext) {
    let list = vec![story("Button", "default"), story("Switch", "on")];
    let (_, cx) = cx.add_window_view(|window, cx| Gallery::new(list, window, cx));
    for selector in ["story-Button-default", "story-Switch-on"] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"));
        assert_eq!(f32::from(bounds.size.height), 40.0);
    }
}

#[gpui::test]
fn an_empty_gallery_draws_nothing(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|window, cx| Gallery::new(Vec::new(), window, cx));
    assert!(cx.debug_bounds("gallery").is_some());
    assert!(cx.debug_bounds("story-Button-default").is_none());
}

#[gpui::test]
fn the_gallery_installs_the_window_appearance(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|window, cx| Gallery::new(Vec::new(), window, cx));
    cx.update(|_, cx| assert_eq!(Theme::of(cx).appearance, crate::theme::Appearance::Light));
}
