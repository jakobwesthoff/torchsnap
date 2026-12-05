// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `FilterPill`: a toggle that switches one filter on or off and can
//! show how many items it matches.

use std::rc::Rc;

use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::theme;

use super::interaction::{Handler, interactive};

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct FilterPill {
    id: ElementId,
    label: SharedString,
    active: bool,
    count: Option<usize>,
    accessible: Accessible,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

impl FilterPill {
    pub const HEIGHT: f32 = 24.0;

    /// A pill named by its visible `label`, with the filter `active` or
    /// not.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, active: bool) -> Self {
        let label = label.into();
        Self {
            id: id.into(),
            accessible: Accessible::labelled(Role::Button, label.clone()),
            label,
            active,
            count: None,
            disabled: false,
            on_change: None,
        }
    }

    /// Shows how many items the filter matches.
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self.accessible = self.accessible.valued(count.to_string());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Receives the value the pill asks for, the opposite of the one it
    /// shows.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

impl RenderOnce for FilterPill {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let active = self.active;
        let handler: Option<Handler> = self.on_change.map(|on_change| -> Handler {
            Rc::new(move |window, cx| on_change(&!active, window, cx))
        });

        let mut pill = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(Self::HEIGHT))
            .px(px(10.))
            .rounded_full()
            .border_1()
            .text_size(px(12.))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .aria_toggled(Toggled::from(active))
            .child(self.label);
        pill = if active {
            let hover = palette.accent.opacity(0.2);
            pill.border_color(palette.accent.opacity(0.5))
                .bg(palette.accent.opacity(0.1))
                .text_color(palette.accent)
                .hover(move |style| style.bg(hover))
        } else {
            let hover = palette.surface_hover;
            pill.border_color(palette.border)
                .text_color(palette.text_secondary)
                .hover(move |style| style.bg(hover))
        };
        if let Some(count) = self.count {
            pill = pill.child(div().opacity(0.7).child(count.to_string()));
        }
        interactive(self.accessible.apply(pill), self.disabled, handler, cx)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::{
        Count, click, focus_first_tab_stop, laid_out_width, press, ring_pixels, target,
    };
    use crate::test_support::{laid_out_height, probe};

    fn recording(active: bool, asked: &Rc<RefCell<Vec<bool>>>) -> FilterPill {
        let asked = asked.clone();
        FilterPill::new("errors", "Errors", active)
            .on_change(move |value, _, _| asked.borrow_mut().push(*value))
    }

    #[gpui::test]
    fn the_pill_takes_its_fixed_height_and_a_count_widens_it(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            FilterPill::new("f", "Errors", false).into_any_element()
        });
        assert_eq!(height, FilterPill::HEIGHT);
        let plain = laid_out_width(cx, || FilterPill::new("f", "Errors", false));
        let counted = laid_out_width(cx, || FilterPill::new("f", "Errors", false).count(12));
        assert!(counted > plain, "{counted} is not wider than {plain}");
    }

    #[gpui::test]
    fn a_click_asks_for_the_opposite_value(cx: &mut TestAppContext) {
        for shown in [false, true] {
            let asked = Rc::new(RefCell::new(Vec::new()));
            let (_, cx) = probe(cx, {
                let asked = asked.clone();
                move || target(recording(shown, &asked))
            });
            click(cx);
            assert_eq!(*asked.borrow(), [!shown]);
        }
    }

    #[gpui::test]
    fn enter_and_space_ask_for_the_opposite_value(cx: &mut TestAppContext) {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let asked = asked.clone();
            move || target(recording(false, &asked))
        });
        focus_first_tab_stop(cx);
        press(cx, "enter");
        press(cx, "space");
        assert_eq!(*asked.borrow(), [true, true]);
    }

    #[gpui::test]
    fn a_disabled_pill_asks_for_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
        let count = Count::default();
        let (_, cx) = probe(cx, {
            let count = count.clone();
            move || {
                let count = count.clone();
                target(
                    FilterPill::new("f", "Errors", false)
                        .disabled(true)
                        .on_change(move |_, _, _| count.bump()),
                )
            }
        });
        click(cx);
        focus_first_tab_stop(cx);
        press(cx, "enter");
        press(cx, "space");
        assert_eq!(count.get(), 0);
        let (before, after) = ring_pixels(
            || {
                FilterPill::new("f", "Errors", false)
                    .disabled(true)
                    .into_any_element()
            },
            1,
        );
        assert_eq!(before, after, "a disabled control takes no focus ring");
    }

    #[test]
    fn the_pill_is_a_tab_stop_and_shows_the_focus_ring() {
        let (before, after) = ring_pixels(
            || FilterPill::new("f", "Errors", false).into_any_element(),
            1,
        );
        assert!(
            after > before,
            "{before} ring pixels before Tab, {after} after"
        );
    }

    #[test]
    fn the_pill_is_a_toggle_button_named_by_its_text() {
        assert_eq!(
            FilterPill::new("f", "Errors", true).accessible(),
            &Accessible::labelled(Role::Button, "Errors")
        );
    }

    #[test]
    fn the_count_is_the_value_of_the_pill() {
        let pill = FilterPill::new("f", "Errors", true).count(3);
        assert_eq!(pill.accessible().value.as_deref(), Some("3"));
    }
}
