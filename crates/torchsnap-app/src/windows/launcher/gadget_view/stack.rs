// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The way back from a view: Escape, and the stack of what a view opened
//! by an action or by another view came from.
//!
//! A view a typed prefix opened stands alone: Escape clears the text
//! after the prefix, then removes the prefix. A view an action of the
//! result list opened goes back to that list with its query and its
//! selected row; one another view opened goes back to that view, which
//! opens again from its gadget's state with the text and the selection it
//! had. Writing a remembered text into the field never routes it: the
//! launcher stores the text as its query first, so the field's change
//! handler sees nothing new.

use gpui::{App, Context, Focusable as _, Window};
use torchsnap_base::settings::keys;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::host_api::commands::types::ViewRequest;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui::text::editor_state::single_line;

use super::ViewOpening;
use crate::windows::launcher::escape::{self, Activation, EscapeMode, EscapeOutcome, EscapeState};

use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::windows::launcher::{Launcher, Stop, lifecycle};

/// The most view levels the stack keeps below the view that shows. A
/// fifth replaces the top one.
pub(in crate::windows::launcher) const MAX_STACK: usize = 4;

/// What a Back returns to.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::windows::launcher) enum StackLevel {
    /// The result list an action opened a view from: its query, the row
    /// that was selected, by source and id, and how the list came about.
    Results {
        query: String,
        row: Option<EntryRef>,
        activation: Activation,
    },
    /// A view that opened another view.
    View {
        gadget: GadgetId,
        view: String,
        argument: Option<String>,
        /// The text the field held.
        text: String,
        /// The text after the prefix, the query the view had.
        query: String,
        /// The item the view had selected, with the key path of the list,
        /// grid or tabgroup that held it.
        selected: Option<crate::ports::launcher::RememberedItem>,
        activation: Activation,
    },
}

/// Where an `open-view` came from.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::windows::launcher) enum OpenOrigin {
    /// An action of the result list or its inline.
    Results,
    /// An action or an effect of the view that shows.
    View,
    /// A global shortcut.
    Shortcut,
}

/// A view an `open-view` asks for.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::windows::launcher) struct RequestedView {
    pub(in crate::windows::launcher) gadget: GadgetId,
    pub(in crate::windows::launcher) view: String,
    pub(in crate::windows::launcher) argument: Option<String>,
    pub(in crate::windows::launcher) query: String,
}

impl RequestedView {
    /// The view of `gadget` that `request` names. Without a text of its own
    /// it opens with an empty one.
    pub(in crate::windows::launcher) fn of(gadget: GadgetId, request: ViewRequest) -> Self {
        Self {
            gadget,
            view: request.view,
            argument: request.argument,
            query: request.query.unwrap_or_default(),
        }
    }
}

/// Shows the launcher on the view of `gadget` that `request` names, as a
/// global shortcut asks. Escape at the view dismisses the launcher.
pub fn show_with_view(gadget: GadgetId, request: ViewRequest, cx: &mut gpui::App) {
    // The view opens in the window the show leaves, which may exist only
    // on a later turn. A failed show is logged by the registry.
    registry::open_then(
        OpenRequest::Launcher,
        move |outcome, cx| {
            if outcome.is_ok() {
                open_shortcut_view(gadget, request, cx);
            }
        },
        cx,
    );
}

fn open_shortcut_view(gadget: GadgetId, request: ViewRequest, cx: &mut gpui::App) {
    let Some(handle) = lifecycle::launcher_window(cx) else {
        log::warn!(
            gadget:% = gadget, view:% = request.view; "Could not show the view {}: there is no launcher window",
            request.view
        );
        return;
    };
    let stamp = lifecycle::interaction(cx).bump();
    torchsnap_ui::released::ignore_released(handle.update(cx, |launcher, window, cx| {
        launcher.open_requested_view(
            RequestedView::of(gadget, request),
            OpenOrigin::Shortcut,
            stamp,
            window,
            cx,
        );
    }));
}

