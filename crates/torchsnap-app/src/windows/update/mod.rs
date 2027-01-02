// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update window ("Software Update").
//!
//! One view per `Phase` of the `UpdateModel`: the window owns no update
//! state, it shows what the model mirrors and forwards each button to the
//! model. Closing the window never cancels work: a download or install
//! that runs keeps its phase, and the model learns of every close through
//! `window_closed` (the tray then names an offered update).
//!
//! Keys: Escape closes, Return presses the phase's primary button. Return
//! on a focused button is that button's own press, so the window's Return
//! only acts while no button has focus.

mod components;
mod keys;
mod window;
pub mod words;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod screenshots;

use torchsnap_ui::flex::{h_flex, v_flex};

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Global, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollHandle, Styled, Subscription, Window, px,
};
use torchsnap_ui::actions::{FocusCycling as _, keep_focus};
use torchsnap_ui::theme;
use torchsnap_updates::state::Phase;

use self::components::body;
pub use self::keys::keys;
use self::keys::{Dismiss, PressPrimary};
pub use self::window::{init, init_with};
use self::words::{Choice, choices, download_url, primary, retry_runs_install};
use crate::models::opener_jobs::OpenerJobs;
use crate::models::update::UpdateModel;
use crate::shell::chrome::window_chrome;
use crate::shell::registry;
use crate::shell::spec::WindowId;

/// The key context of the window root.
pub const CONTEXT: &str = "UpdateWindow";

/// The window's size and the smallest it can be resized to.
/// The minimum width holds the widest row of buttons, that of an offer
/// that can install.
pub const WINDOW_SIZE: (f32, f32) = (640.0, 480.0);
pub const MINIMUM_SIZE: (f32, f32) = (600.0, 360.0);

/// What the window calls besides the model.
#[derive(Clone)]
struct Services {
    opener: OpenerJobs,
}

impl Global for Services {}

pub struct UpdateWindow {
    model: Entity<UpdateModel>,
    opener: OpenerJobs,
    focus: FocusHandle,
    notes_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl UpdateWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = crate::update::model(cx);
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
fn open_url(opener: &OpenerJobs, url: &str, cx: &App) {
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
