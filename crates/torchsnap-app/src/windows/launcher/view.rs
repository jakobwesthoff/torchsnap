// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's view in the launcher: typing a view's prefix opens it in
//! place of the result list, the text after the prefix goes to the view
//! as it is typed, and a text the prefix no longer starts closes it.
//!
//! The session lives in the host; the launcher keeps what it shows of
//! it: the last good tree, what is wrong, and whether the view still
//! works on something the user sent. Every port call of a session
//! changes the host's table and returns, so the launcher makes them on
//! the main thread in the order of the input.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Task};

use super::{FooterLine, Launcher, gadget_effects, session};
use crate::ports::launcher::{
    OpenViewRequest, Route, ViewEnd, ViewInput, ViewMessage, ViewSession, ViewTree,
};

/// How long a view may work on what the user sent before the launcher
/// shows that it is busy.
pub(super) const BUSY_AFTER: Duration = Duration::from_millis(150);

// =========================================================
// What the view still owes
// =========================================================

/// The inputs a view has not answered yet, by their number and when they
/// were sent, and the query each of them carried.
#[derive(Debug, Default)]
pub(super) struct Outstanding {
    /// The open counts until the first update arrives.
    opened_at: Option<Instant>,
    sent: VecDeque<(u64, Instant, Option<String>)>,
}

impl Outstanding {
    pub(super) fn opened(at: Instant) -> Self {
        Self {
            opened_at: Some(at),
            sent: VecDeque::new(),
        }
    }

    pub(super) fn sent(&mut self, seq: u64, at: Instant, query: Option<String>) {
        self.sent.push_back((seq, at, query));
    }

    /// An update covered the inputs up to `covered`. Returns the last
    /// query among them, the one the update's tree answers.
    pub(super) fn covered(&mut self, covered: u64) -> Option<String> {
        self.opened_at = None;
        let mut answered = None;
        while self.sent.front().is_some_and(|(seq, _, _)| *seq <= covered) {
            if let Some((_, _, Some(query))) = self.sent.pop_front() {
                answered = Some(query);
            }
        }
        answered
    }

    /// Since when the view works on something it has not answered: the
    /// open without an update, or the oldest uncovered input.
    fn waiting_since(&self) -> Option<Instant> {
        self.opened_at
            .or_else(|| self.sent.front().map(|(_, at, _)| *at))
    }

    /// Whether the launcher shows the view as busy at `now`.
    pub(super) fn busy(&self, now: Instant) -> bool {
        self.waiting_since()
            .is_some_and(|since| now.saturating_duration_since(since) >= BUSY_AFTER)
    }
}

// =========================================================
// The open view
// =========================================================

/// Why the view shows no tree of its own, or what the footer says about
/// its last call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ViewTrouble {
    /// The host refused the tree of the call; the last good tree stays.
    Refused(String),
    /// The host refused the tree for a query the last good tree did not
    /// answer, so that tree would show the wrong thing.
    RefusedForNewQuery(String),
}

/// The view the launcher shows.
pub(super) struct OpenedView {
    pub(super) session: ViewSession,
    pub(super) view: String,
    /// The text after the prefix.
    pub(super) query: String,
    /// The last good tree and its version.
    pub(super) tree: Option<(u64, Arc<ViewTree>)>,
    /// The query the last good tree answered.
    tree_query: Option<String>,
    pub(super) trouble: Option<ViewTrouble>,
    pub(super) outstanding: Outstanding,
    /// Draws the busy indicator once [`BUSY_AFTER`] has passed.
    busy_timer: Option<Task<()>>,
    /// Hands the session's messages to the launcher.
    _pump: Task<()>,
}

