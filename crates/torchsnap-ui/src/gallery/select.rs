// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of `Select` and `Popover`. An open list floats over what is
//! below it, so each open story reserves the room the list takes. The
//! sample texts are demo content, not strings of the product.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use super::Story;
use crate::controls::{Button, ButtonVariant, Select, SelectOption};
use crate::overlay::popover::Popover;
use crate::theme;

pub const STORIES: &[Story] = &[
    Story {
        group: "Select",
        name: "placeholder",
        render: placeholder,
    },
    Story {
        group: "Select",
        name: "selected",
        render: selected,
    },
    Story {
        group: "Select",
        name: "disabled",
        render: disabled,
    },
    Story {
        group: "Select",
        name: "open",
        render: open,
    },
    Story {
        group: "Select",
        name: "multi open",
        render: multi_open,
    },
    Story {
        group: "Select",
        name: "long list open",
        render: long_list_open,
    },
    Story {
        group: "Popover",
        name: "open",
        render: popover_open,
    },
];

fn levels() -> Vec<SelectOption> {
    vec![
        SelectOption::new("error", "Error"),
        SelectOption::new("warn", "Warning"),
        SelectOption::new("info", "Info"),
        SelectOption::new("debug", "Debug"),
    ]
}

fn placeholder(_: &mut Window, _: &mut App) -> AnyElement {
    Select::new("story-select-placeholder", "Level", levels(), None)
        .placeholder("Any level")
        .into_any_element()
}

fn selected(_: &mut Window, _: &mut App) -> AnyElement {
    Select::new(
        "story-select-selected",
        "Level",
        levels(),
        Some("warn".into()),
    )
    .into_any_element()
}

fn disabled(_: &mut Window, _: &mut App) -> AnyElement {
    Select::new(
        "story-select-disabled",
        "Level",
        levels(),
        Some("warn".into()),
    )
    .disabled(true)
    .into_any_element()
}

fn open(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .h(px(200.))
        .child(
            Select::new("story-select-open", "Level", levels(), Some("warn".into()))
                .default_open(true),
        )
        .into_any_element()
}

fn multi_open(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .h(px(200.))
        .child(
            Select::multi(
                "story-select-multi",
                "Levels",
                levels(),
                vec!["error".into(), "info".into()],
            )
            .default_open(true),
        )
        .into_any_element()
}

fn long_list_open(_: &mut Window, _: &mut App) -> AnyElement {
    let options = (1..=40)
        .map(|number| SelectOption::new(format!("gadget-{number}"), format!("Gadget {number}")))
        .collect();
    div()
        .h(px(280.))
        .child(
            Select::new(
                "story-select-long",
                "Gadget",
                options,
                Some("gadget-3".into()),
            )
            .default_open(true),
        )
        .into_any_element()
}

fn popover_open(_: &mut Window, cx: &mut App) -> AnyElement {
    let palette = theme::palette(cx);
    div()
        .h(px(140.))
        .child(
            Popover::new("story-popover")
                .open(true)
                .trigger(
                    Button::new("story-popover-trigger", "Options").variant(ButtonVariant::Outline),
                )
                .child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(palette.border)
                        .bg(palette.surface)
                        .shadow_md()
                        .text_size(px(13.))
                        .text_color(palette.text_primary)
                        .child("Anything can float here"),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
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
}
