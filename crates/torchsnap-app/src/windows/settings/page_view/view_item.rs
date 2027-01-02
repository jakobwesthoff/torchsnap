// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `view` item: a gadget's view shown inside its section of the page.
//!
//! The page opens one session per item while its gadget is enabled and
//! ends it when the gadget goes off or the page is left. While the gadget
//! does not run, as during its start, the item shows nothing and asks again
//! at the next change of the page's source. A view of a crashed gadget ends
//! with a line that says so and is not opened again (ADR 115). When the
//! crash turns the gadget off, the page closes its views, and it opens new
//! ones once the gadget starts again.
//!
//! The tree the session sends is drawn by the renderer the launcher uses,
//! through the same owner and keyboard (`crate::components::gadget_view`). The host judged the
//! tree as a settings view, so it holds no list, grid, scrolling `div` or
//! overlay, and judged the call's effects as a settings page's: a message is
//! all the view can show.
//!
//! Tab walks the view's tab stops among the page's own controls, and the
//! arrows, Return and Space work on the stop that has the focus. A view is
//! not told where its selection rests, and it has no query.

use std::rc::Rc;
use std::sync::Arc;
use torchsnap_ui_kit::Slot;

use futures::StreamExt as _;
use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Pixels, Point, Task, WeakEntity, Window, div,
};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_ui::Effect;
use torchsnap_ui::key_table::{KeyTable, all};
use torchsnap_ui::primitive::{TreeElement, TreeOwner};
use torchsnap_ui::scroll::ScrollbarVisibility;
use torchsnap_ui::text::time_format::SystemClock;
use torchsnap_ui::theme;

use super::{Message, PageView, Pos, note_under, selected_as};
use crate::components::gadget_view::keyboard::{ViewKeyboard, ViewSelectionMove};
use crate::components::gadget_view::owner::{
    FramePictures, IconPictures, Selection, ViewHandler, ViewOwner,
};
use crate::ports::activation::UserActivation;
use crate::ports::gadgets::GadgetsPort;
use crate::ports::launcher::{
    EndReason, OpenRefused, SessionId, ViewHandle, ViewMessage, ViewTree,
};
use crate::services::interaction::InteractionCounter;
use crate::services::unseen_messages;

/// The key context of a view item: its keys apply while the focus is in it.
pub(crate) const VIEW_ITEM: &str = "SettingsViewItem";

/// Why a message of a view that is gone reaches nobody.
const VIEW_CLOSED: &str = "the settings page closed the view";

/// Moves the selection of the focused stop of a view item.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = settings_view, no_json)]
pub struct MoveViewSelection(pub ViewSelectionMove);

/// Runs the primary action of what the focused stop has selected, or opens
/// the focused link.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = settings_view, no_json)]
pub struct RunViewSelection;

/// The keys of a view item.
#[rustfmt::skip]
pub fn keys() -> KeyTable {
    let item = Some(VIEW_ITEM);
    KeyTable::new()
        .bind(all("down"),     MoveViewSelection(ViewSelectionMove::Next),     item)
        .bind(all("up"),       MoveViewSelection(ViewSelectionMove::Previous), item)
        .bind(all("left"),     MoveViewSelection(ViewSelectionMove::Left),     item)
        .bind(all("right"),    MoveViewSelection(ViewSelectionMove::Right),    item)
        .bind(all("pagedown"), MoveViewSelection(ViewSelectionMove::PageDown), item)
        .bind(all("pageup"),   MoveViewSelection(ViewSelectionMove::PageUp),   item)
        .bind(all("enter"),    RunViewSelection,                               item)
        .bind(all("space"),    RunViewSelection,                               item)
}

/// One view item's session and what the page shows of it.
pub(super) struct ViewBlock {
    view: String,
    /// `None` after the view failed to open or ended. Dropping it ends the
    /// session.
    session: Option<Box<dyn ViewHandle>>,
    /// The version and the tree of the last good answer.
    tree: Option<(u64, Arc<ViewTree>)>,
    keyboard: ViewKeyboard,
    /// The gadget did not run when the item last needed it, so the next
    /// sync asks for the view again.
    awaits_start: bool,
    /// Why the item shows nothing, or what the view's last call went wrong
    /// with. The next good tree clears it.
    error: Option<String>,
    /// The version the host was told the page painted.
    painted: Option<u64>,
    _pump: Option<Task<()>>,
}

