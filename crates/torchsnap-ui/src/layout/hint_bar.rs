// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `HintBar`: a strip of key hints, each a combination of key caps
//! and the action it runs, or one error line in their place. Both forms
//! have the same height.

use crate::flex::h_flex;
use crate::text::label::ScaleStyled;
use gpui::{
    App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window, div, px, svg,
};
use torchsnap_ui_kit::tokens::TextSize;

use crate::a11y::{Accessible, Role};
use crate::controls::ShortcutKeys;
use crate::keys::Combo;
use crate::overlay::tooltip::Tooltip;
use crate::theme::{self, Metrics, Palette};

/// Hints stand on at most this many lines; the rest of a longer bar is
/// clipped.
const MAX_LINES: usize = 2;
/// Space between two lines of hints.
const LINE_GAP: f32 = 4.0;

/// One hint: the keys that run an action and the action's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintItem {
    /// The key combinations that run the action, drawn one after the
    /// other: "⌃D ⌃U Scroll".
    pub combos: Vec<Combo>,
    pub label: SharedString,
    /// What names the hint's element and debug selector below the bar's
    /// id, in place of its position, so a hint keeps its name while others
    /// come and go.
    slot: Option<usize>,
}

impl HintItem {
    pub fn new(combo: Combo, label: impl Into<SharedString>) -> Self {
        Self::keys(vec![combo], label)
    }

    /// A hint with several key combinations.
    pub fn keys(combos: Vec<Combo>, label: impl Into<SharedString>) -> Self {
        Self {
            combos,
            label: label.into(),
            slot: None,
        }
    }

    /// A second key that runs the action's counterpart, drawn after the
    /// first.
    #[must_use]
    pub fn also(mut self, combo: Combo) -> Self {
        self.combos.push(combo);
        self
    }

    /// Names the hint's element `<bar id>-<slot>`.
    #[must_use]
    pub fn slot(mut self, slot: usize) -> Self {
        self.slot = Some(slot);
        self
    }

    /// The keys and the label are drawn text no reader sees, so the group
    /// spells out both: "Return, Open".
    pub fn accessible(&self) -> Accessible {
        let keys: Vec<String> = self.combos.iter().map(Combo::spoken).collect();
        Accessible::labelled(
            Role::Group,
            format!("{}, {}", keys.join(" and "), self.label),
        )
    }
}

/// The whole bar as a status, so the hints of a newly selected entry are
/// announced when the selection moves.
pub fn hints_accessible<'a>(items: impl IntoIterator<Item = &'a HintItem>) -> Accessible {
    let label = items
        .into_iter()
        .map(|item| item.accessible().label.unwrap_or_default())
        .collect::<Vec<_>>()
        .join(". ");
    Accessible::labelled(Role::Status, label)
}

#[derive(IntoElement)]
pub struct HintBar {
    id: SharedString,
    content: Content,
}

enum Content {
    Hints {
        primary: Option<HintItem>,
        others: Vec<HintItem>,
    },
    Flow(Vec<HintItem>),
    Line(LineLevel, SharedString),
}

/// How much a line in place of the hints asks for attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineLevel {
    /// Something did not work; the whole line is red.
    Error,
    /// The user has to do something again; the icon is amber and the text
    /// reads like the rest of the window.
    Warning,
}

impl HintBar {
    /// A border, 10 pt of padding and one row of key caps.
    pub const HEIGHT: f32 = 1.0 + 10.0 + ShortcutKeys::HEIGHT + 10.0;

    /// The height of a flowing bar: a border, 8 pt of padding and
    /// [`MAX_LINES`] lines of key caps.
    pub const FLOW_HEIGHT: f32 = 1.0
        + 8.0
        + MAX_LINES as f32 * ShortcutKeys::HEIGHT
        + (MAX_LINES - 1) as f32 * LINE_GAP
        + 8.0;

    /// The bar's height with hints on [`MAX_LINES`] lines, which is the
    /// room a window reserves for it.
    pub const MAX_HEIGHT: f32 = 1.0
        + 10.0
        + MAX_LINES as f32 * ShortcutKeys::HEIGHT
        + (MAX_LINES - 1) as f32 * LINE_GAP
        + 10.0;

    /// The primary hint on the left, the other hints on the right. `id`
    /// names the bar (and the selector tests find it by) and prefixes the
    /// ids of its hints, so it must be unique in the window. The caller
    /// leaves out a bar with no hint at all.
    pub fn new(
        id: impl Into<SharedString>,
        primary: Option<HintItem>,
        others: Vec<HintItem>,
    ) -> Self {
        Self {
            id: id.into(),
            content: Content::Hints { primary, others },
        }
    }

    /// The hints in one flow from the left, which wraps onto a second line
    /// when the bar is narrow. The bar is [`HintBar::FLOW_HEIGHT`] high
    /// whatever the hints, so what sits above it does not move when hints
    /// come and go.
    pub fn flow(id: impl Into<SharedString>, items: Vec<HintItem>) -> Self {
        Self {
            id: id.into(),
            content: Content::Flow(items),
        }
    }

    /// One red line, cut to the bar's width, with the whole message as a
    /// tooltip.
    pub fn error(id: impl Into<SharedString>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            content: Content::Line(LineLevel::Error, message.into()),
        }
    }

    /// One line with an amber warning icon, cut to the bar's width, with
    /// the whole message as a tooltip.
    pub fn warning(id: impl Into<SharedString>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            content: Content::Line(LineLevel::Warning, message.into()),
        }
    }
}

