// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Select` control: a button that opens a list of options in a
//! popover. One option is chosen at a time, or several in multi mode,
//! where each row carries a checkbox and the list stays open.
//!
//! Focus stays on the button while the list is open. Arrow keys move a
//! highlight through the rows, Enter or Space chooses the highlighted
//! one, Escape and a click outside close the list. The open flag, the
//! highlight and the list's scroll position live in keyed window state
//! under the control's id. The chosen values belong to the caller, who
//! passes them in and hears about each change.

use crate::text::label::ScaleStyled;
use std::rc::Rc;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, ClickEvent, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, px, svg, transparent_black,
};

use crate::a11y::{Accessible, Role};
use crate::focus_ring::{Placement, focus_ring};
use crate::overlay::popover::Popover;
use crate::scroll::{ScrollView, child_id};
use crate::theme;
use crate::traits::Disableable;

use super::check_box::check_box;
use super::interaction::DISABLED_OPACITY;

/// One choice: the value that is reported and the text shown for it.
#[derive(Debug, Clone, PartialEq)]
pub struct SelectOption {
    pub value: SharedString,
    pub label: SharedString,
    /// A colour dot drawn before the label in the open list, which lets
    /// a reader follow the option's meaning elsewhere on the screen.
    pub dot: Option<gpui::Hsla>,
}

impl SelectOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            dot: None,
        }
    }

    #[must_use]
    pub fn dot(mut self, color: gpui::Hsla) -> Self {
        self.dot = Some(color);
        self
    }
}

// =========================================================
// Pure logic: highlight movement, multi-selection, trigger text
// =========================================================

/// A key that moves the highlight of the open list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HighlightMove {
    Previous,
    Next,
    First,
    Last,
}

/// The highlighted row after `step`, in a list of `len` rows. The
/// highlight stops at both ends instead of wrapping, like a native menu.
pub(crate) fn step(current: usize, len: usize, step: HighlightMove) -> usize {
    let Some(last) = len.checked_sub(1) else {
        return 0;
    };
    let current = current.min(last);
    match step {
        HighlightMove::Previous => current.saturating_sub(1),
        HighlightMove::Next => (current + 1).min(last),
        HighlightMove::First => 0,
        HighlightMove::Last => last,
    }
}

/// The values selected after the person toggled `value`, in the order of
/// `options`, so the reported list does not depend on the order the
/// person clicked in. A value that is no option is dropped.
pub(crate) fn toggled(
    options: &[SelectOption],
    selected: &[SharedString],
    value: &SharedString,
) -> Vec<SharedString> {
    let was_selected = selected.contains(value);
    options
        .iter()
        .filter(|option| {
            let is_selected = selected.contains(&option.value);
            if option.value == *value {
                !was_selected
            } else {
                is_selected
            }
        })
        .map(|option| option.value.clone())
        .collect()
}

/// The text of the closed control.
pub(crate) fn trigger_text(
    options: &[SelectOption],
    selected: &[SharedString],
    placeholder: &SharedString,
    summary: Option<&SharedString>,
) -> SharedString {
    let mut chosen = options
        .iter()
        .filter(|option| selected.contains(&option.value));
    match (chosen.next(), chosen.next(), summary) {
        (None, _, _) => placeholder.clone(),
        (Some(_), _, Some(summary)) => summary.clone(),
        (Some(only), None, None) => only.label.clone(),
        (Some(_), Some(_), None) => {
            let count = options
                .iter()
                .filter(|option| selected.contains(&option.value))
                .count();
            format!("{count} selected").into()
        }
    }
}

/// The colour of the trigger's text: the placeholder's while it shows, the
/// primary text's for a choice.
fn trigger_colour(showing_placeholder: bool, palette: &theme::Colors) -> gpui::Hsla {
    if showing_placeholder {
        palette.placeholder
    } else {
        palette.text
    }
}

/// What the trigger shows for a choice, or nothing while the placeholder
/// shows: the value assistive technology reads after the label.
pub(crate) fn chosen_text(
    options: &[SelectOption],
    selected: &[SharedString],
    summary: Option<&SharedString>,
) -> Option<SharedString> {
    let any = options
        .iter()
        .any(|option| selected.contains(&option.value));
    any.then(|| trigger_text(options, selected, &SharedString::default(), summary))
}

/// The open list carries the select's own name, so a reader announces
/// which control it belongs to.
fn list_accessible(label: Option<&SharedString>) -> Accessible {
    match label {
        Some(label) => Accessible::labelled(Role::ListBox, label.clone()),
        None => Accessible::new(Role::ListBox),
    }
}

/// Option `index` (counted from 0) of `count`, named by its text.
fn option_accessible(label: &SharedString, index: usize, count: usize) -> Accessible {
    Accessible::labelled(Role::ListBoxOption, label.clone()).in_set(index + 1, count)
}

