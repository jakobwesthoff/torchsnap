// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the `TextField`. The sample texts are demo content, not
//! strings of the product.

use gpui::{
    AnyElement, App, Focusable, IntoElement, ParentElement, SharedString, Styled, Window, div,
};

use super::Story;
use crate::text::text_field::TextField;
use crate::theme;

pub const STORIES: &[Story] = &[
    Story::new("Text field", "empty with placeholder", empty),
    Story::new("Text field", "with text", with_text),
    Story::new("Text field", "disabled", disabled),
    Story::new("Text field", "focused", focused),
];

/// How a story's field starts. The field is an entity, so it lives in
/// keyed window state and keeps its text from one frame to the next.
struct Setup {
    id: &'static str,
    text: &'static str,
    placeholder: &'static str,
    disabled: bool,
    focused: bool,
}

fn field(setup: Setup, window: &mut Window, cx: &mut App) -> AnyElement {
    let field = window.use_keyed_state(SharedString::from(setup.id), cx, |window, cx| {
        let mut field = TextField::new(setup.id, "Search", window, cx);
        field.set_placeholder(setup.placeholder, cx);
        field.set_text(setup.text, window, cx);
        field.set_disabled(setup.disabled, cx);
        if setup.focused {
            window.focus(&field.focus_handle(cx), cx);
        }
        field
    });
    // The field paints in the text colour it inherits, as it does inside a
    // component that owns the field's look.
    div()
        .text_color(theme::palette(cx).text_primary)
        .child(field)
        .into_any_element()
}

fn empty(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            id: "story-text-field-empty",
            text: "",
            placeholder: "Search gadgets",
            disabled: false,
            focused: false,
        },
        window,
        cx,
    )
}

fn with_text(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            id: "story-text-field-text",
            text: "calculator",
            placeholder: "Search gadgets",
            disabled: false,
            focused: false,
        },
        window,
        cx,
    )
}

fn disabled(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            id: "story-text-field-disabled",
            text: "calculator",
            placeholder: "Search gadgets",
            disabled: true,
            focused: false,
        },
        window,
        cx,
    )
}

/// The cursor blinks while a field has focus, so this story's reference
/// shows the cursor only if the blink timer has not fired yet.
fn focused(window: &mut Window, cx: &mut App) -> AnyElement {
    field(
        Setup {
            id: "story-text-field-focused",
            text: "calculator",
            placeholder: "Search gadgets",
            disabled: false,
            focused: true,
        },
        window,
        cx,
    )
}
