// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `SegmentedControl`: a row of mutually exclusive options.

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::theme;

use super::interaction::{Handler, interactive};

type ChangeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// One choice: the value that is reported and the text shown for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentOption {
    pub value: SharedString,
    pub label: SharedString,
}

impl SegmentOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

#[derive(IntoElement)]
pub struct SegmentedControl {
    id: ElementId,
    options: Vec<SegmentOption>,
    selected: SharedString,
    accessible: Accessible,
    disabled: bool,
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
            disabled: false,
            on_change: None,
        }
    }

    /// A disabled control takes no focus and reports no change.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Receives the value of a segment the person chose. Choosing the
    /// shown segment reports nothing.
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

/// A segment is one radio button of the group, named by its text.
fn segment_accessible(label: &SharedString) -> Accessible {
    Accessible::labelled(Role::RadioButton, label.clone())
}

impl RenderOnce for SegmentedControl {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let SegmentedControl {
            id,
            options,
            selected,
            accessible,
            disabled,
            on_change,
        } = self;

        let segments: Vec<_> = options
            .into_iter()
            .enumerate()
            .map(|(index, option)| {
                let is_selected = option.value == selected;
                // Every segment is a tab stop. Choosing the shown one has
                // nothing to report.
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
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .line_height(px(16.))
                    .whitespace_nowrap()
                    .aria_selected(is_selected);
                let segment = segment_accessible(&option.label)
                    .apply(segment)
                    .child(option.label);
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
                interactive(segment, disabled, handler, cx)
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
            .children(segments);
        accessible.apply(track)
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

    #[gpui::test]
    fn every_segment_is_a_tab_stop_and_enter_and_space_choose_it(cx: &mut TestAppContext) {
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let chosen = chosen.clone();
            move || target(recording("list", &chosen))
        });
        focus_tab_stop(cx, 2);
        press(cx, "enter");
        assert_eq!(*chosen.borrow(), ["tree"]);
        focus_tab_stop(cx, 1);
        press(cx, "space");
        assert_eq!(*chosen.borrow(), ["tree", "raw"]);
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
        press(cx, "enter");
        press(cx, "space");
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
    fn a_segment_is_a_radio_button_named_by_its_label() {
        assert_eq!(
            segment_accessible(&"List".into()),
            Accessible::labelled(Role::RadioButton, "List")
        );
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