/// The row highlighted when the list opens: the first selected one, or
/// the first row.
pub(crate) fn initial_highlight(options: &[SelectOption], selected: &[SharedString]) -> usize {
    options
        .iter()
        .position(|option| selected.contains(&option.value))
        .unwrap_or(0)
}

// =========================================================
// The control
// =========================================================

/// Receives the values chosen after a change, in option order.
type ChangeHandler = Rc<dyn Fn(&[SharedString], &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    options: Vec<SelectOption>,
    selected: Vec<SharedString>,
    multi: bool,
    placeholder: SharedString,
    summary: Option<SharedString>,
    accessible: Accessible,
    width: f32,
    default_open: bool,
    on_change: Option<ChangeHandler>,
}

impl Select {
    /// The height of the closed control.
    pub const HEIGHT: f32 = 28.0;
    /// The height of one row of the list.
    pub const ROW_HEIGHT: f32 = 28.0;
    /// The rows the list shows before it scrolls.
    pub const MAX_VISIBLE_ROWS: usize = 8;
    /// The width of the control unless [`Select::width`] sets another.
    pub const DEFAULT_WIDTH: f32 = 200.0;
    const LIST_PADDING: f32 = 4.0;
    const LIST_BORDER: f32 = 1.0;
    /// The diameter of an option's colour dot.
    pub const DOT: f32 = 8.0;
    /// The width of the 2 px ring slot around the closed control.
    const RING: f32 = 2.0;

    /// A select that chooses one of `options`; `selected` is the value
    /// shown, if any. The control has no text of its own while nothing is
    /// selected, so `aria_label` names it.
    pub fn new(
        id: impl Into<ElementId>,
        aria_label: impl Into<SharedString>,
        options: Vec<SelectOption>,
        selected: Option<SharedString>,
    ) -> Self {
        Self::build(
            id,
            aria_label,
            options,
            selected.into_iter().collect(),
            false,
        )
    }

    /// A select that chooses any number of `options`, each row with a
    /// checkbox.
    pub fn multi(
        id: impl Into<ElementId>,
        aria_label: impl Into<SharedString>,
        options: Vec<SelectOption>,
        selected: Vec<SharedString>,
    ) -> Self {
        Self::build(id, aria_label, options, selected, true)
    }

    fn build(
        id: impl Into<ElementId>,
        aria_label: impl Into<SharedString>,
        options: Vec<SelectOption>,
        selected: Vec<SharedString>,
        multi: bool,
    ) -> Self {
        Self {
            id: id.into(),
            options,
            selected,
            multi,
            placeholder: SharedString::default(),
            summary: None,
            accessible: Accessible::labelled(Role::ComboBox, aria_label),
            width: Self::DEFAULT_WIDTH,
            default_open: false,
            on_change: None,
        }
    }