// =========================================================
// The page's side of the session
// =========================================================

impl PageView {
    /// Opens the session of every view item that has none or waits for its
    /// gadget to run, while the gadget is enabled, and ends them all when it
    /// is not.
    pub(super) fn sync_views(&mut self, cx: &mut Context<Self>) {
        if !self.source.enabled(cx) {
            self.close_views();
            return;
        }
        let Some((gadget, port)) = self.source.views(cx) else {
            self.close_views();
            return;
        };
        let wanted: Vec<(Pos, String)> = self
            .page
            .sections
            .iter()
            .enumerate()
            .flat_map(|(s, section)| {
                section
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(move |(i, item)| match item {
                        torchsnap_base::settings::page::Item::View { view, .. } => {
                            Some(((s, i), view.clone()))
                        }
                        _ => None,
                    })
            })
            .collect();
        for (pos, view) in wanted {
            if self.views.get(&pos).is_none_or(|block| block.awaits_start) {
                self.open_view(pos, &gadget, view, Arc::clone(&port), cx);
            }
        }
    }

    fn open_view(
        &mut self,
        pos: Pos,
        gadget: &GadgetId,
        view: String,
        port: Arc<dyn GadgetsPort>,
        cx: &mut Context<Self>,
    ) {
        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<ViewMessage>();
        let opened = port.open_settings_view(
            gadget,
            &view,
            Box::new({
                let gadget = gadget.clone();
                move |message| {
                    if let Err(unsent) = sender.unbounded_send(message) {
                        unseen_messages::record_view_message(
                            &gadget,
                            unsent.into_inner(),
                            VIEW_CLOSED,
                        );
                    }
                }
            }),
        );
        let mut block = ViewBlock {
            view,
            session: None,
            tree: None,
            keyboard: ViewKeyboard::new(0),
            awaits_start: false,
            error: None,
            painted: None,
            _pump: None,
        };
        match opened {
            Ok(session) => {
                let id = session.id();
                block.keyboard = ViewKeyboard::new(id.0);
                block.session = Some(session);
                let gadget = gadget.clone();
                block._pump = Some(cx.spawn(async move |this, cx| {
                    while let Some(message) = receiver.next().await {
                        let applied = this.update(cx, |this, cx| {
                            this.view_message(pos, &gadget, id, message, cx);
                        });
                        if applied.is_err() {
                            break;
                        }
                    }
                }));
            }
            Err(refused) => {
                block.awaits_start = refused == OpenRefused::Closed;
                block.error = refusal_text(&block.view, &refused);
            }
        }
        self.views.insert(pos, block);
        cx.notify();
    }

    /// Ends every session of the page and forgets what it showed.
    pub(super) fn close_views(&mut self) {
        self.views.clear();
    }

    fn view_message(
        &mut self,
        pos: Pos,
        gadget: &GadgetId,
        id: SessionId,
        message: ViewMessage,
        cx: &mut Context<Self>,
    ) {
        let (ViewMessage::Update { session, .. }
        | ViewMessage::Failed { session, .. }
        | ViewMessage::Ended { session, .. }) = &message;
        let addressed = *session == id;
        let Some(block) = self.views.get_mut(&pos).filter(|block| {
            addressed
                && block
                    .session
                    .as_ref()
                    .is_some_and(|session| session.id() == id)
        }) else {
            unseen_messages::record_view_message(gadget, message, VIEW_CLOSED);
            return;
        };
        match message {
            ViewMessage::Update {
                version,
                tree,
                refused,
                failed,
                mut effects,
                ..
            } => {
                if let Some(tree) = tree {
                    block.keyboard.settle(&tree, false);
                    block.tree = Some((version, tree));
                    block.error = None;
                }
                if let Some(reason) = refused.or(failed) {
                    block.error = Some(reason);
                }
                let first = effects
                    .iter()
                    .position(|effect| matches!(effect, Effect::ShowMessage(_)))
                    .map(|at| effects.remove(at));
                unseen_messages::drop_messages(
                    gadget,
                    &mut effects,
                    "the page shows the first message of a call",
                );
                if let Some(Effect::ShowMessage(text)) = first {
                    self.actions.entry(pos).or_default().message = Some(Message {
                        text,
                        fading: false,
                    });
                    self.fade_message_later(pos, cx);
                }
            }
            ViewMessage::Failed { reason, .. } => {
                block.session = None;
                block.error = Some(reason);
            }
            ViewMessage::Ended { reason, .. } => {
                block.session = None;
                match reason {
                    EndReason::Crashed => {
                        block.error = Some("The gadget stopped working.".to_owned());
                    }
                    // The page can open a view just before the host stops
                    // the gadget's run, so the item waits for the next one.
                    EndReason::Disabled => {
                        block.awaits_start = true;
                        // The next run may have started before this message
                        // arrived.
                        self.sync_views(cx);
                    }
                    EndReason::Failed => {
                        block.error = Some("The view could not continue.".to_owned());
                    }
                }
            }
        }
        cx.notify();
    }

