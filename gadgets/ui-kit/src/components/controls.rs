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
use crate::{Actions, Icon, Key, Primitive, Size};

/// How tall a button is, and a small one.
pub const BUTTON_HEIGHT: f32 = 32.0;
pub const SMALL_BUTTON_HEIGHT: f32 = 24.0;

/// What a button looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonKind {
    /// A quiet action without a fill until the pointer is on it.
    Quiet,
    /// An action with a border, the plain button.
    #[default]
    Outline,
    /// An action on step 9 of a scale: `Filled(Accent)` for the one action
    /// a view suggests, `Filled(Danger)` for one that cannot be undone, and
    /// a dialog's confirm button in its tone.
    Filled(Scale),
    /// A second action beside a filled one, on the pale steps of a scale:
    /// step 3 as fill, step 7 as border and step 11 as text.
    Tinted(Scale),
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
    pub fn new(key: impl Into<Key>, label: impl Into<Line>, actions: Actions<A>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon: None,
            kind: ButtonKind::default(),
            size: ButtonSize::default(),
            actions,
            disabled: false,
        }
    }
}

/// The tree of `button`: an actionable around its label, whose fill
/// follows the pointer and the press, and which the host's focus ring
/// surrounds while it has the keyboard's focus.
pub fn button<A>(button: Button<A>) -> Primitive<A> {
    let (height, inset, text_size) = match button.size {
        ButtonSize::Regular => (BUTTON_HEIGHT, 12.0, TextSize::Base),
        ButtonSize::Small => (SMALL_BUTTON_HEIGHT, 10.0, TextSize::Sm),
    };
    // A filled button sits on step 9 of its scale and turns to step 10
    // under the pointer and the press. The danger fill keeps its colour.
    let filled = |scale: Scale| {
        let active = match scale {
            Scale::Danger => scale.step(Step::of(9)),
            _ => scale.step(Step::of(10)),
        };
        (
            Some(scale.step(Step::of(9))),
            active,
            active,
            Color::Clear,
            Color::Contrast(scale),
        )
    };
    // Steps 3 to 5 are the fills of an element at rest, under the pointer
    // and pressed, as a badge takes step 3 and its text step 11.
    let tinted = |scale: Scale| {
        (
            Some(scale.step(Step::of(3))),
            scale.step(Step::of(4)),
            scale.step(Step::of(5)),
            scale.step(Step::of(7)),
            scale.step(Step::of(11)),
        )
    };
    let (fill, hover, pressed, border, color) = match button.kind {
        ButtonKind::Filled(scale) => filled(scale),
        ButtonKind::Tinted(scale) => tinted(scale),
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
    let base = Style {
        fill,
        border: Some(border),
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
            focus_ring: true,
            ..Look::default()
        }
    };

    Primitive::from(ActionableProps {
        key: button.key,
        label: button.label,
        actions: button.actions,
        disabled: button.disabled,
        query_preview: None,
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
    pub icon: Option<Icon>,
    pub title: Line,
    pub description: Option<Line>,
    /// The key of the actionable the empty state then is, and its actions.
    pub actions: Option<(Key, Actions<A>)>,
}

impl<A> EmptyState<A> {
    /// An empty state reading `title`, without an icon, a hint or actions.
    pub fn new(title: impl Into<Line>) -> Self {
        Self {
            icon: None,
            title: title.into(),
            description: None,
            actions: None,
        }
    }
}

/// The tree of `empty`. With `actions` it is an actionable under their
/// key that marks its selection as a list entry does.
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
    let Some((key, actions)) = empty.actions else {
        return column;
    };
    Primitive::from(ActionableProps {
        key,
        label: empty.title,
        actions,
        disabled: false,
        query_preview: None,
        child: column,
    })
}

// =========================================================
// Dialog
// =========================================================

/// A dialog over the view: a question or a notice, what it is about, and
/// one or two buttons.
#[derive(Debug, Clone, PartialEq)]
pub struct Dialog<A> {
    pub key: Key,
    /// Colours the icon and fills the confirm button.
    pub tone: Scale,
    pub icon: Option<Icon>,
    pub title: Line,
    pub message: Option<Block>,
    /// The button Return runs.
    pub confirm: DialogAction<A>,
    /// The button Escape runs. Without it the dialog only informs, and
    /// Escape sends `confirm.message`.
    pub cancel: Option<DialogAction<A>>,
}

impl<A> Dialog<A> {
    /// A dialog in `tone` asking `title`, with only the confirm button.
    pub fn new(
        key: impl Into<Key>,
        tone: Scale,
        title: impl Into<Line>,
        confirm: DialogAction<A>,
    ) -> Self {
        Self {
            key: key.into(),
            tone,
            icon: None,
            title: title.into(),
            message: None,
            confirm,
            cancel: None,
        }
    }
}

/// A button of a dialog: what it reads and the message it sends.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogAction<A> {
    pub label: Line,
    pub message: A,
}

