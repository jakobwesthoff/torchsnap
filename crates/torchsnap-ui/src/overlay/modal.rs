// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Modal`: a card over a dimmed scrim that blocks the window behind it.
//!
//! Render a modal as a child of the element it covers, usually the
//! window's root: the scrim is positioned at that element's edges and
//! painted on top of everything else. A modal inside a positioned element
//! covers only that element, and the key contexts of that element and its
//! ancestors apply while the card has focus. Escape runs the cancel handler, Tab stays inside the
//! card (see [`FocusTrap`]), and the primary button has focus when the
//! modal opens, so Enter confirms. Clicking the scrim does nothing: the
//! install review and other confirmations end through a button.
//!
//! The card is a modal dialog for assistive technology. Wrap the content
//! behind it in a [`BehindModal`] so that a screen reader cannot walk into
//! it while the modal is open.
//!
//! The focus trap and the open flag live in keyed window state. They
//! survive re-renders for as long as the same `id` is drawn, and a new
//! `id` is a new modal that takes focus again.
//!
//! When the modal is no longer drawn, focus returns to the element that
//! had it before the modal opened, unless something else took it on
//! purpose. The window root must call [`keep_focus`] for focus to be
//! anywhere when the modal's button leaves. A dialog that is replaced by
//! another one in the same frame (a request that finishes staging, the
//! next one in a queue) remembers the first opener when both pass the
//! same [`Modal::focus_return`] key.
//!
//! [`keep_focus`]: crate::actions::keep_focus

use crate::flex::h_flex;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyBinding, ParentElement, Pixels, Refineable, RenderOnce, SharedString, StyleRefinement,
    Styled, Window, deferred, div, px,
};

use super::focus_trap::FocusTrap;
use crate::a11y::{Accessible, Role};
use crate::actions::Cancel;
use crate::controls::button::Button;
use crate::layout::Handler;
use crate::theme::{self, Metrics, Theme};

/// The key context of the card. Bindings that only apply while a modal
/// has focus name it.
pub const MODAL_CONTEXT: &str = "Modal";

/// The keys a modal binds: Escape cancels. A window registers them once
/// with `cx.bind_keys`.
pub fn bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("escape", Cancel, Some(MODAL_CONTEXT))]
}

/// Where focus goes back to once no modal under the same return key is
/// drawn. Released with the last modal that used the key.
struct FocusReturn {
    opener: Option<FocusHandle>,
}

impl FocusReturn {
    /// Refocuses the opener, but only if focus sits on it or on an
    /// ancestor of it. That is where `keep_focus` leaves focus when the
    /// modal's button disappears. Focus anywhere else was put there by
    /// whoever closed the modal and stays.
    fn restore(&mut self, window: &mut Window, cx: &mut App) {
        let Some(opener) = self.opener.take() else {
            return;
        };
        let on_the_way = window
            .focused(cx)
            .is_some_and(|focused| focused.contains(&opener, window));
        if on_the_way {
            opener.focus(window, cx);
        }
    }
}

/// What a modal keeps between frames.
struct ModalState {
    trap: FocusTrap,
    primary: FocusHandle,
    /// Whether a frame has drawn the modal yet, which is when it takes
    /// focus.
    opened: bool,
}

#[derive(IntoElement)]
pub struct Modal {
    id: ElementId,
    title: SharedString,
    body: Vec<AnyElement>,
    secondary: Vec<Button>,
    primary: Option<Button>,
    on_cancel: Option<Handler>,
    focus_return: Option<ElementId>,
    primary_focus: Option<FocusHandle>,
    scrim_radius: Pixels,
}