impl Launcher {
    /// Writes `text` into the field without routing it or starting a
    /// search: the launcher takes it as its query first, so the field's
    /// change handler finds nothing new. A gadget's text goes through
    /// [`single_line`] before, since the field changes any other text.
    /// The list such text shows counts as plain; a caller that restores a
    /// search prefix's list sets its activation after.
    pub(in crate::windows::launcher) fn write_field(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.query = text.to_owned();
        self.search_activation = Activation::Plain;
        self.input
            .update(cx, |input, cx| input.set_text(text, window, cx));
    }

    /// Whether an overlay takes Escape: the host's confirmation, or the
    /// overlay of the view's tree.
    pub(in crate::windows::launcher) fn overlay_open(&self) -> bool {
        self.confirm.is_some()
            || self
                .view
                .as_ref()
                .and_then(|open| open.shown_tree())
                .is_some_and(|tree| tree.actions.overlay.is_some())
    }

    /// The field's text after the prefix, and how the launcher's state
    /// came about.
    fn escape_inputs(&self) -> (String, Activation) {
        match &self.view {
            Some(open) => (open.query.clone(), open.activation.clone()),
            None => match &self.search_activation {
                // A field without the prefix is no longer the prefix's list.
                Activation::Prefix { prefix } if !self.query.starts_with(prefix.as_str()) => {
                    (self.query.clone(), Activation::Plain)
                }
                Activation::Prefix { prefix } => (
                    self.query
                        .strip_prefix(prefix.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    self.search_activation.clone(),
                ),
                other => (self.query.clone(), other.clone()),
            },
        }
    }

    /// The user's Escape setting, read from the settings model so a choice
    /// made a moment ago counts before it is saved.
    fn escape_mode(cx: &App) -> EscapeMode {
        lifecycle::services(cx)
            .settings
            .read(cx)
            .get::<keys::LauncherEscape>()
    }

    /// What Escape does now, with focus on a control of the card other
    /// than the field when `in_content`.
    pub(in crate::windows::launcher) fn escape_outcome(
        &self,
        in_content: bool,
        window: Option<&Window>,
        cx: &App,
    ) -> EscapeOutcome {
        let (query, activation) = self.escape_inputs();
        escape::escape_outcome(&EscapeState {
            overlay_open: self.overlay_open(),
            focus_in_surface: in_content,
            field_empty: self.query.is_empty(),
            query_after_prefix: &query,
            field_differs: self.field_differs(window, cx),
            activation: &activation,
            mode: Self::escape_mode(cx),
        })
    }

    /// The footer's words for Escape. Under a view's overlay they name the
    /// button Escape answers as, such as a dialog's cancel button or, in a
    /// dialog without one, its confirm button.
    pub(in crate::windows::launcher) fn escape_hint(
        &self,
        in_content: bool,
        window: Option<&Window>,
        cx: &App,
    ) -> String {
        let outcome = self.escape_outcome(in_content, window, cx);
        let button = self
            .view
            .as_ref()
            .and_then(|open| open.shown_tree())
            .and_then(|tree| tree.actions.overlay.as_ref()?.escape_label.as_ref())
            .filter(|_| outcome == EscapeOutcome::CloseOverlay && self.confirm.is_none());
        match button {
            Some(label) => label.as_str().to_owned(),
            None => escape::hint(outcome).to_owned(),
        }
    }

    /// Whether the search field's text is not the search the open view
    /// shows: it displays a preview, or the user began to edit one (a cursor
    /// key adopted it) and has not changed the text yet. See
    /// `OpenedView::query_preview`.
    fn field_differs(&self, window: Option<&Window>, cx: &App) -> bool {
        let Some(open) = &self.view else {
            return false;
        };
        let text = self.input.read(cx).text();
        text != open.shown_query() || open.query_preview(text, window).is_some()
    }

    /// Escape on a field that differs from the search: a shown preview is
    /// dismissed until the selection moves, and a preview the user began to
    /// edit gives way to the query. Neither tells the view anything, as the
    /// view's query never changed.
    fn restore_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.view.as_mut() else {
            return;
        };
        let text = self.input.read(cx).text().to_string();
        if open.query_preview(&text, Some(&*window)).is_some() {
            open.preview_dismissed = true;
            cx.notify();
        } else {
            let shown = open.shown_query();
            self.input
                .update(cx, |input, cx| input.set_text(&shown, window, cx));
        }
    }