/// The tree of `dialog`: an overlay whose frame the host draws, holding
/// the icon on the left of the title and message, and the buttons
/// right-aligned below as one tab stop that takes the search field's
/// arrows.
pub fn dialog<A: Clone>(dialog: Dialog<A>) -> Primitive<A> {
    let Dialog {
        key,
        tone,
        icon,
        title,
        message,
        confirm,
        cancel,
    } = dialog;

    // Neither text is cut to one line: a long question wraps rather than
    // lose the name of what it is about.
    let wrapping = |text: Block, size, weight, color| {
        Primitive::from(TextProps {
            text,
            size,
            weight,
            color,
            align: TextAlign::Start,
            ..TextProps::default()
        })
    };
    let mut texts = vec![wrapping(
        Block::from(title.clone()),
        TextSize::Md,
        Weight::Semibold,
        Color::Text,
    )];
    texts.extend(
        message
            .map(|message| wrapping(message, TextSize::Sm, Weight::Regular, Color::TextSecondary)),
    );
    let mut texts = flex(Axis::Vertical, 6.0, texts);
    texts.layout.align = Align::Stretch;
    texts.sizing.grow = 1.0;
    texts.sizing.min.width = Size::Points(0.0);
    let head = match icon {
        Some(icon) => {
            let glyph = Primitive::from(IconProps {
                icon,
                size: IconSize::Lg,
                color: tone.step(Step::of(9)),
                color_in: Default::default(),
                label: None,
            });
            // A title without a message stands at the large icon's
            // middle; with a message the icon stays at the top, beside the
            // title.
            let lone_title = texts.children.len() == 1;
            let mut head = flex(Axis::Horizontal, 14.0, vec![glyph, Primitive::from(texts)]);
            head.layout.align = if lone_title {
                Align::Center
            } else {
                Align::Start
            };
            Primitive::from(head)
        }
        None => Primitive::from(texts),
    };

    // Escape answers as the cancel button does, or, in a dialog that only
    // informs, as its one button.
    let dismiss = cancel
        .as_ref()
        .map_or(&confirm.message, |cancel| &cancel.message)
        .clone();
    let action = |key: &str, kind, action: DialogAction<A>| {
        let actions = Actions::new().primary(action.label.as_str(), action.message);
        button(Button {
            kind,
            ..Button::new(key, action.label, actions)
        })
    };
    const CONFIRM: &str = "confirm";
    let mut buttons = Vec::new();
    buttons.extend(cancel.map(|cancel| action("cancel", ButtonKind::Outline, cancel)));
    buttons.push(action(CONFIRM, ButtonKind::Filled(tone), confirm));
    let mut row = flex(Axis::Horizontal, 8.0, buttons);
    row.layout.justify = Justify::End;
    row.layout.align = Align::Start;
    // The group starts on the confirm button, so Return runs it.
    let buttons = Primitive::from(TabgroupProps {
        key: "buttons".into(),
        active: true,
        initial: Some(CONFIRM.into()),
        child: Primitive::from(row),
    });

    // The overlay has no key of its own, so the body carries the dialog's.
    // A keyed wrapper around the overlay would be an in-flow child that
    // takes a gap in the gadget's layout.
    let mut body = flex(Axis::Vertical, 20.0, vec![head, buttons]);
    body.layout.align = Align::Stretch;
    body.key = Some(key);
    Primitive::from(OverlayProps {
        label: title,
        dismiss: Some(dismiss),
        child: Primitive::from(body),
    })
}
