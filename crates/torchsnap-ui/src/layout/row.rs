// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Row` layout component: a label with an optional description on
//! the left, a control on the right.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use super::Handler;
use crate::a11y::{Accessible, Role};
use crate::theme;
use crate::traits::Disableable;

#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    label: SharedString,
    description: Option<SharedString>,
    control: Option<AnyElement>,
    on_label_click: Option<Handler>,
    disabled: bool,
}

impl Row {
    /// The height of a row without a description. It is the least such a
    /// row takes: a taller control makes the row grow.
    pub const HEIGHT: f32 = 44.0;
    /// The height of a row with a one-line description. It is the least
    /// such a row takes: a description that wraps makes the row grow.
    pub const HEIGHT_WITH_DESCRIPTION: f32 = 62.0;
    /// The space above and below the content. A 24 pt switch with it
    /// fills `HEIGHT` exactly.
    const PADDING_Y: f32 = 10.0;

    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            description: None,
            control: None,
            on_label_click: None,
            disabled: false,
        }
    }

    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The control on the right.
    #[must_use]
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// Runs when the label or description is clicked. The caller passes
    /// the toggle of its control, so the label acts as the control's
    /// click target.
    #[must_use]
    pub fn on_label_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_label_click = Some(Rc::new(handler));
        self
    }
}

/// The label and description are string children, which GPUI draws as
/// text that assistive technology does not see. The group that holds them
/// carries both as its name.
fn text_accessible(
    label: &SharedString,
    description: Option<&SharedString>,
    disabled: bool,
) -> Accessible {
    match description {
        Some(description) => Accessible::labelled(Role::Group, format!("{label}, {description}")),
        None => Accessible::labelled(Role::Group, label.clone()),
    }
    .disabled(disabled)
}

/// A disabled row ignores clicks on its label.
impl Disableable for Row {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let min_height = if self.description.is_some() {
            Self::HEIGHT_WITH_DESCRIPTION
        } else {
            Self::HEIGHT
        };

