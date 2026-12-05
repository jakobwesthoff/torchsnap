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

use crate::text::label::{StepStyled, TextStep};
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
                .text_step_size(TextStep::Control, &crate::theme::metrics(cx))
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
#[path = "disclosure_tests.rs"]
mod tests;