    // =========================================================
    // What the user does
    // =========================================================

    /// The user ran `slot` of the actionable at the renderer's `path` of
    /// the tree `version`: by click, or by Return on the focused stop.
    fn run_view_slot(&mut self, pos: Pos, version: u64, path: &str, slot: Slot, cx: &mut App) {
        let Some(block) = self.views.get(&pos) else {
            return;
        };
        let Some(session) = &block.session else {
            return;
        };
        let ui_tree_path = block.keyboard.ui_tree_path(path).to_owned();
        #[expect(
            clippy::disallowed_methods,
            reason = "the key press or click is the user's input that runs the view's action"
        )]
        let activation =
            UserActivation::from_user_input(cx.default_global::<InteractionCounter>().bump());
        let ran = session.activate(version, &ui_tree_path, slot, activation);
        if !ran {
            log::debug!(path:% = ui_tree_path, version = version; "Dropped the action at {ui_tree_path} of version {version}");
        }
    }

    fn open_view_link(
        &mut self,
        pos: Pos,
        version: u64,
        ui_tree_path: &str,
        index: usize,
        cx: &mut App,
    ) {
        let Some(block) = self.views.get(&pos) else {
            return;
        };
        let Some(session) = &block.session else {
            return;
        };
        #[expect(
            clippy::disallowed_methods,
            reason = "the key press or click is the user's input that opens the view's link"
        )]
        let activation =
            UserActivation::from_user_input(cx.default_global::<InteractionCounter>().bump());
        // The handle logs why the host refused a link.
        session.open_link(version, ui_tree_path, index, activation);
    }

    /// Return or Space: the focused link opens, else the primary action of
    /// what the focused stop has selected runs.
    fn run_view_selection(&mut self, pos: Pos, window: &mut Window, cx: &mut Context<Self>) {
        let Some(block) = self.views.get(&pos) else {
            return;
        };
        let Some((version, _)) = &block.tree else {
            return;
        };
        let version = *version;
        if let Some((path, index)) = block.keyboard.focused_link(window) {
            let ui_tree_path = block.keyboard.ui_tree_path(&path).to_owned();
            self.open_view_link(pos, version, &ui_tree_path, index, cx);
            return;
        }
        let Some(current) = block.keyboard.current(Some(window)) else {
            return;
        };
        self.run_view_slot(pos, version, &current.path, Slot::Primary, cx);
    }

    fn move_view_selection(
        &mut self,
        pos: Pos,
        step: ViewSelectionMove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(block) = self.views.get_mut(&pos) else {
            return;
        };
        if block.keyboard.step(step, Some(window)) {
            cx.notify();
        }
    }

    /// The frame of the item's tree is drawn: the host hears which version
    /// the user sees.
    fn view_frame(&mut self, pos: Pos) {
        let Some(block) = self.views.get_mut(&pos) else {
            return;
        };
        if let (Some((version, _)), Some(session)) = (&block.tree, &block.session)
            && block.painted != Some(*version)
        {
            block.painted = Some(*version);
            session.report_painted(*version);
        }
    }

    // =========================================================
    // Drawing
    // =========================================================

    /// The elements of the view item at `pos`: its tree, and why it shows
    /// nothing when the view could not open or went wrong.
    pub(super) fn view_elements(
        &self,
        pos: Pos,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(block) = self.views.get(&pos) else {
            return Vec::new();
        };
        let mut elements = Vec::new();
        if let (Some((version, tree)), Some(session)) = (&block.tree, &block.session) {
            let weak = cx.weak_entity();
            let handler = Rc::new(PageHandler {
                page: weak.clone(),
                pos,
            });
            // The member that draws selected is the one of the stop that
            // has the focus: the page has no search field that owns a
            // selection of its own.
            let focused = block
                .keyboard
                .focused_selection(window)
                .map(|current| current.path);
            let owner = ViewOwner {
                handler,
                session: session.id(),
                version: *version,
                tree: Arc::clone(tree),
                root: block.keyboard.root().clone(),
                selection: Selection {
                    members: Rc::new(focused.iter().cloned().collect()),
                    focused,
                    rows: block.keyboard.keyboard.selected_rows(),
                    reveals: block.keyboard.keyboard.reveals(),
                    overlay: block.keyboard.keyboard.overlay_shows(),
                },
                images: FramePictures::default(),
                icons: IconPictures::default(),
                time_source: Arc::new(SystemClock),
                card: None,
                scrollbars: ScrollbarVisibility::FollowSystem,
            };
            let tree_element = TreeElement::new(
                block.keyboard.root().clone(),
                Arc::clone(&tree.tree),
                Rc::new(owner) as Rc<dyn TreeOwner<String>>,
            )
            .report_to(block.keyboard.report.clone())
            .on_frame(move |_, cx| {
                torchsnap_ui::released::ignore_released(
                    weak.update(cx, |this, _| this.view_frame(pos)),
                );
            });
            let moves = cx.listener(move |this, action: &MoveViewSelection, window, cx| {
                this.move_view_selection(pos, action.0, window, cx);
            });
            let runs = cx.listener(move |this, _: &RunViewSelection, window, cx| {
                this.run_view_selection(pos, window, cx);
            });
            elements.push(
                selected_as(
                    format!("view-{}-{}", pos.0, pos.1),
                    div()
                        .key_context(VIEW_ITEM)
                        .on_action(moves)
                        .on_action(runs)
                        .child(tree_element),
                )
                .into_any_element(),
            );
        }
        if let Some(error) = &block.error {
            elements.push(note_under(
                format!("view-error-{}-{}", pos.0, pos.1),
                self.element_id(pos, "view-error"),
                error.clone(),
                theme::palette(cx).danger_text,
            ));
        }
        elements
    }
}

