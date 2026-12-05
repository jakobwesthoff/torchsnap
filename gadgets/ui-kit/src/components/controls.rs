// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a user acts on: a button, the empty state of a list, and the
//! frame of a dialog with its buttons.

use super::frames::selection_edge;
use super::list_entry::ENTRY_ICON_BOX;
use super::{fixed, flex, line_text, padding};
use crate::primitives::{ActionableProps, IconProps, OverlayProps, TabgroupProps, TextProps};
use crate::text::{Block, Line};
use crate::tokens::{
    Align, Axis, Color, IconSize, Justify, Look, Radius, Scale, Step, Style, TextAlign, TextSize,
    Weight,
};
use crate::{Actions, Edges, Icon, Key, Primitive, Size};

/// How tall a button is, and a small one.
pub const BUTTON_HEIGHT: f32 = 32.0;
pub const SMALL_BUTTON_HEIGHT: f32 = 24.0;

/// What a button looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonKind {
    /// The one action a view suggests: on the accent.
    Primary,
    /// An action that cannot be undone: on the danger colour.
    Destructive,
    /// A quiet action without a fill until the pointer is on it.
    Quiet,
    /// An action with a border, the plain button.
    #[default]
    Outline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonSize {
    #[default]
    Regular,
    Small,
}

/// A button. `key` names it among its siblings; `actions` say what it
/// runs, its primary action on a click or Return.
#[derive(Debug, Clone, PartialEq)]
pub struct Button<A> {
    pub key: Key,
    pub label: Line,
    pub icon: Option<Icon>,
    pub kind: ButtonKind,
    pub size: ButtonSize,
    pub actions: Actions<A>,
    pub disabled: bool,
}

impl<A> Button<A> {
    /// An outline button of the regular size reading `label`.
    pub fn new(key: impl Into<Key>, label: Line, actions: Actions<A>) -> Self {
        Self {
            key: key.into(),
            label,
            icon: None,
            kind: ButtonKind::default(),
            size: ButtonSize::default(),
            actions,
            disabled: false,
        }
    }
}

/// The tree of `button`: an actionable around its label, whose fill
/// follows the pointer and the press, and whose border turns to the accent
/// while it has the keyboard's focus.
pub fn button<A>(button: Button<A>) -> Primitive<A> {
    let (height, inset, text_size) = match button.size {
        ButtonSize::Regular => (BUTTON_HEIGHT, 12.0, TextSize::Base),
        ButtonSize::Small => (SMALL_BUTTON_HEIGHT, 10.0, TextSize::Sm),
    };
    let (fill, hover, pressed, border, color) = match button.kind {
        ButtonKind::Primary => (
            Some(Color::Accent(Step::of(9))),
            Color::Accent(Step::of(10)),
            Color::Accent(Step::of(10)),
            Color::Clear,
            Color::Contrast(Scale::Accent),
        ),
        // The danger fill keeps its colour under the pointer and the press.
        ButtonKind::Destructive => (
            Some(Color::Danger(Step::of(9))),
            Color::Danger(Step::of(9)),
            Color::Danger(Step::of(9)),
            Color::Clear,
            Color::Contrast(Scale::Accent),
        ),
        ButtonKind::Quiet => (
            None,
            Color::Hover,
            Color::Active,
            Color::Clear,
            Color::TextSecondary,
        ),
        ButtonKind::Outline => (
            None,
            Color::Hover,
            Color::Active,
            Color::Border,
            Color::Text,
        ),
    };
    let mut children = Vec::new();
    if let Some(icon) = button.icon {
        children.push(Primitive::from(IconProps {
            icon,
            size: IconSize::Sm,
            color,
            color_in: Default::default(),
            label: None,
        }));
    }
    children.push(line_text(&button.label, text_size, Weight::Medium, color));

    let mut frame = flex(Axis::Horizontal, 6.0, children);
    frame.layout.justify = Justify::Center;
    frame.layout.padding = padding(inset, inset, 0.0, 0.0);
    frame.sizing = fixed(Size::Auto, Size::Points(height));
    let edges = |border| Edges::all(Some(border));
    let base = Style {
        fill,
        border: edges(border),
        radius: Some(Radius::Md),
        ..Style::default()
    };
    let in_state = |fill| {
        Some(Style {
            fill: Some(fill),
            ..Style::default()
        })
    };
    frame.look = if button.disabled {
        Look {
            base,
            ..Look::default()
        }
    } else {
        Look {
            base,
            hover: in_state(hover),
            pressed: in_state(pressed),
            focused: Some(Style {
                border: edges(Color::Accent(Step::of(9))),
                ..Style::default()
            }),
            ..Look::default()
        }
    };

    Primitive::from(ActionableProps {
        key: button.key,
        label: button.label,
        actions: button.actions,
        disabled: button.disabled,
        child: Primitive::from(frame),
    })
}

