// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gallery stories of every component.
//!
//! A story is a plain function that returns one state of a component as
//! an element. `examples/gallery.rs` shows all of them in a window, and
//! the visual tests render the same functions in light and dark, so the
//! gallery and the references cannot drift apart.
//!
//! Each component's owner writes a `STORIES` slice in a module next to
//! this one and names it in [`SOURCES`].

pub mod base_controls;
pub mod markdown;
pub mod modal;
pub mod select;
pub mod shortcut_recorder;
pub mod slider;

use gpui::{AnyElement, App, Context, Render, Subscription, Window, div, prelude::*};

use crate::theme::{Metrics, Theme};

/// One state of one component. `group` is the component, `name` the state.
#[derive(Clone, Copy)]
pub struct Story {
    pub group: &'static str,
    pub name: &'static str,
    pub render: fn(&mut Window, &mut App) -> AnyElement,
}

/// The story slices of all components, in the order the gallery shows
/// them.
pub const SOURCES: &[&[Story]] = &[
    slider::STORIES,
    markdown::STORIES,
    modal::STORIES,
    shortcut_recorder::STORIES,
    select::STORIES,
];

/// Every registered story.
pub fn stories() -> Vec<Story> {
    SOURCES
        .iter()
        .flat_map(|slice| slice.iter().copied())
        .collect()
}

/// The first `(group, name)` pair that appears twice. Two stories with the
/// same pair would share a name in the visual references.
pub fn first_duplicate(stories: &[Story]) -> Option<(&'static str, &'static str)> {
    stories.iter().enumerate().find_map(|(index, story)| {
        stories[..index]
            .iter()
            .any(|earlier| earlier.group == story.group && earlier.name == story.name)
            .then_some((story.group, story.name))
    })
}

/// The window content of the gallery example: every story under its
/// group and name. It follows the OS appearance like the app's windows.
pub struct Gallery {
    stories: Vec<Story>,
    _appearance: Subscription,
}

impl Gallery {
    pub fn new(stories: Vec<Story>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Theme::sync(window.appearance(), cx);
        let appearance = window.observe_window_appearance(|window, cx| {
            Theme::sync(window.appearance(), cx);
        });
        Self {
            stories,
            _appearance: appearance,
        }
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx);
        let colors = theme.colors;
        let caption = theme.metrics.text_xs;

        let mut page = div()
            .id("gallery")
            .debug_selector(|| "gallery".into())
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(Metrics::space(6.0))
            .p(Metrics::space(6.0))
            .bg(colors.surface)
            .font_family(theme.fonts.sans);

        // `stories` is copied out first: rendering a story needs the
        // window and the app, which `self` is borrowed from.
        for story in self.stories.clone() {
            let selector = format!("story-{}-{}", story.group, story.name);
            page = page.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Metrics::space(2.0))
                    .child(
                        div()
                            .text_size(caption.size)
                            .line_height(caption.line_height)
                            .text_color(colors.text_secondary)
                            .child(format!("{} / {}", story.group, story.name)),
                    )
                    .child(
                        div()
                            .debug_selector(move || selector)
                            .child((story.render)(window, cx)),
                    ),
            );
        }
        page
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, px};

    use super::*;

    fn story(group: &'static str, name: &'static str) -> Story {
        Story {
            group,
            name,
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
}
