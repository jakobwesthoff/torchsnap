// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `SegmentedControl`: a row of mutually exclusive options.

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::roving::{self, Arrows};
use crate::theme;
use crate::traits::Disableable;

use super::interaction::{Handler, Ring, interactive};
use crate::focus_ring::RingGroup;

type ChangeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// One choice: the value that is reported and the text shown for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentOption {
    pub value: SharedString,
    pub label: SharedString,
    /// The name assistive technology reads in place of `label`, for a
    /// segment whose short text needs its longer meaning. It should begin
    /// with `label`, so a person who says what they see finds it.
    pub aria_label: Option<SharedString>,
}

impl SegmentOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            aria_label: None,
        }
    }

    #[must_use]
    pub fn aria_label(mut self, aria_label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(aria_label.into());
        self
    }
}

#[derive(IntoElement)]
pub struct SegmentedControl {
    id: ElementId,
    options: Vec<SegmentOption>,
    selected: SharedString,
    accessible: Accessible,
    on_change: Option<ChangeHandler>,
}

impl SegmentedControl {
    /// The track's height: a segment plus the track's padding.
    pub const HEIGHT: f32 = 28.0;
    const SEGMENT_HEIGHT: f32 = 24.0;

    /// A control choosing between `options`, showing the one whose value
    /// is `selected`. The group has no text of its own, so `aria_label`
    /// names it. Meant for up to four options.
    pub fn new(
        id: impl Into<ElementId>,
        aria_label: impl Into<SharedString>,
        options: Vec<SegmentOption>,
        selected: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            options,
            selected: selected.into(),
            accessible: Accessible::labelled(Role::RadioGroup, aria_label),
            on_change: None,
        }
    }

    /// Receives the value of a segment the person chose. Choosing the
    /// shown segment reports nothing.
    #[must_use]
    pub fn on_change(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

/// A segment is one radio button of the group, named by its accessible
/// label or else its text. The chosen one is on: a radio button's state
/// is its toggled state, not `selected`.
fn segment_accessible(option: &SegmentOption, chosen: bool, disabled: bool) -> Accessible {
    let name = option
        .aria_label
        .clone()
        .unwrap_or_else(|| option.label.clone());
    Accessible::labelled(Role::RadioButton, name)
        .toggled(chosen)
        .disabled(disabled)
}

/// The corner radius of a segment, which its focus ring follows.
const SEGMENT_RADIUS: f32 = 6.0;

impl RenderOnce for SegmentedControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let SegmentedControl {
            id,
            options,
            selected,
            accessible,
            on_change,
        } = self;
        let disabled = accessible.disabled;

        // The group is one tab stop, on the shown segment (the first one
        // if none is shown). The arrow keys move focus to a neighbour and
        // choose it, as in a native radio group.
        let shown = options
            .iter()
            .position(|option| option.value == selected)
            .unwrap_or(0);
        let handles = roving::handles((id.clone(), "focus"), options.len(), window, cx);
        let values: Rc<Vec<SharedString>> =
            Rc::new(options.iter().map(|option| option.value.clone()).collect());

        // The segments are 2 px apart, closer than a ring reaches, so the
        // track draws the ring of the focused one over its neighbours.
        let ring_group = RingGroup::new();
        let segments: Vec<_> = options
            .into_iter()
            .enumerate()
            .map(|(index, option)| {
                let is_selected = option.value == selected;
                // Choosing the shown segment has nothing to report.
                let handler: Option<Handler> = match (&on_change, is_selected) {
                    (Some(on_change), false) => {
                        let on_change = on_change.clone();
                        let value = option.value.clone();
                        Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                            on_change(&value, window, cx)
                        }))
                    }
                    _ => None,
                };
                let segment = div()
                    .id((id.clone(), format!("segment-{index}")))
                    .debug_selector(move || format!("segment-{index}"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(Self::SEGMENT_HEIGHT))
                    .px(px(10.))
                    .rounded(px(SEGMENT_RADIUS))
                    .text_size(px(13.))
                    .line_height(px(16.))
                    .whitespace_nowrap();
                let segment_accessible = segment_accessible(&option, is_selected, disabled);
                let segment = segment.child(option.label);
                let segment = if is_selected {
                    segment
                        .bg(palette.surface)
                        .text_color(palette.text_primary)
                        .shadow_sm()
                } else {
                    let hover = palette.text_primary;
                    segment
                        .text_color(palette.text_secondary)
                        .hover(move |style| style.text_color(hover))
                };
                let ring = Ring::new(
                    handles[index].clone().tab_stop(index == shown),
                    SEGMENT_RADIUS,
                )
                .in_group(&ring_group, index);
                if disabled {
                    return interactive(segment, segment_accessible, None, ring, cx);
                }
                let keys = (handles.clone(), values.clone(), on_change.clone());
                interactive(segment, segment_accessible, handler, ring, cx).on_key_down(
                    move |event: &KeyDownEvent, window, cx| {
                        let (handles, values, on_change) = &keys;
                        let Some(next) = roving::target(
                            &event.keystroke.key,
                            &event.keystroke.modifiers,
                            index,
                            handles.len(),
                            Arrows::Any,
                        ) else {
                            return;
                        };
                        cx.stop_propagation();
                        handles[next].focus(window, cx);
                        if let (Some(on_change), true) = (on_change, next != shown) {
                            on_change(&values[next], window, cx);
                        }
                    },
                )
            })
            .collect();

        let track = div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(2.))
            .h(px(Self::HEIGHT))
            .p(px(2.))
            .rounded(px(8.))
            .bg(palette.surface_active)
            .children(segments)
            .child(ring_group.ring(cx));
        accessible.apply(track)
    }
}