    /// Escape.
    pub(in crate::windows::launcher) fn escape(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_content = self.content_focused(window, cx);
        match self.escape_outcome(in_content, Some(&*window), cx) {
            EscapeOutcome::RestoreQuery => self.restore_query(window, cx),
            EscapeOutcome::ClearQuery => {
                // Only the Prefix mode keeps a prefix; the change routes as
                // typing would.
                let keep = match (Self::escape_mode(cx), self.escape_inputs().1) {
                    (EscapeMode::Prefix, Activation::Prefix { prefix }) => prefix,
                    _ => String::new(),
                };
                self.input
                    .update(cx, |input, cx| input.set_text(&keep, window, cx));
            }
            EscapeOutcome::RemovePrefix => {
                self.input
                    .update(cx, |input, cx| input.set_text("", window, cx));
            }
            EscapeOutcome::Dismiss => cx.defer(lifecycle::dismiss),
            EscapeOutcome::Back => self.go_back(window, cx),
            EscapeOutcome::CloseOverlay if self.confirm.is_some() => self.cancel_confirmation(cx),
            EscapeOutcome::CloseOverlay => self.dismiss_painted_overlay(window, cx),
            EscapeOutcome::FocusQuery => {
                window.focus(&self.input.focus_handle(cx), cx);
                cx.notify();
            }
        }
    }

    /// Escape under the view's overlay with the focus outside its dialog,
    /// on the field or nowhere after the focused button left the tree: the
    /// overlay's dismiss command runs as the dialog's own Escape would run
    /// it, and the field takes the focus, so the keys that follow reach the
    /// view whether the gadget's next tree still shows the overlay or not.
    fn dismiss_painted_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The dialog on screen is the painted tree's; one without a
        // dismiss command sends nothing, as its own Escape does.
        let dismissed = self.view.as_ref().and_then(|open| {
            let (version, tree) = open.painted.as_ref()?;
            let overlay = tree
                .actions
                .overlay
                .as_ref()
                .filter(|overlay| overlay.dismiss.is_some())?;
            Some((open.session.id(), *version, overlay.path.clone()))
        });
        if let Some((session, version, path)) = dismissed {
            self.dismiss_view_overlay(session, version, &path, cx);
        }
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    /// One level down the stack: the view that shows closes, and the level
    /// below shows again.
    pub(in crate::windows::launcher) fn go_back(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_view(cx);
        match self.stack.pop() {
            Some(StackLevel::Results {
                query,
                row,
                activation,
            }) => {
                self.restore_results(query, row, activation, window, cx);
            }
            Some(StackLevel::View {
                gadget,
                view,
                argument,
                text,
                query,
                selected,
                activation,
            }) => {
                self.write_field(&text, window, cx);
                self.open_view_with(
                    ViewOpening {
                        gadget,
                        view,
                        argument,
                        query,
                        stamp: None,
                        rebuild: true,
                        activation,
                        remembered: selected,
                    },
                    window,
                    cx,
                );
            }
            // Nothing below: the plain launcher.
            None => {
                self.write_field("", window, cx);
                self.start_search(String::new(), cx);
            }
        }
        cx.notify();
    }

    /// Shows a level of results again: its text in the field, its search,
    /// and the row to select once that search brings it.
    fn restore_results(
        &mut self,
        query: String,
        row: Option<EntryRef>,
        activation: Activation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.write_field(&query, window, cx);
        self.search_activation = activation;
        self.start_search(query, cx);
        self.remembered_row = row;
    }