impl RenderOnce for HintBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let metrics = theme::metrics(cx);
        match self.content {
            Content::Hints { primary, others } => {
                hints_bar(&self.id, primary, others, &palette, &metrics).into_any_element()
            }
            Content::Flow(items) => {
                flow_bar(&self.id, items, &palette, &metrics).into_any_element()
            }
            Content::Line(level, message) => {
                line_bar(&self.id, level, message, &palette, &metrics).into_any_element()
            }
        }
    }
}

/// Primary hint left, the other hints right.
///
/// When the hints are wider than the bar, the right group moves onto a
/// second line, and a group wider than the bar wraps hint by hint. The bar
/// grows by that line.
fn hints_bar(
    id: &SharedString,
    primary: Option<HintItem>,
    others: Vec<HintItem>,
    palette: &Palette,
    metrics: &Metrics,
) -> Stateful<Div> {
    let selector = id.to_string();
    hints_accessible(primary.iter().chain(&others))
        .apply(div().id(ElementId::from(id.clone())))
        .debug_selector(move || selector)
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(16.))
        .gap_y(px(LINE_GAP))
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .max_h(px(HintBar::MAX_HEIGHT))
        .overflow_hidden()
        .children(primary.map(|item| {
            hint(
                format!("{id}-primary").into(),
                item,
                palette,
                metrics,
                Label::Cut,
            )
        }))
        // `ml_auto` keeps the group on the right, also when it stands on a
        // line of its own or there is no primary hint.
        .child(
            div()
                .ml_auto()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap_x(px(16.))
                .gap_y(px(LINE_GAP))
                .children(others.into_iter().enumerate().map(|(index, item)| {
                    hint(
                        format!("{id}-{index}").into(),
                        item,
                        palette,
                        metrics,
                        Label::Cut,
                    )
                })),
        )
}

/// The hints in one wrapping flow, in a bar of a fixed height.
fn flow_bar(
    id: &SharedString,
    items: Vec<HintItem>,
    palette: &Palette,
    metrics: &Metrics,
) -> Stateful<Div> {
    let selector = id.to_string();
    hints_accessible(&items)
        .apply(div().id(ElementId::from(id.clone())))
        .debug_selector(move || selector)
        .flex()
        .flex_wrap()
        .flex_none()
        .items_center()
        .content_center()
        .gap_x(px(16.))
        .gap_y(px(LINE_GAP))
        .h(px(HintBar::FLOW_HEIGHT))
        .overflow_hidden()
        .px(px(12.))
        .border_t_1()
        .border_color(palette.border)
        .children(items.into_iter().enumerate().map(|(index, item)| {
            let slot = item.slot.unwrap_or(index);
            hint(
                format!("{id}-{slot}").into(),
                item,
                palette,
                metrics,
                Label::Plain,
            )
        }))
}

/// How a hint's label sits next to its key caps.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Label {
    /// On a line of the type scale, and cut when wider than the whole bar.
    Cut,
    /// As the text of the flowing bar draws it: in the size of the scale
    /// on the line height the surroundings give, and never cut.
    Plain,
}

fn hint(
    id: SharedString,
    item: HintItem,
    palette: &Palette,
    metrics: &Metrics,
    label: Label,
) -> impl IntoElement {
    let selector = id.to_string();
    let row = item
        .accessible()
        .apply(div().id(ElementId::from(id)))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_color(palette.text_muted)
        .max_w_full()
        .debug_selector(move || selector)
        .children(
            item.combos
                .iter()
                .map(|combo| div().flex_none().child(ShortcutKeys::new(combo.caps()))),
        );
    match label {
        // A label wider than the whole bar is the one case that is cut.
        Label::Cut => row
            .text_scale(TextSize::Sm, metrics)
            .child(div().min_w_0().truncate().child(item.label)),
        Label::Plain => row.text_scale_size(TextSize::Sm, metrics).child(item.label),
    }
}

/// The line is cut to one row, so the label carries the whole message for
/// assistive technology. An error interrupts as an alert; a warning waits
/// its turn as a status.
fn line_accessible(level: LineLevel, message: &SharedString) -> Accessible {
    let role = match level {
        LineLevel::Error => Role::Alert,
        LineLevel::Warning => Role::Status,
    };
    Accessible::labelled(role, message.clone())
}

/// The colours of the icon and the text of a line.
fn line_colours(level: LineLevel, palette: &Palette) -> (gpui::Hsla, gpui::Hsla) {
    match level {
        LineLevel::Error => (palette.error_text, palette.error_text),
        LineLevel::Warning => (palette.warning, palette.text_primary),
    }
}

/// A border and padding around one 20 pt line, as high as the key caps.
fn line_bar(
    id: &SharedString,
    level: LineLevel,
    message: SharedString,
    palette: &Palette,
    metrics: &Metrics,
) -> Div {
    let (icon, text) = line_colours(level, palette);
    let part = match level {
        LineLevel::Error => "error",
        LineLevel::Warning => "warning",
    };
    h_flex()
        .items_center()
        .gap(px(6.))
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .text_scale_size(TextSize::Sm, metrics)
        .line_height(px(20.))
        .text_color(text)
        .child(
            svg()
                .path("heroicons/exclamation-triangle.svg")
                .size(px(16.))
                .flex_none()
                .text_color(icon),
        )
        // The line is cut to one row, so the tooltip carries the whole
        // message.
        .child(
            line_accessible(level, &message)
                .apply(div().id(ElementId::from(SharedString::from(format!("{id}-{part}")))))
                .flex_1()
                .min_w_0()
                .truncate()
                .tooltip(Tooltip::text(message.clone()))
                .child(message),
        )
}

#[cfg(test)]
#[path = "hint_bar_tests.rs"]
mod tests;