/// A disabled control takes no focus and reports no change.
impl Disableable for SegmentedControl {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::{
        Count, click_selector, focus_tab_stop, press, ring_pixels, target,
    };
    use crate::test_support::{laid_out_height, probe};

    fn options() -> Vec<SegmentOption> {
        vec![
            SegmentOption::new("list", "List"),
            SegmentOption::new("tree", "Tree"),
            SegmentOption::new("raw", "Raw"),
        ]
    }

    fn recording(selected: &str, chosen: &Rc<RefCell<Vec<String>>>) -> SegmentedControl {
        let chosen = chosen.clone();
        SegmentedControl::new("view", "View", options(), selected.to_string())
            .on_change(move |value, _, _| chosen.borrow_mut().push(value.to_string()))
    }

    #[gpui::test]
    fn the_track_takes_its_fixed_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            SegmentedControl::new("v", "View", options(), "list").into_any_element()
        });
        assert_eq!(height, SegmentedControl::HEIGHT);
    }

    #[gpui::test]
    fn a_click_on_another_segment_reports_its_value(cx: &mut TestAppContext) {
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let chosen = chosen.clone();
            move || target(recording("list", &chosen))
        });
        click_selector(cx, "segment-2");
        click_selector(cx, "segment-1");
        assert_eq!(*chosen.borrow(), ["raw", "tree"]);
    }

    #[gpui::test]
    fn a_click_on_the_shown_segment_reports_nothing(cx: &mut TestAppContext) {
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let chosen = chosen.clone();
            move || target(recording("tree", &chosen))
        });
        click_selector(cx, "segment-1");
        assert!(chosen.borrow().is_empty());
    }

    /// A control that keeps the chosen value the way a window does: the
    /// handler stores it and asks for a new frame.
    fn keeping(current: &Rc<RefCell<String>>, log: &Rc<RefCell<Vec<String>>>) -> SegmentedControl {
        let (current, log) = (current.clone(), log.clone());
        let selected = current.borrow().clone();
        SegmentedControl::new("view", "View", options(), selected).on_change(
            move |value, window, _| {
                *current.borrow_mut() = value.to_string();
                log.borrow_mut().push(value.to_string());
                window.refresh();
            },
        )
    }

    fn kept<'a>(
        cx: &'a mut TestAppContext,
        start: &str,
    ) -> (Rc<RefCell<Vec<String>>>, &'a mut gpui::VisualTestContext) {
        let current = Rc::new(RefCell::new(start.to_string()));
        let log = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let log = log.clone();
            move || target(keeping(&current, &log))
        });
        (log, cx)
    }

    #[gpui::test]
    fn only_the_chosen_segment_is_a_tab_stop(cx: &mut TestAppContext) {
        let (log, cx) = kept(cx, "raw");
        focus_tab_stop(cx, 1);
        // A second Tab stays on the chosen segment, which is the only
        // stop, so Enter on it has nothing new to report. With every
        // segment a stop it would land on the first one and choose it.
        cx.update(|window, cx| window.focus_next(cx));
        press(cx, "enter");
        assert_eq!(*log.borrow(), Vec::<String>::new());
    }

    #[gpui::test]
    fn right_and_left_choose_the_neighbour_and_wrap(cx: &mut TestAppContext) {
        let (log, cx) = kept(cx, "list");
        focus_tab_stop(cx, 1);
        for key in ["right", "right", "right", "left"] {
            press(cx, key);
        }
        assert_eq!(*log.borrow(), ["tree", "raw", "list", "raw"]);
    }

    #[gpui::test]
    fn down_and_up_work_like_right_and_left(cx: &mut TestAppContext) {
        let (log, cx) = kept(cx, "tree");
        focus_tab_stop(cx, 1);
        for key in ["down", "up", "up"] {
            press(cx, key);
        }
        assert_eq!(*log.borrow(), ["raw", "tree", "list"]);
    }

    #[gpui::test]
    fn home_and_end_choose_the_first_and_last_segment(cx: &mut TestAppContext) {
        let (log, cx) = kept(cx, "tree");
        focus_tab_stop(cx, 1);
        press(cx, "end");
        press(cx, "home");
        assert_eq!(*log.borrow(), ["raw", "list"]);
    }

    #[gpui::test]
    fn an_arrow_with_a_modifier_is_left_alone(cx: &mut TestAppContext) {
        let (log, cx) = kept(cx, "tree");
        focus_tab_stop(cx, 1);
        press(cx, "cmd-right");
        press(cx, "alt-left");
        assert!(log.borrow().is_empty());
    }

    #[gpui::test]
    fn focus_follows_an_arrow_even_when_the_caller_keeps_the_old_value(cx: &mut TestAppContext) {
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let chosen = chosen.clone();
            move || target(recording("tree", &chosen))
        });
        focus_tab_stop(cx, 1);
        press(cx, "right");
        // The shown segment is still "tree", so Enter on the focused "raw"
        // chooses it again.
        press(cx, "enter");
        assert_eq!(*chosen.borrow(), ["raw", "raw"]);
        press(cx, "space");
        assert_eq!(*chosen.borrow(), ["raw", "raw", "raw"]);
    }

    #[gpui::test]
    fn a_disabled_control_reports_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
        let count = Count::default();
        let (_, cx) = probe(cx, {
            let count = count.clone();
            move || {
                let count = count.clone();
                target(
                    SegmentedControl::new("v", "View", options(), "list")
                        .disabled(true)
                        .on_change(move |_, _, _| count.bump()),
                )
            }
        });
        click_selector(cx, "segment-1");
        focus_tab_stop(cx, 2);
        for key in ["enter", "space", "right", "end"] {
            press(cx, key);
        }
        assert_eq!(count.get(), 0);
        let (before, after) = ring_pixels(
            || {
                SegmentedControl::new("v", "View", options(), "list")
                    .disabled(true)
                    .into_any_element()
            },
            1,
        );
        assert_eq!(before, after, "a disabled control takes no focus ring");
    }

    #[test]
    fn a_focused_segment_shows_the_focus_ring() {
        let (before, after) = ring_pixels(
            || SegmentedControl::new("v", "View", options(), "list").into_any_element(),
            1,
        );
        assert!(
            after > before,
            "{before} ring pixels before Tab, {after} after"
        );
    }

    #[test]
    fn a_segment_with_an_accessible_label_is_named_by_it() {
        let option =
            SegmentOption::new("clear", "Clear").aria_label("Clear the search field, then close");
        let segment = segment_accessible(&option, false, false);
        assert_eq!(
            segment.label.as_deref(),
            Some("Clear the search field, then close")
        );
    }

    #[test]
    fn a_segment_is_a_radio_button_named_by_its_label() {
        let segment = segment_accessible(&SegmentOption::new("list", "List"), false, false);
        assert_eq!(segment.role, Role::RadioButton);
        assert_eq!(segment.label.as_deref(), Some("List"));
    }

    /// macOS reads the state of a radio button from its toggled state;
    /// `selected` is only read for a tab.
    #[test]
    fn the_chosen_segment_is_toggled_on_and_the_others_off() {
        let chosen = segment_accessible(&SegmentOption::new("list", "List"), true, false);
        let other = segment_accessible(&SegmentOption::new("tree", "Tree"), false, false);
        assert_eq!(chosen.toggled, Some(true));
        assert_eq!(other.toggled, Some(false));
        assert_eq!(chosen.selected, None);
        assert_eq!(other.selected, None);
    }

    #[test]
    fn a_disabled_control_disables_each_of_its_segments() {
        assert!(segment_accessible(&SegmentOption::new("list", "List"), true, true).disabled);
        assert!(!segment_accessible(&SegmentOption::new("list", "List"), true, false).disabled);
    }

    #[test]
    fn the_group_has_the_radio_group_role_and_its_label() {
        let control = SegmentedControl::new("v", "View", options(), "list");
        assert_eq!(
            control.accessible(),
            &Accessible::labelled(Role::RadioGroup, "View")
        );
    }
}
