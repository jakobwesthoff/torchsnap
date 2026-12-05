// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Switch` control: an on/off toggle.

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Toggled, Window, div, prelude::*, px,
};

use crate::a11y::{Accessible, Role};
use crate::theme;

use super::interaction::{Handler, interactive};

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    accessible: Accessible,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

impl Switch {
    pub const HEIGHT: f32 = 24.0;
    pub const WIDTH: f32 = 44.0;
    const THUMB: f32 = 20.0;
    const INSET: f32 = 2.0;

    /// A switch that is `checked` or not. It shows no text, so
    /// `aria_label` names it for assistive technology.
    pub fn new(
        id: impl Into<ElementId>,
        checked: bool,
        aria_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            checked,
            accessible: Accessible::labelled(Role::Switch, aria_label),
            disabled: false,
            on_change: None,
        }
    }

    /// A disabled switch takes no focus and reports no change.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Receives the value the switch asks for, the opposite of the one
    /// it shows. The caller decides whether to show it.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

impl RenderOnce for Switch {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let checked = self.checked;
        let on_change = self.on_change;
        // A click or key press asks for the opposite of what the switch
        // shows; the caller owns the value and decides.
        let handler: Option<Handler> = on_change.map(|on_change| -> Handler {
            Rc::new(move |window, cx| on_change(&!checked, window, cx))
        });

        // TODO: slide the thumb. The animation needs `Theme::reduce_motion`
        // (F2a); until it exists the thumb jumps.
        let thumb = div()
            .size(px(Self::THUMB))
            .flex_none()
            .rounded_full()
            .bg(palette.on_accent)
            .shadow_sm();
        // The off track needs a tone that shows on the surface of a
        // settings row and of a card.
        let track = div()
            .id(self.id)
            .flex()
            .items_center()
            .flex_none()
            .w(px(Self::WIDTH))
            .h(px(Self::HEIGHT))
            .px(px(Self::INSET))
            .rounded_full()
            .bg(if checked {
                palette.accent
            } else {
                palette.surface_active
            })
            .when(checked, |track| track.justify_end())
            .child(thumb)
            .aria_toggled(Toggled::from(checked));
        interactive(self.accessible.apply(track), self.disabled, handler, cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::{
        Count, click, focus_first_tab_stop, press, ring_pixels, target,
    };
    use crate::test_support::{laid_out_height, probe};

    /// A switch showing `checked` that records what it is asked to become.
    fn recording(checked: bool, asked: &Rc<std::cell::RefCell<Vec<bool>>>) -> Switch {
        let asked = asked.clone();
        Switch::new("enabled", checked, "Enabled")
            .on_change(move |value, _, _| asked.borrow_mut().push(*value))
    }

    fn asked() -> Rc<std::cell::RefCell<Vec<bool>>> {
        Rc::default()
    }

    #[gpui::test]
    fn the_switch_takes_its_fixed_size(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(Switch::new("s", false, "Enabled")));
        let bounds = cx.debug_bounds("target").expect("laid out");
        assert_eq!(f32::from(bounds.size.width), Switch::WIDTH);
        assert_eq!(f32::from(bounds.size.height), Switch::HEIGHT);
        let height = laid_out_height(cx, || Switch::new("s", true, "Enabled").into_any_element());
        assert_eq!(height, Switch::HEIGHT);
    }

    #[gpui::test]
    fn a_click_asks_for_the_opposite_value(cx: &mut TestAppContext) {
        for shown in [false, true] {
            let asked = asked();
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
        let asked = asked();
        let (_, cx) = probe(cx, {
            let asked = asked.clone();
            move || target(recording(true, &asked))
        });
        focus_first_tab_stop(cx);
        press(cx, "enter");
        press(cx, "space");
        assert_eq!(*asked.borrow(), [false, false]);
    }

    #[gpui::test]
    fn a_disabled_switch_asks_for_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
        let count = Count::default();
        let (_, cx) = probe(cx, {
            let count = count.clone();
            move || {
                let count = count.clone();
                target(
                    Switch::new("s", false, "Enabled")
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
                Switch::new("s", false, "Enabled")
                    .disabled(true)
                    .into_any_element()
            },
            1,
        );
        assert_eq!(before, after, "a disabled control takes no focus ring");
    }

    #[test]
    fn the_switch_is_a_tab_stop_and_shows_the_focus_ring() {
        let (before, after) =
            ring_pixels(|| Switch::new("s", false, "Enabled").into_any_element(), 1);
        assert!(
            after > before,
            "{before} ring pixels before Tab, {after} after"
        );
    }

    #[test]
    fn the_switch_has_the_switch_role_and_its_label() {
        assert_eq!(
            Switch::new("s", true, "Enabled").accessible(),
            &Accessible::labelled(Role::Switch, "Enabled")
        );
    }
}