        // The label and description form one click target. The control
        // sits beside it, not inside, so a click on the control never
        // reaches the label's handler.
        let text_name = text_accessible(&self.label, self.description.as_ref(), self.disabled);
        let mut text = text_name
            .apply(div().id((self.id.clone(), "label")))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(palette.text_primary)
                    .child(self.label),
            )
            .children(self.description.map(|description| {
                div()
                    .debug_selector(|| "row-description".into())
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(palette.text_muted)
                    .child(description)
            }));
        if let Some(handler) = self.on_label_click.filter(|_| !self.disabled) {
            text = text
                .cursor_pointer()
                .on_click(move |_: &ClickEvent, window, cx| handler(window, cx));
        }

        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .px(px(16.))
            .py(px(Self::PADDING_Y))
            .min_h(px(min_height))
            .child(text)
            .children(self.control.map(|control| div().flex_none().child(control)))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{
        Bounds, InteractiveElement, Modifiers, Pixels, Point, StatefulInteractiveElement, Styled,
        TestAppContext, div, point, px,
    };

    use super::*;
    use crate::test_support::{laid_out_height, probe};

    #[test]
    fn the_label_group_is_named_by_the_label_and_the_description() {
        let label: SharedString = "Launch at login".into();
        let description: SharedString = "Starts Torchsnap with the Mac".into();
        assert_eq!(
            text_accessible(&label, None, false),
            Accessible::labelled(Role::Group, "Launch at login")
        );
        assert_eq!(
            text_accessible(&label, Some(&description), false),
            Accessible::labelled(
                Role::Group,
                "Launch at login, Starts Torchsnap with the Mac"
            )
        );
    }

    #[test]
    fn a_disabled_row_flags_its_label_group_disabled() {
        let label: SharedString = "Launch at login".into();
        assert!(!text_accessible(&label, None, false).disabled);
        assert!(text_accessible(&label, None, true).disabled);
        assert!(Row::new("row", "Launch at login").disabled(true).disabled);
    }

    fn control_stub() -> gpui::AnyElement {
        div().w(px(40.)).h(px(24.)).into_any_element()
    }

    fn at(bounds: Bounds<Pixels>, dx: f32, dy: f32) -> Point<Pixels> {
        point(bounds.origin.x + px(dx), bounds.origin.y + px(dy))
    }

    #[gpui::test]
    fn a_row_of_one_line_texts_has_its_base_height(cx: &mut TestAppContext) {
        let plain = laid_out_height(cx, || {
            Row::new("r", "Launch at login")
                .control(control_stub())
                .into_any_element()
        });
        assert_eq!(plain, Row::HEIGHT);
        let described = laid_out_height(cx, || {
            Row::new("r", "Launch at login")
                .description("Starts Torchsnap when you log in")
                .control(control_stub())
                .into_any_element()
        });
        assert_eq!(described, Row::HEIGHT_WITH_DESCRIPTION);
    }

    const WRAPPING_DESCRIPTION: &str = "Once a day, Torchsnap asks torchsnap.app for the newest \
        version. The request carries your IP address and nothing else about you.";

    #[gpui::test]
    fn a_description_that_wraps_grows_the_row_and_stays_inside_it(cx: &mut TestAppContext) {
        let (row, cx) = probe(cx, || {
            div()
                .w(px(300.))
                .child(
                    Row::new("r", "Check for updates automatically")
                        .description(WRAPPING_DESCRIPTION)
                        .control(
                            div()
                                .debug_selector(|| "row-control".into())
                                .w(px(40.))
                                .h(px(20.)),
                        ),
                )
                .into_any_element()
        });
        let control = cx
            .debug_bounds("row-control")
            .expect("debug builds record the control's bounds");
        let description = cx
            .debug_bounds("row-description")
            .expect("debug builds record the description's bounds");
        assert!(
            row.size.height > px(Row::HEIGHT_WITH_DESCRIPTION),
            "the row is {:?} high, no more than a one-line description needs",
            row.size.height
        );
        assert!(
            description.size.height > px(16.),
            "the description does not wrap at this width"
        );
        assert!(
            description.bottom() <= row.bottom() - px(10.),
            "the description ends at {:?}, the row at {:?}",
            description.bottom(),
            row.bottom()
        );
        assert_eq!(
            control.center().y,
            row.center().y,
            "the control is not centred in the grown row"
        );
    }

    #[gpui::test]
    fn a_control_taller_than_the_text_sets_the_row_height_and_stays_centred(
        cx: &mut TestAppContext,
    ) {
        let height = laid_out_height(cx, || {
            Row::new("r", "Launch at login")
                .control(div().w(px(40.)).h(px(80.)))
                .into_any_element()
        });
        assert_eq!(height, 80. + 20.);
    }

    #[gpui::test]
    fn a_label_click_runs_the_handler_and_a_control_click_does_not(cx: &mut TestAppContext) {
        let toggled = Rc::new(Cell::new(0));
        let control_clicked = Rc::new(Cell::new(0));
        let (bounds, cx) =
            probe(cx, {
                let toggled = toggled.clone();
                let control_clicked = control_clicked.clone();
                move || {
                    let toggled = toggled.clone();
                    let control_clicked = control_clicked.clone();
                    Row::new("r", "Launch at login")
                        .control(div().id("control").w(px(40.)).h(px(20.)).on_click(
                            move |_, _, _| control_clicked.set(control_clicked.get() + 1),
                        ))
                        .on_label_click(move |_, _| toggled.set(toggled.get() + 1))
                        .into_any_element()
                }
            });

        cx.simulate_click(at(bounds, 24., 22.), Modifiers::none());
        assert_eq!((toggled.get(), control_clicked.get()), (1, 0));

        let right_edge = f32::from(bounds.size.width) - 36.;
        cx.simulate_click(at(bounds, right_edge, 22.), Modifiers::none());
        assert_eq!((toggled.get(), control_clicked.get()), (1, 1));
    }

    #[gpui::test]
    fn a_disabled_row_ignores_label_clicks(cx: &mut TestAppContext) {
        let toggled = Rc::new(Cell::new(0));
        let (bounds, cx) = probe(cx, {
            let toggled = toggled.clone();
            move || {
                let toggled = toggled.clone();
                Row::new("r", "Launch at login")
                    .on_label_click(move |_, _| toggled.set(toggled.get() + 1))
                    .disabled(true)
                    .into_any_element()
            }
        });
        cx.simulate_click(at(bounds, 24., 22.), Modifiers::none());
        assert_eq!(toggled.get(), 0);
    }

    #[gpui::test]
    fn a_row_without_a_handler_survives_a_click(cx: &mut TestAppContext) {
        let (bounds, cx) = probe(cx, || Row::new("r", "Name").into_any_element());
        cx.simulate_click(at(bounds, 24., 22.), Modifiers::none());
    }
}