impl Modal {
    /// The widest the card grows (28 rem).
    pub const MAX_WIDTH: f32 = 448.0;

    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            body: Vec::new(),
            secondary: Vec::new(),
            primary: None,
            on_cancel: None,
            focus_return: None,
            primary_focus: None,
            scrim_radius: Pixels::ZERO,
        }
    }

    /// Rounds the scrim's corners, for a modal over a rounded element.
    #[must_use]
    pub fn scrim_radius(mut self, radius: Pixels) -> Self {
        self.scrim_radius = radius;
        self
    }

    /// The handle the primary button tracks, for a caller that moves focus
    /// to it later, such as back from a control that left the frame.
    /// Without one the modal keeps its own.
    #[must_use]
    pub fn primary_focus(mut self, handle: FocusHandle) -> Self {
        self.primary_focus = Some(handle);
        self
    }

    /// Names the place focus returns to when the modal closes. Modals
    /// that follow each other without a frame in between and use the same
    /// key return to the element that had focus before the first one.
    /// Without a key, the modal's own `id` is the key.
    #[must_use]
    pub fn focus_return(mut self, key: impl Into<ElementId>) -> Self {
        self.focus_return = Some(key.into());
        self
    }

    /// The main button of the modal. It has focus on open and sits last
    /// in the row, so Tab ends on it.
    #[must_use]
    pub fn primary(mut self, button: Button) -> Self {
        self.primary = Some(button);
        self
    }

    /// A further button, shown left of the primary one.
    #[must_use]
    pub fn secondary(mut self, button: Button) -> Self {
        self.secondary.push(button);
        self
    }

    /// Runs when the user presses Escape.
    #[must_use]
    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for Modal {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

/// The dialog is named by its title and marked modal.
fn accessible(title: &SharedString) -> Accessible {
    Accessible::labelled(Role::Dialog, title.clone()).modal()
}

/// What assistive technology is told about the window behind a modal
/// while the modal is open: nothing, the whole area is hidden. Keyboard
/// focus is trapped by [`FocusTrap`], but a screen reader's cursor is not
/// bound by it.
fn behind_accessible(modal_open: bool) -> Option<Accessible> {
    modal_open.then(|| Accessible::new(Role::Group).hidden())
}

/// Wraps the content a modal covers. While `open`, assistive technology
/// cannot reach it, as a native dialog's parent window is out of reach.
/// GPUI at the pinned revision has no `aria_modal`, so this is how the
/// window behind is taken out of the tree. The wrapper has no look of its
/// own: style it like the content it holds.
#[derive(IntoElement)]
pub struct BehindModal {
    id: ElementId,
    open: bool,
    style: StyleRefinement,
    content: Vec<AnyElement>,
}

impl BehindModal {
    pub fn new(id: impl Into<ElementId>, modal_open: bool) -> Self {
        Self {
            id: id.into(),
            open: modal_open,
            style: StyleRefinement::default(),
            content: Vec::new(),
        }
    }
}

impl Styled for BehindModal {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for BehindModal {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

impl RenderOnce for BehindModal {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // The id is there in both states, so the nodes inside keep their
        // identity when the modal opens and closes.
        let mut wrapper = div().id(self.id);
        wrapper.style().refine(&self.style);
        let wrapper = match behind_accessible(self.open) {
            Some(accessible) => accessible.apply(wrapper),
            None => wrapper,
        };
        wrapper.children(self.content)
    }
}

impl RenderOnce for Modal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let metrics = Theme::of(cx).metrics;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| ModalState {
            trap: FocusTrap::new(cx),
            primary: cx.focus_handle(),
            opened: false,
        });
        let (trap, primary_handle) = {
            let state = state.read(cx);
            let primary = self.primary_focus.clone();
            (
                state.trap.clone(),
                primary.unwrap_or_else(|| state.primary.clone()),
            )
        };
        // The slot is read on the first frame, before the deferred call
        // below moves focus into the modal, so it holds the opener.
        let return_key = self.focus_return.clone().unwrap_or_else(|| self.id.clone());
        window.use_keyed_state((return_key, "focus-return"), cx, |window, cx| {
            cx.on_release_in(window, |slot: &mut FocusReturn, window, cx| {
                slot.restore(window, cx);
            })
            .detach();
            FocusReturn {
                opener: window.focused(cx),
            }
        });

        // The first frame moves focus in: onto the primary button, or onto
        // the first control if there is none or it is disabled. The
        // deferred call runs once this frame is drawn, so the handles
        // are in the window's tab order and focus tree by then.
        let first_frame = state.update(cx, |state, _| !std::mem::replace(&mut state.opened, true));
        if first_frame {
            let (trap, primary_handle) = (trap.clone(), primary_handle.clone());
            window.defer(cx, move |window, cx| {
                primary_handle.focus(window, cx);
                if !trap.handle().contains_focused(window, cx) {
                    trap.focus_first(window, cx);
                }
            });
        }

        let title = div()
            .id((self.id.clone(), "title"))
            .text_size(metrics.text_base.size)
            .line_height(metrics.text_base.line_height)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.text_primary)
            .child(self.title.clone());

        let primary = self
            .primary
            .map(|button| button.track_focus(&primary_handle));
        let footer = h_flex()
            .justify_end()
            .gap(Metrics::space(2.))
            .pt(Metrics::space(1.))
            .children(self.secondary)
            .children(primary);

        let on_cancel = self.on_cancel;
        let card = accessible(&self.title).apply(
            div()
                .id((self.id.clone(), "card"))
                .debug_selector(|| "modal-card".into())
                .key_context(MODAL_CONTEXT)
                .flex()
                .flex_col()
                .gap(Metrics::space(3.))
                .w_full()
                .max_w(px(Self::MAX_WIDTH))
                .min_h_0()
                .p(Metrics::space(4.))
                .rounded(metrics.radius_xl)
                .bg(palette.surface_group)
                .shadow_xl()
                .on_action(move |_: &Cancel, window, cx| {
                    if let Some(on_cancel) = &on_cancel {
                        on_cancel(window, cx);
                    }
                })
                .child(title)
                .children(self.body)
                .child(footer),
        );

        let scrim = div()
            .id((self.id, "scrim"))
            .debug_selector(|| "modal-scrim".into())
            .absolute()
            .inset_0()
            .rounded(self.scrim_radius)
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p(Metrics::space(6.))
            .bg(palette.modal_scrim)
            .child(trap.attach(card));
        deferred(scrim)
    }
}

#[cfg(test)]
#[path = "modal_tests.rs"]
mod tests;
