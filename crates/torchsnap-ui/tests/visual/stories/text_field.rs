// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the `TextField`. The sample texts are demo content, not
//! strings of the product.

use gpui::{
    AnyElement, App, EntityInputHandler, Focusable, IntoElement, ParentElement, SharedString,
    Styled, Window, div, px,
};

use super::Story;
use torchsnap_ui::focus_ring::{Placement, focus_ring};
use torchsnap_ui::text::text_field::TextField;
use torchsnap_ui::theme;

/// The frame a text field sits in, as on a settings page.
const FRAME_WIDTH: f32 = 220.0;
const FRAME_HEIGHT: f32 = 28.0;
const FRAME_RADIUS: f32 = 6.0;

pub const STORIES: &[Story] = &[
    Story::new("Text field", "empty with placeholder", empty),
    Story::new("Text field", "with text", with_text),
    Story::new("Text field", "disabled", disabled),
    Story::new("Text field", "focused", focused),
    Story::new("Text field", "keyboard focus", keyboard_focused).focus_tab(1),
    Story::new("Text field", "masked with text", masked),
    Story::new("Text field", "with selection", selected),
    Story::new("Text field", "masked with selection", masked_selected),
    Story::new("Text field", "composing", composing),
];

/// How a story's field starts. The field is an entity, so it lives in
/// keyed window state and keeps its text from one frame to the next.
struct Setup {
    id: &'static str,
    text: &'static str,
    placeholder: &'static str,
    disabled: bool,
    focused: bool,
    masked: bool,
    /// Selects all of `text`.
    selected: bool,
    /// An uncommitted input method composition after `text`.
    composing: Option<&'static str>,
}

impl Setup {
    /// A field with `text` that is not disabled, focused, masked, selected
    /// or composing.
    const fn plain(id: &'static str, text: &'static str) -> Self {
        Self {
            id,
            text,
            placeholder: "Search gadgets",
            disabled: false,
            focused: false,
            masked: false,
            selected: false,
            composing: None,
        }
    }
}

fn field(setup: Setup, window: &mut Window, cx: &mut App) -> AnyElement {
    let field = window.use_keyed_state(SharedString::from(setup.id), cx, |window, cx| {
        let mut field = TextField::new(setup.id, "Search", window, cx);
        field.set_placeholder(setup.placeholder, cx);
        field.set_text(setup.text, window, cx);
        field.set_disabled(setup.disabled, cx);
        field.set_masked(setup.masked, cx);
        if setup.selected {
            field.select_all(window, cx);
        }
        if let Some(composition) = setup.composing {
            // The call the input method makes for each step of a
            // composition: the text is marked and painted underlined.
            field.replace_and_mark_text_in_range(None, composition, None, window, cx);
        }
        if setup.focused {
            window.focus(&field.focus_handle(cx), cx);
        }
        field
    });
    // The field has no look of its own: its owner draws the frame and the
    // focus ring round it, as a settings page does.
    let palette = theme::palette(cx);
    let handle = field.focus_handle(cx);
    div()
        .w(px(FRAME_WIDTH))
        .h(px(FRAME_HEIGHT))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(FRAME_RADIUS))
        .border_1()
        .border_color(palette.border_input)
        .bg(palette.surface)
        .text_size(px(13.))
        .text_color(palette.text_primary)
        .child(field)
        .child(focus_ring(
            &handle,
            FRAME_RADIUS,
            Placement::bordered(1.),
            cx,
        ))
        .into_any_element()
}

fn empty(window: &mut Window, cx: &mut App) -> AnyElement {
    field(Setup::plain("story-text-field-empty", ""), window, cx)
}

fn with_text(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup::plain("story-text-field-text", "calculator"),
        window,
        cx,
    )
}

fn disabled(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            disabled: true,
            ..Setup::plain("story-text-field-disabled", "calculator")
        },
        window,
        cx,
    )
}

fn keyboard_focused(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup::plain("story-text-field-keyboard", "calculator"),
        window,
        cx,
    )
}

/// The cursor blinks while a field has focus, so this story's reference
/// shows the cursor only if the blink timer has not fired yet.
fn focused(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            focused: true,
            ..Setup::plain("story-text-field-focused", "calculator")
        },
        window,
        cx,
    )
}

/// A secret shows as bullets, one per character.
fn masked(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            masked: true,
            ..Setup::plain("story-text-field-masked", "hunter2")
        },
        window,
        cx,
    )
}

/// A selection paints without focus and hides the cursor, so the story
/// does not depend on the blink.
fn selected(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            selected: true,
            ..Setup::plain("story-text-field-selected", "calculator")
        },
        window,
        cx,
    )
}

fn masked_selected(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            masked: true,
            selected: true,
            ..Setup::plain("story-text-field-masked-selected", "hunter2")
        },
        window,
        cx,
    )
}

fn composing(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            composing: Some("ka"),
            ..Setup::plain("story-text-field-composing", "calc")
        },
        window,
        cx,
    )
}