// =========================================================
// Empty state
// =========================================================

/// What a list shows when it has nothing: an icon, a title and a hint,
/// and an action that runs on Return.
#[derive(Debug, Clone, PartialEq)]
pub struct EmptyState<A> {
    pub key: Key,
    pub icon: Option<Icon>,
    pub title: Line,
    pub description: Option<Line>,
    pub actions: Actions<A>,
}

/// The tree of `empty`. With actions it is an actionable that marks its
/// selection as a list entry does.
pub fn empty_state<A>(empty: EmptyState<A>) -> Primitive<A> {
    let mut children = Vec::new();
    if let Some(icon) = empty.icon {
        let glyph = Primitive::from(IconProps {
            icon,
            size: IconSize::Lg,
            color: Color::Text,
            color_in: Default::default(),
            label: None,
        });
        let mut frame = flex(Axis::Horizontal, 0.0, vec![glyph]);
        frame.layout.justify = Justify::Center;
        frame.sizing = fixed(Size::Points(ENTRY_ICON_BOX), Size::Points(ENTRY_ICON_BOX));
        children.push(Primitive::from(frame));
    }
    children.push(line_text(
        &empty.title,
        TextSize::Base,
        Weight::Semibold,
        Color::Text,
    ));
    if let Some(description) = &empty.description {
        children.push(Primitive::from(TextProps {
            text: Block::from(description.clone()),
            size: TextSize::Sm,
            color: Color::TextSecondary,
            align: TextAlign::Center,
            ..TextProps::default()
        }));
    }
    let mut column = flex(Axis::Vertical, 8.0, children);
    column.layout.padding = padding(18.0, 20.0, 24.0, 24.0);
    column.look = selection_edge();
    let column = Primitive::from(column);
    if empty.actions.is_empty() {
        return column;
    }
    Primitive::from(ActionableProps {
        key: empty.key,
        label: empty.title,
        actions: empty.actions,
        disabled: false,
        child: column,
    })
}

// =========================================================
// Dialog
// =========================================================

/// A dialog over the view: a question, what it is about, and its buttons.
/// `dismiss` runs when the user closes it without a button, with Escape.
#[derive(Debug, Clone, PartialEq)]
pub struct Dialog<A> {
    pub title: Line,
    pub body: Option<Primitive<A>>,
    /// The buttons from the left; the last is the one the dialog is for.
    pub buttons: Vec<Button<A>>,
    pub dismiss: Option<A>,
}

/// The tree of `dialog`: an overlay whose frame the host draws, holding
/// the title, the body and the buttons at the end as one tab stop that
/// takes the search field's arrows.
pub fn dialog<A>(dialog: Dialog<A>) -> Primitive<A> {
    let mut children = vec![line_text(
        &dialog.title,
        TextSize::Lg,
        Weight::Semibold,
        Color::Text,
    )];
    children.extend(dialog.body);
    if !dialog.buttons.is_empty() {
        let buttons = dialog.buttons.into_iter().map(button).collect();
        let mut row = flex(Axis::Horizontal, 8.0, buttons);
        row.layout.justify = Justify::End;
        row.layout.padding = padding(0.0, 0.0, 4.0, 0.0);
        children.push(Primitive::from(TabgroupProps {
            key: "buttons".into(),
            active: true,
            child: Primitive::from(row),
        }));
    }
    let mut column = flex(Axis::Vertical, 12.0, children);
    column.layout.align = Align::Stretch;
    Primitive::from(OverlayProps {
        label: dialog.title,
        dismiss: dialog.dismiss,
        child: Primitive::from(column),
    })
}
