// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gallery stories of every component.
//!
//! A story is a plain function that returns one state of a component as
//! an element. `examples/gallery.rs` shows all of them in a window, and
//! the visual tests (`tests/visual.rs`) render every registered story in
//! light and dark, so the gallery and the references cannot drift apart.
//!
//! # Adding stories
//!
//! 1. Write a `STORIES` slice in a module next to this one, or in the
//!    module of the existing group of components:
//!    `pub const STORIES: &[Story] = &[Story::new("Button", "primary",
//!    primary)]`. `group` names the component, `name` the state. Both
//!    stay stable, since the references are named after them.
//! 2. Name the module's slice in [`SOURCES`], in the order the gallery
//!    shows it.
//! 3. Run `just test-visual-update`, look at the new PNGs in
//!    `tests/references/` and commit them with the story.
//!
//! A story is built each time the gallery redraws, so state that must
//! survive a frame (an entity, a scroll position) lives in keyed window
//! state, not in the story function. The visual window leaves
//! [`DEFAULT_SIZE`] points for the story, plus 16 points of padding on
//! each side. A story that needs more room gives its size with
//! [`Story::sized`]. A story that shows keyboard focus on a control gives
//! the tab stop with [`Story::focus_tab`]; only the visual window moves
//! focus, so the gallery example shows that story unfocused.

pub mod base_controls;
pub mod columns;
pub mod containers;
pub mod layout;
pub mod list;
pub mod list_states;
pub mod loading;
pub mod markdown;
pub mod modal;
pub mod scroll;
pub mod select;
pub mod shared_states;
pub mod shortcut_recorder;
pub mod slider;
pub mod text_field;
pub mod theme;

use gpui::{AnyElement, App, Context, Render, Subscription, Window, div, prelude::*};

use crate::theme::{Metrics, Theme};

/// One state of one component. `group` is the component, `name` the state.
#[derive(Clone, Copy)]
pub struct Story {
    pub group: &'static str,
    pub name: &'static str,
    /// The visual window's width and height in points, around the padding.
    /// `None` takes [`DEFAULT_SIZE`].
    pub size: Option<(f32, f32)>,
    /// How many tab stops the visual window moves focus along, by keyboard,
    /// before it captures the story. Zero leaves the story unfocused.
    /// The gallery example does not move focus, so it shows the story
    /// unfocused.
    pub tab_stops: usize,
    pub render: fn(&mut Window, &mut App) -> AnyElement,
}

/// The visual window of a story that gives no size: room for one control
/// with its shadow and focus ring.
pub const DEFAULT_SIZE: (f32, f32) = (360.0, 96.0);

/// Sample text in the theme's primary text colour. Plain text in a story
/// would paint black, which vanishes on the dark card.
pub fn sample_text(text: &'static str, cx: &App) -> gpui::Div {
    div()
        .text_color(crate::theme::palette(cx).text_primary)
        .child(text)
}

impl Story {
    pub const fn new(
        group: &'static str,
        name: &'static str,
        render: fn(&mut Window, &mut App) -> AnyElement,
    ) -> Self {
        Self {
            group,
            name,
            size: None,
            tab_stops: 0,
            render,
        }
    }

    /// The story with keyboard focus on its `tab_stops`th tab stop, so a
    /// control shows its focus ring. A ring is drawn only for keyboard
    /// focus, which a story cannot request from its own render function.
    #[must_use]
    pub const fn focus_tab(mut self, tab_stops: usize) -> Self {
        self.tab_stops = tab_stops;
        self
    }

    /// The story in a visual window of `width` by `height` points.
    #[must_use]
    pub const fn sized(mut self, width: f32, height: f32) -> Self {
        self.size = Some((width, height));
        self
    }

    /// The size of the story's visual window.
    pub fn window_size(&self) -> (f32, f32) {
        self.size.unwrap_or(DEFAULT_SIZE)
    }
}

/// The story slices of all components, in the order the gallery shows
/// them.
pub const SOURCES: &[&[Story]] = &[
    theme::STORIES,
    base_controls::STORIES,
    layout::STORIES,
    containers::STORIES,
    scroll::STORIES,
    columns::STORIES,
    slider::STORIES,
    markdown::STORIES,
    modal::STORIES,
    shortcut_recorder::STORIES,
    list::STORIES,
    list_states::STORIES,
    loading::STORIES,
    select::STORIES,
    text_field::STORIES,
    shared_states::STORIES,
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

        let mut page = crate::theme::window_root(cx)
            .id("gallery")
            .debug_selector(|| "gallery".into())
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(Metrics::space(6.0))
            .p(Metrics::space(6.0))
            .bg(colors.surface);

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
}
