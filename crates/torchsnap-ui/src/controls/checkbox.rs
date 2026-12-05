// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Checkbox` control: a box with a label that is checked or not.

use std::rc::Rc;

use gpui::{
    App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Toggled, Window, div, px, svg,
};

use crate::a11y::{Accessible, Role};
use crate::theme::{self, Colors};
use crate::traits::Disableable;

use super::interaction::{Handler, Ring, interactive};

/// The Heroicon in the box of a checked checkbox.
const CHECK_ICON_PATH: &str = "heroicons/check.svg";

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    label: SharedString,
    accessible: Accessible,
    on_change: Option<ChangeHandler>,
}

impl Checkbox {
    /// The row's height, the line height of its label.
    pub const HEIGHT: f32 = 20.0;
    const BOX: f32 = 16.0;

    /// A checkbox whose visible `label` names it. A click on the label
    /// toggles it too.
    pub fn new(id: impl Into<ElementId>, checked: bool, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self {
            id: id.into(),
            checked,
            accessible: Accessible::labelled(Role::CheckBox, label.clone()),
            label,
            on_change: None,
        }
    }

    /// Receives the value the checkbox asks for, the opposite of the one
    /// it shows.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

/// The box of a checkbox, checked or not, without the label or any
/// interaction. A control that draws its own rows (the multi `Select`)
/// shows it as an indicator.
pub(crate) fn check_box(checked: bool, palette: &Colors) -> Div {
    let check_box = div()
        .debug_selector(|| "checkbox-box".into())
        .size(px(Checkbox::BOX))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1();
    if checked {
        check_box
            .border_color(palette.accent)
            .bg(palette.accent)
            .child(
                svg()
                    .path(CHECK_ICON_PATH)
                    .size(px(12.))
                    .text_color(palette.on_accent),
            )
    } else {
        check_box.border_color(palette.border).bg(palette.surface)
    }
}

/// The corner radius of the focus ring round a checkbox row. The row has
/// no shape of its own.
const ROW_RADIUS: f32 = 6.0;

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let checked = self.checked;
        let handler: Option<Handler> = self.on_change.map(|on_change| -> Handler {
            Rc::new(move |window, cx| on_change(&!checked, window, cx))
        });

        let check_box = check_box(checked, &palette);

        let row = div()
            .id(self.id.clone())
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(Self::HEIGHT))
            .text_size(px(14.))
            .line_height(px(Self::HEIGHT))
            .text_color(palette.text_primary)
            .child(check_box)
            .child(self.label)
            .aria_toggled(Toggled::from(checked));
        let ring = Ring::kept((self.id, "focus"), ROW_RADIUS, window, cx);
        interactive(row, self.accessible, handler, ring, cx)
    }
}

/// A disabled checkbox takes no focus and reports no change.
impl Disableable for Checkbox {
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
        Count, bounds_around_focus, click, focus_first_tab_stop, press, ring_pixels, target,
    };
    use crate::test_support::{laid_out_height, probe};

    fn recording(checked: bool, asked: &Rc<RefCell<Vec<bool>>>) -> Checkbox {
        let asked = asked.clone();
        Checkbox::new("level", checked, "Warnings")
            .on_change(move |value, _, _| asked.borrow_mut().push(*value))
    }

    #[gpui::test]
    fn the_row_is_as_high_as_its_label_line(cx: &mut TestAppContext) {
        for checked in [false, true] {
            let height = laid_out_height(cx, move || {
                Checkbox::new("c", checked, "Warnings").into_any_element()
            });
            assert_eq!(height, Checkbox::HEIGHT);
        }
    }

    #[gpui::test]
    fn a_click_on_the_row_asks_for_the_opposite_value(cx: &mut TestAppContext) {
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
    fn a_disabled_checkbox_asks_for_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
        let count = Count::default();
        let (_, cx) = probe(cx, {
            let count = count.clone();
            move || {
                let count = count.clone();
                target(
                    Checkbox::new("c", false, "Warnings")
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
                Checkbox::new("c", false, "Warnings")
                    .disabled(true)
                    .into_any_element()
            },
            1,
        );
        assert_eq!(before, after, "a disabled control takes no focus ring");
    }

    #[test]
    fn the_checkbox_is_a_tab_stop_and_shows_the_focus_ring() {
        let (before, after) = ring_pixels(
            || Checkbox::new("c", false, "Warnings").into_any_element(),
            1,
        );
        assert!(
            after > before,
            "{before} ring pixels before Tab, {after} after"
        );
    }

    #[gpui::test]
    fn the_focus_ring_leaves_the_row_and_its_box_where_and_as_big_as_they_were(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = probe(cx, || target(Checkbox::new("c", false, "Warnings")));
        let (before, after) = bounds_around_focus(cx, &["target", "checkbox-box"]);
        assert_eq!(before, after);
    }

    #[test]
    fn the_checkbox_has_the_checkbox_role_and_is_named_by_its_text() {
        assert_eq!(
            Checkbox::new("c", true, "Warnings").accessible(),
            &Accessible::labelled(Role::CheckBox, "Warnings")
        );
    }
}