    /// A session ended without the launcher closing it: every level of the
    /// stack belongs to the same gadget, so all go, and the launcher shows
    /// the bottom level. `ended` is how the ended view came about.
    pub(in crate::windows::launcher) fn return_to_bottom(
        &mut self,
        ended: Option<Activation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bottom = std::mem::take(&mut self.stack).into_iter().next();
        let bottom_activation = match &bottom {
            Some(StackLevel::View { activation, .. }) => Some(activation.clone()),
            Some(StackLevel::Results { .. }) => Some(Activation::Action),
            None => ended,
        };
        match (bottom, bottom_activation) {
            (
                Some(StackLevel::Results {
                    query,
                    row,
                    activation,
                }),
                _,
            ) => self.restore_results(query, row, activation, window, cx),
            (_, Some(Activation::Shortcut)) => {
                self.write_field("", window, cx);
                self.search_activation = Activation::Plain;
                self.start_search(String::new(), cx);
            }
            // A typed prefix keeps the text of the bottom level's field and
            // shows the plain list for it without routing it again: a view
            // that failed may still route, and opening it again would loop
            // without the user.
            (bottom, _) => {
                let text = match bottom {
                    Some(StackLevel::View { text, .. }) => text,
                    _ => self.query.clone(),
                };
                self.write_field(&text, window, cx);
                self.start_search(text, cx);
            }
        }
    }

    /// Opens the view an `open-view` asked for. A view its gadget holds a
    /// prefix for opens as if the prefix and the query were typed, with
    /// the stack cleared; any other view stacks on what showed.
    pub(in crate::windows::launcher) fn open_requested_view(
        &mut self,
        request: RequestedView,
        origin: OpenOrigin,
        stamp: UserStamp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let RequestedView {
            gadget,
            view,
            argument,
            query,
        } = request;
        let query = single_line(&query);
        if let Some(prefix) = self.view_prefix(&gadget, &view, cx) {
            let text = format!("{prefix}{query}");
            self.write_field(&text, window, cx);
            self.close_view(cx);
            self.stack.clear();
            self.open_view_with(
                ViewOpening {
                    gadget,
                    view,
                    argument,
                    query,
                    stamp: Some(stamp),
                    rebuild: false,
                    activation: Activation::Prefix { prefix },
                    remembered: None,
                },
                window,
                cx,
            );
            return;
        }
        let activation = match origin {
            OpenOrigin::Results => {
                self.stack.clear();
                self.stack.push(StackLevel::Results {
                    query: self.query.clone(),
                    activation: self.search_activation.clone(),
                    row: self.selected_entry().map(|entry| entry.entry_ref()),
                });
                Activation::Action
            }
            OpenOrigin::View => {
                if let Some(level) = self.view_level(window) {
                    if self.stack.len() >= MAX_STACK {
                        self.stack.pop();
                    }
                    self.stack.push(level);
                }
                Activation::FromView
            }
            OpenOrigin::Shortcut => {
                self.stack.clear();
                Activation::Shortcut
            }
        };
        self.close_view(cx);
        self.write_field(&query, window, cx);
        self.open_view_with(
            ViewOpening {
                gadget,
                view,
                argument,
                query,
                stamp: Some(stamp),
                rebuild: false,
                activation,
                remembered: None,
            },
            window,
            cx,
        );
    }

    /// The prefix that routes to `gadget`'s view `view`, when the gadget
    /// holds one: `route` of that prefix finds this very view.
    fn view_prefix(&self, gadget: &GadgetId, view: &str, cx: &Context<Self>) -> Option<String> {
        let port = &lifecycle::services(cx).port;
        let prefix = port.view_prefix(gadget, view)?;
        match port.route(&prefix) {
            crate::ports::launcher::Route::View {
                gadget: owner,
                view: routed,
                ..
            } if owner == *gadget && routed == view => Some(prefix),
            _ => None,
        }
    }

    /// The level the view that shows in `window` leaves on the stack.
    fn view_level(&self, window: &Window) -> Option<StackLevel> {
        let open = self.view.as_ref()?;
        Some(StackLevel::View {
            gadget: open.session.gadget().clone(),
            view: open.view.clone(),
            argument: open.argument.clone(),
            text: self.query.clone(),
            query: open.query.clone(),
            selected: open.keyboard.remembered(Some(window)),
            activation: open.activation.clone(),
        })
    }

    /// Selects the row remembered for a way back once its search brings it
    /// again.
    pub(in crate::windows::launcher) fn select_remembered_row(&mut self) {
        let Some(remembered) = &self.remembered_row else {
            return;
        };
        let found = self.results.position(&remembered.gadget, &remembered.item);
        if let Some(index) = found {
            self.stop = Stop::Row;
            self.user_moved = true;
            self.list.select(index, self.results.len());
            self.remembered_row = None;
        }
    }
}