impl OpenedView {
    /// Takes an update of the view. Returns the footer line the update
    /// asks for, if any.
    pub(super) fn apply_update(
        &mut self,
        version: u64,
        tree: Option<Arc<ViewTree>>,
        refused: Option<String>,
        failed: Option<String>,
        covered: u64,
        name: &str,
    ) -> Option<String> {
        let answered = self.outstanding.covered(covered);
        if let Some(tree) = tree {
            self.tree = Some((version, tree));
            self.tree_query = answered.clone().or_else(|| Some(self.query.clone()));
            self.trouble = None;
        }
        if let Some(reason) = refused {
            let line = format!("{name}: {reason}");
            let asked = answered.unwrap_or_else(|| self.query.clone());
            self.trouble = Some(if self.tree_query.as_deref() == Some(asked.as_str()) {
                ViewTrouble::Refused(line)
            } else {
                ViewTrouble::RefusedForNewQuery(line)
            });
        }
        failed.map(|text| format!("{name}: {text}"))
    }

    /// The tree to draw: the last good one, unless the host refused a tree
    /// for a query it does not answer.
    pub(super) fn shown_tree(&self) -> Option<&Arc<ViewTree>> {
        match self.trouble {
            Some(ViewTrouble::RefusedForNewQuery(_)) => None,
            _ => self.tree.as_ref().map(|(_, tree)| tree),
        }
    }

    pub(super) fn trouble_line(&self) -> Option<&str> {
        match &self.trouble {
            Some(ViewTrouble::Refused(line) | ViewTrouble::RefusedForNewQuery(line)) => Some(line),
            None => None,
        }
    }
}

/// The footer line for a session that ended without the launcher
/// closing it. A gadget turned off by the user says nothing; a crash the
/// launcher's notice already names needs no second line.
pub(super) fn end_line(reason: ViewEnd, name: &str, crash_noticed: bool) -> Option<String> {
    match reason {
        ViewEnd::Crashed if crash_noticed => None,
        ViewEnd::Crashed => Some(format!("{name}: stopped working")),
        ViewEnd::Disabled => None,
        ViewEnd::Failed => Some(format!("{name}: could not continue")),
    }
}

// =========================================================
// The launcher's side
// =========================================================

impl Launcher {
    /// The field's text changed: route it to a view or to a search.
    pub(super) fn query_changed(&mut self, text: String, cx: &mut Context<Self>) {
        let route = session::session(cx).port.route(&text);
        match route {
            Route::View {
                gadget,
                view,
                prefix,
            } => {
                let after = text[prefix.len()..].to_owned();
                let same = self
                    .view
                    .as_ref()
                    .is_some_and(|open| open.session.gadget == gadget && open.view == view);
                self.query = text;
                if same {
                    self.send_view_query(after, cx);
                } else {
                    self.close_view(cx);
                    self.open_view(gadget, view, after, cx);
                }
            }
            Route::Plain | Route::Search { .. } => {
                self.close_view(cx);
                self.start_search(text, cx);
            }
        }
    }

