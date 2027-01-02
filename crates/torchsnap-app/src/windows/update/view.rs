// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update window's view: the header, the content of the phase and the
//! footer buttons.

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, Styled, Subscription, Window, px,
};
use torchsnap_ui::actions::{FocusCycling as _, keep_focus};
use torchsnap_ui::flex::{h_flex, v_flex};
use torchsnap_ui::theme;
use torchsnap_updates::state::Phase;

use super::components::body;
use super::keys::{Dismiss, PressPrimary};
use super::words::{Choice, choices, download_url, primary, retry_runs_install};
use super::{CONTEXT, Services};
use crate::models::update::UpdateModel;
use crate::services::opener_jobs::OpenerJobs;
use crate::shell::chrome::window_chrome;
use crate::shell::registry;
use crate::shell::spec::WindowId;

pub struct UpdateWindow {
    pub(in crate::windows::update) model: Entity<UpdateModel>,
    pub(in crate::windows::update) opener: OpenerJobs,
    pub(super) focus: FocusHandle,
    pub(in crate::windows::update) notes_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl UpdateWindow {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = crate::app::update::model(cx);
        let Services { opener } = cx.global::<Services>().clone();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // The registry has no close hook, and the window can go by the
        // title bar, a key or a button. The release of the root is the one
        // point they share.
        let closing = model.clone();
        cx.on_release(move |_, cx| closing.update(cx, |model, _| model.window_closed()))
            .detach();
        // The footer buttons change with the phase. When the one that has
        // focus goes, focus returns to the window so that Escape and Return
        // still reach it.
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            keep_focus(&focus, window, cx),
        ];
        Self {
            model,
            opener,
            focus,
            notes_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    fn phase(&self, cx: &App) -> Phase {
        self.model.read(cx).phase().clone()
    }

    fn choose(&mut self, choice: Choice, cx: &mut Context<Self>) {
        match choice {
            Choice::Close | Choice::Later | Choice::Ok => self.close(cx),
            Choice::Retry if retry_runs_install(&self.phase(cx)) => {
                self.model.update(cx, |model, cx| model.install(cx));
            }
            Choice::CheckNow | Choice::Retry => {
                self.model.update(cx, |model, cx| model.check_now(cx));
            }
            Choice::SkipVersion => {
                self.model.update(cx, |model, cx| model.skip_version(cx));
                self.close(cx);
            }
            Choice::Install => self.model.update(cx, |model, cx| model.install(cx)),
            Choice::Download => {
                if let Some(url) = download_url(&self.phase(cx)) {
                    open_url(&self.opener, url, cx);
                }
            }
        }
    }

    /// Closes after the current update of the window ends: a window cannot
    /// remove itself from inside its own event handler.
    fn close(&self, cx: &mut Context<Self>) {
        cx.defer(|cx| {
            registry::close(WindowId::Update, cx);
        });
    }

    fn press_primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus_is_on_a_button = window
            .focused(cx)
            .is_some_and(|focused| focused != self.focus);
        match primary(&self.phase(cx)) {
            Some(choice) if !focus_is_on_a_button => self.choose(choice, cx),
            // Let the focused button take its own Return.
            _ => cx.propagate(),
        }
    }
}

/// Opens `url` through the platform's opener on core's blocking pool: the
/// call goes through Launch Services and may take a moment.
pub(in crate::windows::update) fn open_url(opener: &OpenerJobs, url: &str, cx: &App) {
    opener.open_url(url, cx).detach();
}

impl Focusable for UpdateWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for UpdateWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = self.phase(cx);
        let this = cx.weak_entity();

        let button = |choice: Choice| {
            let this = this.clone();
            body::button(choice, primary(&phase) == Some(choice), move |_, cx| {
                torchsnap_ui::released::ignore_released(
                    this.update(cx, |this, cx| this.choose(choice, cx)),
                );
            })
        };
        let (left, right): (Vec<_>, Vec<_>) = choices(&phase)
            .into_iter()
            .partition(|choice| choice.stands_left());

        theme::window_root(cx)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &PressPrimary, window, cx| {
                this.press_primary(window, cx);
            }))
            .focus_cycling(cx)
            .child(
                window_chrome(WindowId::Update)
                    .title(WindowId::Update.title())
                    .child(
                        v_flex()
                            .size_full()
                            .gap(px(16.))
                            .p(px(24.))
                            .child(body::header(&phase))
                            .child(body::content(self, &phase, cx))
                            .child(
                                h_flex()
                                    .flex_none()
                                    .justify_between()
                                    .gap(px(8.))
                                    .child(
                                        h_flex().gap(px(8.)).children(left.into_iter().map(button)),
                                    )
                                    .child(
                                        h_flex()
                                            .gap(px(8.))
                                            .children(right.into_iter().map(button)),
                                    ),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