    /// The text of the closed control while nothing is selected.
    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// The text of the closed control while any value is selected, in
    /// place of the one label or the count. A caller that knows what the
    /// selection means (every source, say) names it better than "5
    /// selected".
    #[must_use]
    pub fn summary(mut self, summary: impl Into<SharedString>) -> Self {
        self.summary = Some(summary.into());
        self
    }

    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Whether the list is open before the person has opened or closed
    /// it. Stories use it to show the open state.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Receives the value of the option the person chose. Choosing the
    /// shown option reports nothing. For a multi select use
    /// [`Select::on_change_multi`].
    #[must_use]
    pub fn on_change(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(move |values, window, cx| {
            if let Some(value) = values.first() {
                handler(value, window, cx);
            }
        }));
        self
    }

    /// Receives the selected values after each toggle, in option order.
    #[must_use]
    pub fn on_change_multi(
        mut self,
        handler: impl Fn(&[SharedString], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// The height of the open list for `rows` options, the scrolling
    /// area plus its padding and border.
    fn list_height(rows: usize) -> f32 {
        rows.min(Self::MAX_VISIBLE_ROWS) as f32 * Self::ROW_HEIGHT
            + 2.0 * (Self::LIST_PADDING + Self::LIST_BORDER)
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

/// What the control remembers between frames.
struct SelectState {
    open: bool,
    highlighted: usize,
    scroll: ScrollHandle,
    /// The trigger's focus handle. The list holds no focusable element,
    /// so focus leaving the trigger is focus leaving the control.
    focus: FocusHandle,
    _closes_on_focus_out: Subscription,
}

/// The parts of the control the event handlers need, shared between them.
struct Shared {
    options: Vec<SelectOption>,
    selected: Vec<SharedString>,
    multi: bool,
    on_change: Option<ChangeHandler>,
    state: Entity<SelectState>,
}

impl Shared {
    /// Opens the list on the selected row, or closes it.
    fn toggle_open(&self, cx: &mut App) {
        let initial = initial_highlight(&self.options, &self.selected);
        self.state.update(cx, |state, cx| {
            state.open = !state.open;
            if state.open {
                state.highlighted = initial;
                state.scroll.scroll_to_item(initial);
            }
            cx.notify();
        });
    }

    fn close(&self, cx: &mut App) {
        self.state.update(cx, |state, cx| {
            if state.open {
                state.open = false;
                cx.notify();
            }
        });
    }

    /// Chooses the row at `index`: a single select reports it and
    /// closes, a multi select toggles it and stays open.
    fn commit(&self, index: usize, window: &mut Window, cx: &mut App) {
        let Some(option) = self.options.get(index) else {
            return;
        };
        let value = option.value.clone();
        let chosen = if self.multi {
            self.highlight(index, cx);
            toggled(&self.options, &self.selected, &value)
        } else {
            self.close(cx);
            if self.selected.contains(&value) {
                return;
            }
            vec![value]
        };
        if let Some(on_change) = &self.on_change {
            on_change(&chosen, window, cx);
        }
    }

    /// The click on the closed control. A keyboard click (Enter, Space)
    /// on an open list chooses the highlighted row instead of closing.
    fn on_trigger_click(&self, event: &ClickEvent, window: &mut Window, cx: &mut App) {
        let (open, highlighted) = {
            let state = self.state.read(cx);
            (state.open, state.highlighted)
        };
        if !(open && event.is_keyboard()) {
            self.toggle_open(cx);
        } else if self.options.is_empty() {
            self.close(cx);
        } else {
            self.commit(highlighted.min(self.options.len() - 1), window, cx);
        }
    }

    /// Arrows open a closed list and move the highlight of an open one.
    /// Home and End work on an open list only.
    fn on_key_down(&self, event: &KeyDownEvent, cx: &mut App) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let open = self.state.read(cx).open;
        let movement = match (event.keystroke.key.as_str(), open) {
            ("down" | "up", false) => {
                self.toggle_open(cx);
                cx.stop_propagation();
                return;
            }
            ("down", true) => HighlightMove::Next,
            ("up", true) => HighlightMove::Previous,
            ("home", true) => HighlightMove::First,
            ("end", true) => HighlightMove::Last,
            _ => return,
        };
        cx.stop_propagation();
        let len = self.options.len();
        self.state.update(cx, |state, cx| {
            state.highlighted = step(state.highlighted, len, movement);
            state.scroll.scroll_to_item(state.highlighted);
            cx.notify();
        });
    }

    fn highlight(&self, index: usize, cx: &mut App) {
        if self.state.read(cx).highlighted == index {
            return;
        }
        self.state.update(cx, |state, cx| {
            state.highlighted = index;
            cx.notify();
        });
    }
}

const CHEVRON_PATH: &str = "heroicons/chevron-up-down.svg";
const CHECK_PATH: &str = "heroicons/check.svg";

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let metrics = crate::theme::metrics(cx);
        let Select {
            id,
            options,
            selected,
            multi,
            placeholder,
            summary,
            accessible,
            width,
            default_open,
            on_change,
        } = self;
        let disabled = accessible.disabled;

        let state = window.use_keyed_state(child_id(&id, "state"), cx, {
            let initial = initial_highlight(&options, &selected);
            move |window, cx| {
                let focus = cx.focus_handle().tab_stop(true);
                // An open list over the page must not outlive the focus
                // that opened it: Tab, a click that focuses something else
                // and a window that loses focus all close it. GPUI draws no
                // frame for a state change made while it reports a focus
                // loss, so the redraw is deferred.
                let closes =
                    cx.on_focus_out(&focus, window, |state: &mut SelectState, _, window, cx| {
                        if state.open {
                            state.open = false;
                            window.defer(cx, |window, _| window.refresh());
                        }
                    });
                SelectState {
                    open: default_open,
                    highlighted: initial,
                    scroll: ScrollHandle::new(),
                    focus,
                    _closes_on_focus_out: closes,
                }
            }
        });
        // A disabled control cannot show its list, and it must not show it
        // again by itself when it is enabled later.
        if disabled && state.read(cx).open {
            state.update(cx, |state, _| state.open = false);
        }
        let (open, highlighted, scroll, focus) = {
            let state = state.read(cx);
            (
                state.open,
                state.highlighted,
                state.scroll.clone(),
                state.focus.clone(),
            )
        };
        let rows = options.len();
        let highlighted = highlighted.min(rows.saturating_sub(1));

        let text = trigger_text(&options, &selected, &placeholder, summary.as_ref());
        let chosen = chosen_text(&options, &selected, summary.as_ref());
        let showing_placeholder = !options
            .iter()
            .any(|option| selected.contains(&option.value));
        let list_rows: Vec<_> = options
            .iter()
            .enumerate()
            .map(|(index, option)| {
                (
                    index,
                    option.label.clone(),
                    option.dot,
                    selected.contains(&option.value),
                )
            })
            .collect();
        let shared = Rc::new(Shared {
            options,
            selected,
            multi,
            on_change,
            state,
        });

        // The ring slot is a transparent 2 px border, so focusing never
        // moves the box inside it.
        let mut trigger = div()
            .id((id.clone(), "trigger"))
            .debug_selector(|| "select-trigger".into())
            .w_full()
            .h(px(Self::HEIGHT))
            .border(px(Self::RING))
            .border_color(transparent_black())
            .rounded(metrics.radius_lg)
            .aria_expanded(open);
        let accessible = match chosen {
            Some(chosen) => accessible.valued(chosen),
            None => accessible,
        };
        trigger = accessible.apply(trigger);
        trigger = if disabled {
            trigger.opacity(DISABLED_OPACITY).cursor_not_allowed()
        } else {
            let on_click = shared.clone();
            let on_key = shared.clone();
            trigger
                .track_focus(&focus)
                .cursor_pointer()
                .child(focus_ring(
                    &focus,
                    f32::from(metrics.radius_md),
                    Placement::OUTSIDE,
                    cx,
                ))
                .on_click(move |event, window, cx| on_click.on_trigger_click(event, window, cx))
                .on_key_down(move |event, _, cx| on_key.on_key_down(event, cx))
        };
        let trigger = trigger.child(
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(8.))
                .rounded(metrics.radius_md)
                .border_1()
                .border_color(palette.border_input)
                .bg(palette.surface)
                .text_scale(TextSize::Md, &crate::theme::metrics(cx))
                .text_color(trigger_colour(showing_placeholder, &palette))
                .child(div().flex_1().truncate().child(text))
                .child(
                    svg()
                        .path(CHEVRON_PATH)
                        .size(px(14.))
                        .flex_none()
                        .text_color(palette.text_muted),
                ),
        );

        let rows_view = list_rows
            .into_iter()
            .map(|(index, label, dot, is_selected)| {
                let click = shared.clone();
                let hover = shared.clone();
                let row = div()
                    .id((id.clone(), format!("option-{index}")))
                    .debug_selector(move || format!("select-option-{index}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(Self::ROW_HEIGHT))
                    .px(px(8.))
                    .rounded(metrics.radius_sm)
                    .text_scale(TextSize::Md, &crate::theme::metrics(cx))
                    .text_color(palette.text)
                    .cursor_pointer()
                    .aria_selected(is_selected)
                    .when(index == highlighted, |row| row.bg(palette.selection))
                    .on_mouse_move(move |_, _, cx| hover.highlight(index, cx))
                    .on_click(move |_, window, cx| click.commit(index, window, cx));
                let row = option_accessible(&label, index, rows).apply(row);
                let marker = if multi {
                    check_box(is_selected, &palette, &metrics).into_any_element()
                } else {
                    let slot = div().size(px(14.)).flex_none();
                    if is_selected {
                        slot.child(
                            svg()
                                .path(CHECK_PATH)
                                .size(px(14.))
                                .text_color(palette.accent),
                        )
                        .into_any_element()
                    } else {
                        slot.into_any_element()
                    }
                };
                let dot = dot.map(|color| {
                    div()
                        .debug_selector(move || format!("select-option-dot-{index}"))
                        .size(px(Self::DOT))
                        .flex_none()
                        .rounded_full()
                        .bg(color)
                });
                row.child(marker)
                    .children(dot)
                    .child(div().flex_1().truncate().child(label))
            });

        let list = list_accessible(accessible.label.as_ref())
            .apply(div().id((id.clone(), "list")))
            .size_full()
            .p(px(Self::LIST_PADDING))
            .rounded(metrics.radius_lg)
            .border(px(Self::LIST_BORDER))
            .border_color(palette.border)
            .bg(palette.surface)
            .shadow_md()
            .child(
                ScrollView::new(child_id(&id, "scroll"))
                    .track(&scroll)
                    .size_full()
                    .children(rows_view),
            );

        let dismiss = shared;
        Popover::new(child_id(&id, "popover"))
            .w(px(width))
            .open(open)
            .content_height(Self::list_height(rows))
            .match_trigger_width(true)
            .on_dismiss(move |_, cx| dismiss.close(cx))
            .trigger(trigger)
            .child(list)
    }
}

#[cfg(test)]
#[path = "select_logic_tests.rs"]
mod logic_tests;

/// A disabled select takes no focus and never opens.
impl Disableable for Select {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

#[cfg(test)]
#[path = "select_tests.rs"]
mod tests;