/// What a refusal to open a view tells the page. A gadget that does not run
/// is nothing to report here: it is starting, or the page's banner says why
/// it failed.
fn refusal_text(view: &str, refused: &OpenRefused) -> Option<String> {
    match refused {
        OpenRefused::NoSuchView(_) => Some(format!("The gadget has no view \"{view}\".")),
        OpenRefused::Closed => None,
        OpenRefused::AlreadyOpen | OpenRefused::TooMany { .. } => {
            Some("The gadget has too many views open.".to_owned())
        }
    }
}

// =========================================================
// The owner's handler
// =========================================================

/// Sends what the user did to a view item's tree to the page.
struct PageHandler {
    page: WeakEntity<PageView>,
    pos: Pos,
}

impl ViewHandler for PageHandler {
    fn activate(
        &self,
        _session: SessionId,
        version: u64,
        path: &str,
        slot: Slot,
        _window: &mut Window,
        cx: &mut App,
    ) {
        let (pos, path) = (self.pos, path.to_owned());
        torchsnap_ui::released::ignore_released(self.page.update(cx, |this, cx| {
            this.run_view_slot(pos, version, &path, slot, cx);
        }));
    }

    // A settings view holds no overlay, so no Escape closes one.
    fn dismiss_overlay(&self, _: SessionId, _: u64, _: &str, _: &mut App) {}

    fn open_link(
        &self,
        _session: SessionId,
        version: u64,
        path: &str,
        index: usize,
        _window: &mut Window,
        cx: &mut App,
    ) {
        let (pos, ui_tree_path) = (self.pos, path.to_owned());
        torchsnap_ui::released::ignore_released(self.page.update(cx, |this, cx| {
            this.open_view_link(pos, version, &ui_tree_path, index, cx);
        }));
    }

    fn point(&self, _: SessionId, _: &str, _: Point<Pixels>, _: &mut Window, _: &mut App) {}
}

#[cfg(test)]
#[path = "view_item_tests.rs"]
mod tests;
