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

use std::rc::Rc;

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

use super::checkbox::check_box;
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
pub(crate) enum Step {
    Previous,
    Next,
    First,
    Last,
}

/// The highlighted row after `step`, in a list of `len` rows. The
/// highlight stops at both ends instead of wrapping, like a native menu.
pub(crate) fn step(current: usize, len: usize, step: Step) -> usize {
    let Some(last) = len.checked_sub(1) else {
        return 0;
    };
    let current = current.min(last);
    match step {
        Step::Previous => current.saturating_sub(1),
        Step::Next => (current + 1).min(last),
        Step::First => 0,
        Step::Last => last,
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
    /// it. Gallery stories use it to show the open state.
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
            ("down", true) => Step::Next,
            ("up", true) => Step::Previous,
            ("home", true) => Step::First,
            ("end", true) => Step::Last,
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

/// The corner radius of the visible box of the trigger, which the focus
/// ring follows.
const BOX_RADIUS: f32 = 6.0;

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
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
            .rounded(px(8.))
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
                .child(focus_ring(&focus, BOX_RADIUS, Placement::OUTSIDE, cx))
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
                .rounded(px(BOX_RADIUS))
                .border_1()
                .border_color(palette.border_input)
                .bg(palette.surface)
                .text_size(px(13.))
                .line_height(px(16.))
                .text_color(if showing_placeholder {
                    palette.placeholder
                } else {
                    palette.text_primary
                })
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
                    .rounded(px(4.))
                    .text_size(px(13.))
                    .line_height(px(16.))
                    .text_color(palette.text_primary)
                    .cursor_pointer()
                    .aria_selected(is_selected)
                    .when(index == highlighted, |row| row.bg(palette.selection))
                    .on_mouse_move(move |_, _, cx| hover.highlight(index, cx))
                    .on_click(move |_, window, cx| click.commit(index, window, cx));
                let row = option_accessible(&label, index, rows).apply(row);
                let marker = if multi {
                    check_box(is_selected, &palette).into_any_element()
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
            .rounded(px(8.))
            .border(px(Self::LIST_BORDER))
            .border_color(palette.border)
            .bg(palette.surface)
            .shadow_md()
            .child(
                ScrollView::new(child_id(&id, "scroll"))
                    .track(&scroll)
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
mod logic_tests {
    use super::*;

    fn options() -> Vec<SelectOption> {
        ["error", "warn", "info", "debug"]
            .into_iter()
            .map(|value| SelectOption::new(value, value.to_uppercase()))
            .collect()
    }

    fn values(list: &[&'static str]) -> Vec<SharedString> {
        list.iter()
            .map(|value| SharedString::from(*value))
            .collect()
    }

    #[test]
    fn next_and_previous_move_one_row() {
        assert_eq!(step(1, 4, Step::Next), 2);
        assert_eq!(step(2, 4, Step::Previous), 1);
    }

    #[test]
    fn the_highlight_stops_at_both_ends() {
        assert_eq!(step(3, 4, Step::Next), 3);
        assert_eq!(step(0, 4, Step::Previous), 0);
    }

    #[test]
    fn first_and_last_jump_to_the_ends() {
        assert_eq!(step(2, 4, Step::First), 0);
        assert_eq!(step(1, 4, Step::Last), 3);
    }

    #[test]
    fn an_empty_list_keeps_the_highlight_at_zero() {
        for key in [Step::Previous, Step::Next, Step::First, Step::Last] {
            assert_eq!(step(0, 0, key), 0, "{key:?}");
        }
    }

    #[test]
    fn a_highlight_past_a_shrunk_list_comes_back_inside() {
        assert_eq!(step(9, 4, Step::Next), 3);
        assert_eq!(step(9, 4, Step::Previous), 2);
    }

    #[test]
    fn toggling_adds_in_option_order() {
        let selected = values(&["debug"]);
        let now = toggled(&options(), &selected, &"error".into());
        assert_eq!(now, values(&["error", "debug"]));
    }

    #[test]
    fn toggling_a_selected_value_removes_it() {
        let selected = values(&["error", "debug"]);
        let now = toggled(&options(), &selected, &"error".into());
        assert_eq!(now, values(&["debug"]));
    }

    #[test]
    fn toggling_the_last_selected_value_leaves_nothing() {
        let now = toggled(&options(), &values(&["info"]), &"info".into());
        assert!(now.is_empty());
    }

    #[test]
    fn values_that_are_no_option_are_dropped() {
        let now = toggled(&options(), &values(&["gone"]), &"warn".into());
        assert_eq!(now, values(&["warn"]));
        let now = toggled(&options(), &[], &"unknown".into());
        assert!(now.is_empty());
    }

    #[test]
    fn the_trigger_shows_the_placeholder_while_nothing_is_selected() {
        let text = trigger_text(&options(), &[], &"Any level".into(), None);
        assert_eq!(text, "Any level");
    }

    #[test]
    fn the_trigger_shows_the_label_of_one_selected_value() {
        let text = trigger_text(&options(), &values(&["warn"]), &"Any level".into(), None);
        assert_eq!(text, "WARN");
    }

    #[test]
    fn the_trigger_counts_several_selected_values() {
        let text = trigger_text(&options(), &values(&["warn", "info"]), &"Any".into(), None);
        assert_eq!(text, "2 selected");
    }

    #[test]
    fn a_summary_replaces_the_label_and_the_count_while_a_value_is_selected() {
        let summary = SharedString::from("All levels");
        for selected in [&["warn"][..], &["warn", "info"][..]] {
            let text = trigger_text(&options(), &values(selected), &"Any".into(), Some(&summary));
            assert_eq!(text, "All levels");
        }
        assert_eq!(
            chosen_text(&options(), &values(&["warn"]), Some(&summary)),
            Some("All levels".into())
        );
    }

    #[test]
    fn a_summary_never_hides_the_placeholder_of_an_empty_selection() {
        let summary = SharedString::from("All levels");
        let text = trigger_text(&options(), &[], &"Any".into(), Some(&summary));
        assert_eq!(text, "Any");
        assert_eq!(chosen_text(&options(), &[], Some(&summary)), None);
    }

    #[test]
    fn a_selected_value_without_an_option_counts_as_nothing_selected() {
        let text = trigger_text(&options(), &values(&["gone"]), &"Any level".into(), None);
        assert_eq!(text, "Any level");
    }

    #[test]
    fn the_list_opens_on_the_first_selected_row() {
        assert_eq!(initial_highlight(&options(), &values(&["info", "warn"])), 1);
        assert_eq!(initial_highlight(&options(), &values(&["debug"])), 3);
    }

    #[test]
    fn the_list_opens_on_the_first_row_without_a_selection() {
        assert_eq!(initial_highlight(&options(), &[]), 0);
        assert_eq!(initial_highlight(&options(), &values(&["gone"])), 0);
    }
}

/// A disabled select takes no focus and never opens.
impl Disableable for Select {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{
        Bounds, Context, Modifiers, Pixels, Render, TestAppContext, VisualTestContext, point,
    };

    use super::*;
    use crate::actions::{FocusNext, FocusPrev, focus_bindings, move_focus};
    use crate::controls::button::Button;
    use crate::controls::testing::{
        click, click_selector, focus_first_tab_stop, press, ring_pixels, target,
    };
    use crate::test_support::probe;

    fn options(count: usize) -> Vec<SelectOption> {
        (0..count)
            .map(|index| SelectOption::new(format!("v{index}"), format!("Option {index}")))
            .collect()
    }

    /// What a select reported, one entry per call.
    type Reports = Rc<RefCell<Vec<Vec<String>>>>;

    fn reports() -> Reports {
        Rc::default()
    }

    fn recorded(values: &[SharedString]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn single(count: usize, selected: Option<&str>, reports: &Reports) -> Select {
        let reports = reports.clone();
        Select::new(
            "level",
            "Level",
            options(count),
            selected.map(|value| value.to_string().into()),
        )
        .placeholder("Any level")
        .on_change(move |value, _, _| reports.borrow_mut().push(vec![value.to_string()]))
    }

    fn multi(count: usize, selected: &[&str], reports: &Reports) -> Select {
        let reports = reports.clone();
        Select::multi(
            "levels",
            "Levels",
            options(count),
            selected
                .iter()
                .map(|value| value.to_string().into())
                .collect(),
        )
        .on_change_multi(move |values, _, _| reports.borrow_mut().push(recorded(values)))
    }

    fn is_open(cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds("popover-content").is_some()
    }

    fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
    }

    fn row(cx: &mut VisualTestContext, index: usize) {
        let selector: &'static str = Box::leak(format!("select-option-{index}").into_boxed_str());
        click_selector(cx, selector);
    }

    #[gpui::test]
    fn only_an_option_with_a_dot_draws_one_before_its_label(cx: &mut TestAppContext) {
        let palette = theme::Palette::light();
        let (_, cx) = probe(cx, move || {
            let mut options = options(3);
            options[1] = options[1].clone().dot(palette.accent);
            target(Select::new("level", "Level", options, None).default_open(true))
        });
        assert!(cx.debug_bounds("select-option-dot-0").is_none());
        let dot = bounds(cx, "select-option-dot-1");
        let label_row = bounds(cx, "select-option-1");
        assert_eq!(f32::from(dot.size.width), Select::DOT);
        assert_eq!(f32::from(dot.size.height), Select::DOT);
        assert!(dot.left() >= label_row.left() && dot.right() <= label_row.right());
        assert!(cx.debug_bounds("select-option-dot-2").is_none());
    }

    #[gpui::test]
    fn the_closed_control_is_one_line_high_and_draws_no_list(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(single(3, None, &reports())));
        assert_eq!(
            f32::from(bounds(cx, "select-trigger").size.height),
            Select::HEIGHT
        );
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn a_click_opens_the_list_and_a_second_click_closes_it(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(single(3, None, &reports())));
        click(cx);
        assert!(is_open(cx));
        click(cx);
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn the_open_list_is_as_high_as_its_rows_and_scrolls_beyond_the_cap(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            target(single(3, None, &reports()).default_open(true))
        });
        assert_eq!(
            f32::from(bounds(cx, "popover-content").size.height),
            Select::list_height(3)
        );
        assert_eq!(
            f32::from(bounds(cx, "select-option-1").size.height),
            Select::ROW_HEIGHT
        );

        let (_, cx) = probe(cx, || {
            target(single(30, None, &reports()).default_open(true))
        });
        assert_eq!(
            f32::from(bounds(cx, "popover-content").size.height),
            Select::list_height(Select::MAX_VISIBLE_ROWS)
        );
    }

    #[gpui::test]
    fn the_list_is_as_wide_as_the_control(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            target(single(3, None, &reports()).width(260.).default_open(true))
        });
        assert_eq!(f32::from(bounds(cx, "select-trigger").size.width), 260.0);
        assert_eq!(f32::from(bounds(cx, "popover-content").size.width), 260.0);
    }

    #[gpui::test]
    fn choosing_a_row_reports_its_value_once_and_closes_the_list(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(3, None, &seen))
        });
        click(cx);
        row(cx, 2);
        assert_eq!(*seen.borrow(), [vec!["v2".to_string()]]);
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn choosing_the_shown_row_reports_nothing_and_closes_the_list(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(3, Some("v1"), &seen))
        });
        click(cx);
        row(cx, 1);
        assert!(seen.borrow().is_empty());
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn a_multi_select_toggles_rows_in_option_order_and_stays_open(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(multi(4, &["v3"], &seen))
        });
        click(cx);
        row(cx, 1);
        row(cx, 3);
        assert_eq!(
            *seen.borrow(),
            [
                vec!["v1".to_string(), "v3".to_string()],
                Vec::<String>::new()
            ]
        );
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn down_opens_a_closed_list_on_the_first_row(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(3, None, &seen))
        });
        focus_first_tab_stop(cx);
        press(cx, "down");
        assert!(is_open(cx));
        press(cx, "enter");
        assert_eq!(*seen.borrow(), [vec!["v0".to_string()]]);
    }

    #[gpui::test]
    fn arrows_move_the_highlight_and_enter_chooses_it(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(4, None, &seen))
        });
        focus_first_tab_stop(cx);
        // The first Down opens the list on row 0.
        for _ in 0..4 {
            press(cx, "down");
        }
        press(cx, "up");
        press(cx, "enter");
        assert_eq!(*seen.borrow(), [vec!["v2".to_string()]]);
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn the_list_opens_with_the_selected_row_highlighted(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(4, Some("v2"), &seen))
        });
        focus_first_tab_stop(cx);
        press(cx, "enter");
        assert!(is_open(cx));
        press(cx, "down");
        press(cx, "enter");
        assert_eq!(*seen.borrow(), [vec!["v3".to_string()]]);
    }

    #[gpui::test]
    fn home_and_end_jump_to_the_first_and_last_row(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(30, None, &seen))
        });
        focus_first_tab_stop(cx);
        press(cx, "down");
        press(cx, "end");
        press(cx, "enter");
        press(cx, "down");
        press(cx, "home");
        press(cx, "enter");
        assert_eq!(
            *seen.borrow(),
            [vec!["v29".to_string()], vec!["v0".to_string()]]
        );
    }

    #[gpui::test]
    fn the_highlight_scrolls_into_view(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(single(30, None, &reports())));
        focus_first_tab_stop(cx);
        press(cx, "down");
        press(cx, "end");
        cx.run_until_parked();
        let list = bounds(cx, "popover-content");
        let last = bounds(cx, "select-option-29");
        assert!(last.bottom() <= list.bottom(), "{last:?} in {list:?}");
        assert!(last.top() >= list.top(), "{last:?} in {list:?}");
    }

    #[gpui::test]
    fn the_pointer_moves_the_highlight(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(4, None, &seen))
        });
        focus_first_tab_stop(cx);
        press(cx, "down");
        let hovered = bounds(cx, "select-option-2");
        cx.simulate_mouse_move(hovered.center(), None, Modifiers::none());
        press(cx, "enter");
        assert_eq!(*seen.borrow(), [vec!["v2".to_string()]]);
    }

    #[gpui::test]
    fn a_multi_select_toggles_the_highlighted_row_on_enter_and_space(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(multi(3, &[], &seen))
        });
        focus_first_tab_stop(cx);
        press(cx, "down");
        press(cx, "enter");
        press(cx, "down");
        press(cx, "space");
        assert_eq!(
            *seen.borrow(),
            [vec!["v0".to_string()], vec!["v1".to_string()]]
        );
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn escape_closes_the_list_without_a_report(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(3, None, &seen))
        });
        focus_first_tab_stop(cx);
        press(cx, "down");
        assert!(is_open(cx));
        press(cx, "escape");
        assert!(!is_open(cx));
        assert!(seen.borrow().is_empty());
    }

    // =========================================================
    // Focus leaves the control
    // =========================================================

    /// A window like the app's: Tab moves from a button over the select
    /// to another button, and the root keeps focus.
    struct Around {
        root: FocusHandle,
        disabled: bool,
        multi: bool,
    }

    impl Render for Around {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let select = if self.multi {
                multi(3, &[], &reports())
            } else {
                single(3, None, &reports())
            };
            div()
                .key_context("Around")
                .track_focus(&self.root)
                .w(px(680.))
                .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
                .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
                .child(Button::new("before", "Before"))
                .child(target(select.disabled(self.disabled)))
                .child(Button::new("after", "After"))
        }
    }

    /// An activated window over [`Around`] with focus on the select.
    fn around(
        multi: bool,
        cx: &mut TestAppContext,
    ) -> (Entity<Around>, FocusHandle, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(focus_bindings("Around")));
        let (view, cx) = cx.add_window_view(|_, cx| Around {
            root: cx.focus_handle(),
            disabled: false,
            multi,
        });
        // GPUI reports focus changes only for the active window.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|window, cx| window.focus_next(cx));
        }
        cx.run_until_parked();
        let trigger = cx
            .update(|window, cx| window.focused(cx))
            .expect("the select has focus");
        (view, trigger, cx)
    }

    #[gpui::test]
    fn tab_closes_the_open_list_and_moves_on(cx: &mut TestAppContext) {
        let (_, trigger, cx) = around(false, cx);
        press(cx, "down");
        assert!(is_open(cx));

        cx.simulate_keystrokes("tab");
        cx.run_until_parked();

        assert!(!is_open(cx), "the list left with the focus");
        let now = cx.update(|window, cx| window.focused(cx));
        assert!(now.is_some() && now != Some(trigger), "focus moved on");
    }

    #[gpui::test]
    fn shift_tab_closes_the_open_list_too(cx: &mut TestAppContext) {
        let (_, trigger, cx) = around(false, cx);
        press(cx, "down");
        assert!(is_open(cx));

        cx.simulate_keystrokes("shift-tab");
        cx.run_until_parked();

        assert!(!is_open(cx));
        let now = cx.update(|window, cx| window.focused(cx));
        assert!(now.is_some() && now != Some(trigger));
    }

    #[gpui::test]
    fn moving_focus_by_program_closes_the_open_list(cx: &mut TestAppContext) {
        let (view, _, cx) = around(false, cx);
        press(cx, "down");
        assert!(is_open(cx));
        let root = view.read_with(cx, |around, _| around.root.clone());

        cx.update(|window, cx| window.focus(&root, cx));
        cx.run_until_parked();

        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn a_window_that_loses_activity_closes_the_open_list(cx: &mut TestAppContext) {
        let (_, _, cx) = around(false, cx);
        press(cx, "down");
        assert!(is_open(cx));

        cx.deactivate_window();
        cx.run_until_parked();

        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn choosing_rows_of_a_multi_select_keeps_the_list_open_and_the_focus(cx: &mut TestAppContext) {
        let (_, trigger, cx) = around(true, cx);
        press(cx, "down");
        assert!(is_open(cx));

        row(cx, 0);
        row(cx, 1);

        assert!(is_open(cx), "a click on a row does not take the focus");
        assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(trigger));
    }

    #[gpui::test]
    fn enabling_a_select_again_does_not_reopen_its_list(cx: &mut TestAppContext) {
        let (view, _, cx) = around(false, cx);
        press(cx, "down");
        assert!(is_open(cx));

        for disabled in [true, false] {
            view.update(cx, |around, cx| {
                around.disabled = disabled;
                cx.notify();
            });
            cx.run_until_parked();
        }

        assert!(!is_open(cx), "the list stayed closed after the disable");
    }

    #[gpui::test]
    fn a_click_outside_closes_the_list_without_a_report(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(3, None, &seen))
        });
        click(cx);
        cx.simulate_click(point(gpui::px(900.), gpui::px(700.)), Modifiers::default());
        assert!(!is_open(cx));
        assert!(seen.borrow().is_empty());
    }

    #[gpui::test]
    fn an_empty_list_opens_and_chooses_nothing(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(0, None, &seen))
        });
        focus_first_tab_stop(cx);
        press(cx, "down");
        press(cx, "down");
        press(cx, "enter");
        assert!(seen.borrow().is_empty());
    }

    #[gpui::test]
    fn a_disabled_select_neither_opens_nor_takes_focus(cx: &mut TestAppContext) {
        let seen = reports();
        let (_, cx) = probe(cx, {
            let seen = seen.clone();
            move || target(single(3, None, &seen).disabled(true))
        });
        click(cx);
        focus_first_tab_stop(cx);
        press(cx, "down");
        press(cx, "enter");
        assert!(!is_open(cx));
        assert!(seen.borrow().is_empty());
        let (before, after) = ring_pixels(
            || {
                Select::new("level", "Level", options(3), None)
                    .disabled(true)
                    .into_any_element()
            },
            1,
        );
        assert_eq!(before, after, "a disabled control takes no focus ring");
    }

    #[gpui::test]
    fn a_disabled_select_never_shows_an_open_list(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            target(
                single(3, None, &reports())
                    .disabled(true)
                    .default_open(true),
            )
        });
        assert!(!is_open(cx));
    }

    #[test]
    fn the_select_is_a_tab_stop_and_shows_the_focus_ring() {
        let (before, after) = ring_pixels(
            || Select::new("level", "Level", options(3), None).into_any_element(),
            1,
        );
        assert!(
            after > before,
            "{before} ring pixels before Tab, {after} after"
        );
    }

    #[gpui::test]
    fn the_ring_stands_off_the_visible_box_not_off_the_transparent_slot(cx: &mut TestAppContext) {
        use crate::controls::testing::ring_quad;
        use crate::focus_ring::REACH;

        let (_, cx) = probe(cx, || {
            target(Select::new("level", "Level", options(3), None))
        });
        let trigger = cx.debug_bounds("select-trigger").expect("laid out");
        focus_first_tab_stop(cx);
        let (ring, radius) = ring_quad(cx).expect("a ring after Tab");
        let reach = px(REACH - Select::RING);
        assert_eq!(ring.origin, trigger.origin - gpui::point(reach, reach));
        assert_eq!(ring.size, trigger.size + gpui::size(reach * 2., reach * 2.));
        assert_eq!(radius, BOX_RADIUS + REACH);
    }

    #[test]
    fn the_select_has_the_combo_box_role_and_the_given_label() {
        let select = Select::new("s", "Level", options(2), None);
        assert_eq!(
            select.accessible(),
            &Accessible::labelled(Role::ComboBox, "Level")
        );
    }

    #[test]
    fn the_open_list_is_a_list_box_named_like_the_select() {
        assert_eq!(
            list_accessible(Some(&"Level".into())),
            Accessible::labelled(Role::ListBox, "Level")
        );
        assert_eq!(list_accessible(None), Accessible::new(Role::ListBox));
    }

    #[test]
    fn an_option_is_a_list_box_option_named_by_its_label_that_knows_its_place() {
        assert_eq!(
            option_accessible(&"Warnings".into(), 1, 4),
            Accessible::labelled(Role::ListBoxOption, "Warnings").in_set(2, 4)
        );
    }

    #[test]
    fn a_chosen_option_is_the_value_of_the_select_and_no_choice_has_none() {
        let options = options(3);
        let chosen = chosen_text(&options, &["v1".into()], None);
        assert_eq!(chosen.as_deref(), Some("Option 1"));
        assert_eq!(chosen_text(&options, &[], None), None);
    }

    /// A window whose select can change its id, to see keyed state go.
    struct Rekeyed {
        id: &'static str,
        renders: Rc<Cell<usize>>,
    }

    impl Render for Rekeyed {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            target(Select::new(self.id, "Level", options(3), None))
        }
    }

    #[gpui::test]
    fn the_open_state_survives_a_rerender_and_is_gone_under_a_new_id(cx: &mut TestAppContext) {
        let renders = Rc::new(Cell::new(0));
        let (view, cx) = cx.add_window_view(|_, _| Rekeyed {
            id: "first",
            renders: renders.clone(),
        });
        // The window is not a probe card, so `target` stretches to the
        // window's height and its centre misses the control.
        click_selector(cx, "select-trigger");
        assert!(is_open(cx));

        let before = renders.get();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(renders.get() > before);
        assert!(is_open(cx));

        view.update(cx, |view, cx| {
            view.id = "second";
            cx.notify();
        });
        cx.run_until_parked();
        assert!(!is_open(cx));
    }

    /// A window with the select at the bottom edge.
    struct AtBottom {
        count: usize,
    }

    impl Render for AtBottom {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let top = f32::from(window.viewport_size().height) - Select::HEIGHT - 4.0;
            div().size_full().child(
                div()
                    .absolute()
                    .top(px(top))
                    .left(px(20.))
                    .child(single(self.count, None, &reports()).default_open(true)),
            )
        }
    }

    #[gpui::test]
    fn a_select_at_the_bottom_opens_its_list_above_inside_the_window(cx: &mut TestAppContext) {
        for count in [3, 30] {
            let (_, cx) = cx.add_window_view(|_, _| AtBottom { count });
            cx.run_until_parked();
            let (list, trigger) = (bounds(cx, "popover-content"), bounds(cx, "select-trigger"));
            let height = cx.update(|window, _| window.viewport_size().height);
            assert!(list.bottom() <= trigger.top(), "{list:?} over {trigger:?}");
            assert!(list.top() >= gpui::px(0.));
            assert!(list.bottom() <= height);
        }
    }
}
