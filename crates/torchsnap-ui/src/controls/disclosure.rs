// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Disclosure` control: a chevron row that shows or hides its
//! content, used for permissions and log metadata.
//!
//! The open flag lives in keyed window state, so a form built from data
//! holds no entity per disclosure. It survives re-renders for as long as
//! the same `id` is drawn and starts again from `default_open` under a
//! new one.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px, svg,
};

use crate::a11y::{Accessible, Role};
use crate::layout::{Handler, tab_stop_button};

use super::interaction::Ring;
use crate::theme;

/// Receives the new open state after each toggle.
type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Disclosure {
    id: ElementId,
    label: SharedString,
    default_open: bool,
    on_toggle: Option<ToggleHandler>,
    content: Vec<AnyElement>,
}

impl Disclosure {
    /// The height of the header row.
    pub const HEIGHT: f32 = 32.0;

    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            default_open: false,
            on_toggle: None,
            content: Vec::new(),
        }
    }

    /// Whether the content shows before the user has toggled it.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Runs after each toggle with the new state.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for Disclosure {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

const CHEVRON_RIGHT: &str = "heroicons/chevron-right.svg";
const CHEVRON_DOWN: &str = "heroicons/chevron-down.svg";

/// The chevron points down while the content shows and right while it is
/// hidden.
fn chevron(open: bool) -> &'static str {
    if open { CHEVRON_DOWN } else { CHEVRON_RIGHT }
}

/// The header is a button named by its label; the open state is announced
/// separately as `expanded`.
fn accessible(label: &SharedString) -> Accessible {
    Accessible::labelled(Role::Button, label.clone())
}

impl RenderOnce for Disclosure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let default_open = self.default_open;
        let state = window.use_keyed_state(self.id.clone(), cx, move |_, _| default_open);
        let open = *state.read(cx);

        let on_toggle = self.on_toggle;
        let toggle: Handler = Rc::new({
            let state = state.clone();
            move |window, cx| {
                let now_open = state.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                    *open
                });
                if let Some(on_toggle) = &on_toggle {
                    on_toggle(&now_open, window, cx);
                }
            }
        });

        let ring = Ring::kept((self.id.clone(), "header-focus"), 6., window, cx);
        let header = accessible(&self.label).apply(
            tab_stop_button((self.id.clone(), "header"), toggle, ring, cx)
                .debug_selector(|| "disclosure-header".into())
                .aria_expanded(open)
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(Self::HEIGHT))
                .px(px(6.))
                .rounded(px(6.))
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(palette.text_secondary)
                .hover(|style| style.bg(palette.selection.opacity(0.5)))
                .child(
                    svg()
                        .path(chevron(open))
                        .size(px(14.))
                        .flex_none()
                        .text_color(palette.text_muted),
                )
                .child(self.label),
        );

        div()
            .id(self.id)
            .flex()
            .flex_col()
            .flex_none()
            .child(header)
            .when(open, |disclosure| {
                disclosure.child(div().pl(px(26.)).children(self.content))
            })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{
        Bounds, InteractiveElement, IntoElement, Modifiers, Pixels, Styled, TestAppContext, div, px,
    };

    use super::*;
    use crate::controls::testing::press;
    use crate::test_support::{laid_out_height, probe};

    fn body() -> gpui::Stateful<gpui::Div> {
        div().id("body").h(px(20.)).debug_selector(|| "body".into())
    }

    #[test]
    fn the_chevron_follows_the_state() {
        assert_eq!(chevron(true), CHEVRON_DOWN);
        assert_eq!(chevron(false), CHEVRON_RIGHT);
    }

    #[test]
    fn the_header_is_a_button_named_by_its_label() {
        assert_eq!(
            accessible(&"Permissions".into()),
            Accessible::labelled(Role::Button, "Permissions")
        );
    }

    #[gpui::test]
    fn closed_it_is_a_header_and_open_it_adds_its_content(cx: &mut TestAppContext) {
        let closed = laid_out_height(cx, || {
            Disclosure::new("d", "Permissions")
                .child(body())
                .into_any_element()
        });
        assert_eq!(closed, Disclosure::HEIGHT);
        let open = laid_out_height(cx, || {
            Disclosure::new("d", "Permissions")
                .default_open(true)
                .child(body())
                .into_any_element()
        });
        assert_eq!(open, Disclosure::HEIGHT + 20.0);
    }

    fn header(cx: &mut gpui::VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds("disclosure-header").expect("the header")
    }

    fn content_shows(cx: &mut gpui::VisualTestContext) -> bool {
        cx.debug_bounds("body").is_some()
    }

    #[gpui::test]
    fn a_click_toggles_and_reports_the_new_state(cx: &mut TestAppContext) {
        let toggles = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let toggles = toggles.clone();
            move || {
                let toggles = toggles.clone();
                Disclosure::new("d", "Permissions")
                    .on_toggle(move |open, _, _| toggles.borrow_mut().push(*open))
                    .child(body())
                    .into_any_element()
            }
        });
        assert!(!content_shows(cx));
        let at = header(cx).center();
        cx.simulate_click(at, Modifiers::none());
        assert!(content_shows(cx));
        cx.simulate_click(at, Modifiers::none());
        assert!(!content_shows(cx));
        assert_eq!(*toggles.borrow(), [true, false]);
    }

    #[gpui::test]
    fn the_header_is_a_tab_stop_that_toggles_on_enter_and_space(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            Disclosure::new("d", "Permissions")
                .child(body())
                .into_any_element()
        });
        cx.update(|window, cx| window.focus_next(cx));
        press(cx, "enter");
        assert!(content_shows(cx));
        press(cx, "space");
        assert!(!content_shows(cx));
        cx.simulate_keystrokes("a");
        assert!(!content_shows(cx));
    }

    #[gpui::test]
    fn the_ring_stands_off_the_header_with_grown_corners(cx: &mut TestAppContext) {
        use crate::controls::testing::{focus_first_tab_stop, ring_quad};
        use crate::focus_ring::REACH;

        let (_, cx) = probe(cx, || {
            Disclosure::new("d", "Permissions").into_any_element()
        });
        let header = cx.debug_bounds("disclosure-header").expect("laid out");
        focus_first_tab_stop(cx);
        let (ring, radius) = ring_quad(cx).expect("a ring after Tab");
        let reach = px(REACH);
        assert_eq!(ring.origin, header.origin - gpui::point(reach, reach));
        assert_eq!(ring.size, header.size + gpui::size(reach * 2., reach * 2.));
        assert_eq!(radius, 6. + REACH);
    }

    #[test]
    fn a_focused_header_shows_the_focus_ring() {
        let (before, after) = crate::controls::testing::ring_pixels(
            || Disclosure::new("d", "Permissions").into_any_element(),
            1,
        );
        assert!(
            after > before,
            "{before} ring pixels before Tab, {after} after"
        );
    }

    #[gpui::test]
    fn the_state_survives_a_re_render_and_ends_with_the_id(cx: &mut TestAppContext) {
        let generation = Rc::new(Cell::new(0_usize));
        let (_, cx) = probe(cx, {
            let generation = generation.clone();
            move || {
                Disclosure::new(("d", generation.get()), "Permissions")
                    .child(body())
                    .into_any_element()
            }
        });
        let at = header(cx).center();
        cx.simulate_click(at, Modifiers::none());
        assert!(content_shows(cx));

        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(content_shows(cx), "same id keeps the state");

        generation.set(1);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(!content_shows(cx), "a new id starts from the default");
    }
}
