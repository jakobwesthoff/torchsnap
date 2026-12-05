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

mod body;
pub mod words;

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "visual-tests"))]
mod screenshots;

use std::rc::Rc;
use std::sync::Arc;
use torchsnap_core::error::Chain;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, Global, InteractiveElement, IntoElement,
    KeyBinding, ParentElement, Render, ScrollHandle, Styled, Subscription, TitlebarOptions, Window,
    WindowBounds, WindowOptions, actions, div, px, size,
};
use serde_json::json;
use torchsnap_core::updates::state::Phase;
use torchsnap_platform::Opener;
use torchsnap_ui::actions::{FocusNext, FocusPrev, focus_bindings, keep_focus, move_focus};
use torchsnap_ui::markdown::parse::{Document, parse};
use torchsnap_ui::theme;

use self::words::{
    Choice, choices, download_progress, primary, retry_runs_install, state_name, subtitle, title,
};
use crate::models::update::UpdateModel;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};

/// The key context of the window root.
pub const CONTEXT: &str = "UpdateWindow";

/// The window's size and the smallest it can be resized to.
pub const WINDOW_SIZE: (f32, f32) = (560.0, 480.0);
pub const MINIMUM_SIZE: (f32, f32) = (460.0, 360.0);

actions!(
    update_window,
    [
        /// Closes the window.
        Dismiss,
        /// Presses the button of the phase that Return stands for.
        PressPrimary,
    ]
);

pub fn bindings() -> Vec<KeyBinding> {
    let mut bindings = focus_bindings(CONTEXT);
    bindings.push(KeyBinding::new("escape", Dismiss, Some(CONTEXT)));
    bindings.push(KeyBinding::new("enter", PressPrimary, Some(CONTEXT)));
    bindings
}

/// What the window calls besides the model.
#[derive(Clone)]
struct Services {
    opener: Arc<dyn Opener>,
}

impl Global for Services {}

/// Registers the window. The model is the process-wide one of
/// `update::init`.
pub fn init(cx: &mut App) {
    let opener = cx
        .global::<crate::app_state::AppState>()
        .platform
        .opener
        .clone();
    init_with(opener, cx);
}

/// `init` with the opener the links and the download button use.
pub fn init_with(opener: Arc<dyn Opener>, cx: &mut App) {
    cx.set_global(Services { opener });
    registry::register::<UpdateWindow>(cx);
}

/// One release of the notes, parsed once per offer.
struct NoteSection {
    heading: String,
    document: Rc<Document>,
}

pub struct UpdateWindow {
    model: Entity<UpdateModel>,
    opener: Arc<dyn Opener>,
    focus: FocusHandle,
    notes_scroll: ScrollHandle,
    /// The notes of the offer on show and the version they belong to.
    notes: Vec<NoteSection>,
    notes_for: Option<String>,
    /// Every release's notes as one Markdown text, for the copy button.
    notes_text: String,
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
            cx.observe(&model, |this, _, cx| {
                this.refresh_notes(cx);
                cx.notify();
            }),
            keep_focus(&focus, window, cx),
        ];
        let mut this = Self {
            model,
            opener,
            focus,
            notes_scroll: ScrollHandle::new(),
            notes: Vec::new(),
            notes_for: None,
            notes_text: String::new(),
            _subscriptions: subscriptions,
        };
        this.refresh_notes(cx);
        this
    }

    fn phase(&self, cx: &App) -> Phase {
        self.model.read(cx).phase().clone()
    }

    /// Parses the notes again when the offer changed.
    fn refresh_notes(&mut self, cx: &App) {
        let Phase::Available(available) = self.model.read(cx).phase() else {
            self.notes.clear();
            self.notes_for = None;
            self.notes_text.clear();
            return;
        };
        if self.notes_for.as_deref() == Some(&available.version) {
            return;
        }
        self.notes_for = Some(available.version.clone());
        self.notes = available
            .releases
            .iter()
            .map(|release| NoteSection {
                heading: match &release.date {
                    Some(date) => format!("{} ({date})", release.version),
                    None => release.version.clone(),
                },
                document: Rc::new(parse(&release.notes)),
            })
            .collect();
        self.notes_text = available
            .releases
            .iter()
            .map(|release| format!("## {}\n\n{}", release.version, release.notes))
            .collect::<Vec<_>>()
            .join("\n\n");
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
                if let Phase::Available(available) = self.phase(cx) {
                    open_url(&self.opener, &available.download_url, cx);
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

/// Opens `url` on GPUI's background pool: the platform call goes through
/// Launch Services and may take a moment.
fn open_url(opener: &Arc<dyn Opener>, url: &str, cx: &App) {
    let opener = opener.clone();
    let url = url.to_owned();
    cx.background_executor()
        .spawn(async move {
            if let Err(error) = opener.open_url(&url) {
                log::warn!("cannot open {url}: {}", Chain(&error));
            }
        })
        .detach();
}

impl Focusable for UpdateWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl WindowSpec for UpdateWindow {
    const ID: WindowId = WindowId::Update;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Update).then_some(())
    }

    fn options((): &Self::Params, cx: &App) -> WindowOptions {
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Software Update".into()),
                ..TitlebarOptions::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
                cx,
            ))),
            window_min_size: Some(size(px(MINIMUM_SIZE.0), px(MINIMUM_SIZE.1))),
            ..WindowOptions::default()
        }
    }

    fn build((): Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(window, cx)
    }

    fn reopen(&mut self, (): Self::Params, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    fn snapshot(&self, cx: &App) -> serde_json::Value {
        let phase = self.model.read(cx).phase();
        json!({
            "state": state_name(phase),
            "step": match phase {
                Phase::Failed { step, .. } => Some(step.name()),
                _ => None,
            },
            "title": title(phase),
            "subtitle": subtitle(phase),
            "choices": choices(phase).into_iter().map(Choice::label).collect::<Vec<_>>(),
            "primary": primary(phase).map(Choice::label),
            "releases": self.notes.len(),
            "progress": match phase {
                Phase::Downloading { downloaded, total, .. } => {
                    Some(download_progress(*downloaded, *total))
                }
                _ => None,
            },
        })
    }
}

impl Render for UpdateWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let phase = self.phase(cx);
        let this = cx.weak_entity();

        let buttons = choices(&phase).into_iter().map(|choice| {
            let this = this.clone();
            body::button(choice, primary(&phase) == Some(choice), move |_, cx| {
                torchsnap_ui::released::ignore_released(
                    this.update(cx, |this, cx| this.choose(choice, cx)),
                );
            })
        });

        theme::window_root(cx)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &PressPrimary, window, cx| {
                this.press_primary(window, cx);
            }))
            .on_action(cx.listener(|_, _: &FocusNext, window, cx| move_focus(true, window, cx)))
            .on_action(cx.listener(|_, _: &FocusPrev, window, cx| move_focus(false, window, cx)))
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(24.))
            .bg(palette.surface)
            .child(body::header(&phase))
            .child(body::content(self, &phase, cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .gap(px(8.))
                    .children(buttons),
            )
    }
}