    fn open_view(&mut self, gadget: String, view: String, query: String, cx: &mut Context<Self>) {
        // Typing the prefix is an interaction, as typing a query is.
        let stamp = session::interaction(cx).bump();
        // The view takes the result list's place: its search goes.
        self.search = None;
        self.searching = false;
        self.results.clear();
        self.inline = None;
        self.footer_line = None;

        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<ViewMessage>();
        let request = OpenViewRequest {
            gadget: gadget.clone(),
            view: view.clone(),
            argument: None,
            query: query.clone(),
            stamp: Some(stamp),
            rebuild: false,
        };
        let opened = session::session(cx).port.open_view(
            request,
            Box::new(move |message| {
                // A send error means the launcher closed the view.
                torchsnap_core::best_effort::discard(
                    sender.unbounded_send(message),
                    "the receiver may be gone",
                );
            }),
        );
        let session = match opened {
            Ok(session) => session,
            Err(refused) => {
                log::warn!("the view {view} of {gadget} did not open: {refused:?}");
                let name = gadget_effects::gadget_name(&gadget, cx);
                self.footer_line = Some(FooterLine::error(format!(
                    "{name}: the view could not open"
                )));
                cx.notify();
                return;
            }
        };
        let id = session.id;
        let pump = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(message) = receiver.next().await {
                let applied = this.update(cx, |this, cx| {
                    this.apply_view_message(id, message, cx);
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        });
        let now = cx.background_executor().now();
        self.view = Some(OpenedView {
            session,
            view,
            query,
            tree: None,
            tree_query: None,
            trouble: None,
            outstanding: Outstanding::opened(now),
            busy_timer: Some(self.busy_timer(cx)),
            _pump: pump,
        });
        cx.notify();
    }

    /// A task that redraws once the view has worked for [`BUSY_AFTER`],
    /// so the busy indicator shows.
    fn busy_timer(&self, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BUSY_AFTER).await;
            torchsnap_ui::released::ignore_released(this.update(cx, |_, cx| cx.notify()));
        })
    }

    fn send_view_query(&mut self, query: String, cx: &mut Context<Self>) {
        let stamp = session::interaction(cx).bump();
        let Some(open) = &mut self.view else {
            return;
        };
        open.query.clone_from(&query);
        let sent = session::session(cx).port.send(
            &open.session,
            ViewInput::Query(query.clone()),
            Some(stamp),
        );
        if let Some(seq) = sent {
            let now = cx.background_executor().now();
            let idle = open.outstanding.waiting_since().is_none();
            open.outstanding.sent(seq, now, Some(query));
            if idle {
                let timer = self.busy_timer(cx);
                if let Some(open) = &mut self.view {
                    open.busy_timer = Some(timer);
                }
            }
        }
        cx.notify();
    }

    /// Ends the view's session, if one shows.
    pub(super) fn close_view(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.view.take() {
            session::session(cx).port.close(&open.session);
            cx.notify();
        }
    }

    /// One message of the view's session `id`. A message of a session the
    /// launcher closed meanwhile is dropped.
    fn apply_view_message(&mut self, id: u64, message: ViewMessage, cx: &mut Context<Self>) {
        let Some(open) = self.view.as_mut().filter(|open| open.session.id == id) else {
            log::debug!("dropped a message of the closed view session {id}");
            return;
        };
        let gadget = open.session.gadget.clone();
        match message {
            ViewMessage::Update {
                version,
                tree,
                refused,
                failed,
                covered,
                ..
            } => {
                let name = gadget_effects::gadget_name(&gadget, cx);
                let Some(open) = self.view.as_mut() else {
                    return;
                };
                let line = open.apply_update(version, tree, refused, failed, covered, &name);
                if let Some(line) = line {
                    self.footer_line = Some(FooterLine::error(line));
                }
            }
            ViewMessage::Failed { reason, .. } => {
                // Nothing opened; the field keeps its text.
                self.view = None;
                let name = gadget_effects::gadget_name(&gadget, cx);
                self.footer_line = Some(FooterLine::error(format!("{name}: {reason}")));
            }
            ViewMessage::Ended { reason, .. } => {
                self.view = None;
                let name = gadget_effects::gadget_name(&gadget, cx);
                let noticed = self.crash_noticed(&gadget, cx);
                self.footer_line = end_line(reason, &name, noticed).map(FooterLine::error);
                // The field keeps its text and shows the plain list for it,
                // without routing it again: a view that failed may still
                // route, and opening it again would loop without the user.
                let text = self.query.clone();
                let line = self.footer_line.take();
                self.start_search(text, cx);
                self.footer_line = line;
            }
        }
    }

    /// Whether the launcher's notice already names `gadget`'s crash.
    fn crash_noticed(&self, gadget: &str, cx: &Context<Self>) -> bool {
        self.notice.is_some()
            && self.gadgets.as_ref().is_some_and(|model| {
                model
                    .read(cx)
                    .crashed_gadgets()
                    .iter()
                    .any(|(id, _)| id == gadget)
            })
    }

    /// Whether the view shows as busy now.
    pub(super) fn view_busy(&self, cx: &Context<Self>) -> bool {
        let now = cx.background_executor().now();
        self.view
            .as_ref()
            .is_some_and(|open| open.outstanding.busy(now))
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
