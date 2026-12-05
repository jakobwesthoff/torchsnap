// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `view` item: a gadget's view shown inside its section of the page.
//!
//! The page opens one session per item while its gadget is enabled and
//! ends it when the gadget goes off or the page is left. The tree the
//! session sends is drawn by the renderer the launcher uses, through the
//! same owner and keyboard (`crate::views`). The host judged the tree as a
//! settings view, so it holds no list, grid, scrolling `div` or overlay,
//! and judged the call's effects as a settings page's: a message is all
//! the view can show.
//!
//! Tab walks the view's tab stops among the page's own controls, and the
//! arrows, Return and Space work on the stop that has the focus. A view is
//! not told where its selection rests, and it has no query.

use std::rc::Rc;
use std::sync::Arc;
use torchsnap_ui_kit::Slot;
use torchsnap_ui_kit::stops::Stop;

use futures::StreamExt as _;
use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, KeyBinding,
    ParentElement as _, Pixels, Point, Task, WeakEntity, Window, div,
};
use torchsnap_core::wasm::manifest::GadgetId;
use torchsnap_gadget_ui::Effect;
use torchsnap_ui::primitive::report::FocusedStop;
use torchsnap_ui::primitive::{TreeElement, TreeOwner};
use torchsnap_ui::text::time_format::SystemClock;
use torchsnap_ui::theme;

use super::{Message, PageView, Pos, note_under, selected_as};
use crate::interaction::InteractionCounter;
use crate::ports::gadgets::GadgetsPort;
use crate::ports::launcher::{EndReason, OpenRefused, ViewMessage, ViewSession, ViewTree};
use crate::views::activation::UserActivation;
use crate::views::keyboard::{ViewKeyboard, ViewSelectionMove};
use crate::views::owner::{FramePictures, IconPictures, Selection, ViewHandler, ViewOwner};

/// The key context of a view item: its keys apply while the focus is in it.
pub(crate) const VIEW_ITEM: &str = "SettingsViewItem";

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
pub fn bindings() -> Vec<KeyBinding> {
    let context = Some(VIEW_ITEM);
    let mut bindings: Vec<KeyBinding> = [
        ("down", ViewSelectionMove::Next),
        ("up", ViewSelectionMove::Previous),
        ("left", ViewSelectionMove::Left),
        ("right", ViewSelectionMove::Right),
        ("pagedown", ViewSelectionMove::PageDown),
        ("pageup", ViewSelectionMove::PageUp),
    ]
    .into_iter()
    .map(|(keystroke, step)| KeyBinding::new(keystroke, MoveViewSelection(step), context))
    .collect();
    bindings.extend(
        ["enter", "space"].map(|keystroke| KeyBinding::new(keystroke, RunViewSelection, context)),
    );
    bindings
}

/// One view item's session and what the page shows of it.
pub(super) struct ViewBlock {
    view: String,
    port: Arc<dyn GadgetsPort>,
    /// `None` after the view failed to open or ended.
    session: Option<ViewSession>,
    /// The version and the tree of the last good answer.
    tree: Option<(u64, Arc<ViewTree>)>,
    keyboard: ViewKeyboard,
    /// Why the item shows nothing, or what the view's last call went wrong
    /// with. The next good tree clears it.
    error: Option<String>,
    /// The version the host was told the page painted.
    painted: Option<u64>,
    /// The stop that had the focus in the last frame, so a move of the
    /// focus redraws the selection.
    focused: Option<FocusedStop>,
    _pump: Option<Task<()>>,
}

// =========================================================
// The page's side of the session
// =========================================================

impl PageView {
    /// Opens the session of every view item that has none, while the page's
    /// gadget is enabled, and ends them all when it is not.
    pub(super) fn sync_views(&mut self, cx: &mut Context<Self>) {
        if !self.source.enabled(cx) {
            self.close_views();
            return;
        }
        let Some((gadget, port)) = self.source.views(cx) else {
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
                        torchsnap_core::settings::page::Item::View { view, .. } => {
                            Some(((s, i), view.clone()))
                        }
                        _ => None,
                    })
            })
            .collect();
        for (pos, view) in wanted {
            if !self.views.contains_key(&pos) {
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
            Box::new(move |message| {
                // A send error means the page went away.
                torchsnap_core::best_effort::discard(
                    sender.unbounded_send(message),
                    "the receiver may be gone",
                );
            }),
        );
        let mut block = ViewBlock {
            view,
            port,
            session: None,
            tree: None,
            keyboard: ViewKeyboard::new(0),
            error: None,
            painted: None,
            focused: None,
            _pump: None,
        };
        match opened {
            Ok(session) => {
                let id = session.id;
                block.keyboard = ViewKeyboard::new(id);
                block.session = Some(session);
                block._pump = Some(cx.spawn(async move |this, cx| {
                    while let Some(message) = receiver.next().await {
                        let applied =
                            this.update(cx, |this, cx| this.view_message(pos, id, message, cx));
                        if applied.is_err() {
                            break;
                        }
                    }
                }));
            }
            Err(refused) => block.error = Some(refusal_text(&block.view, &refused)),
        }
        self.views.insert(pos, block);
        cx.notify();
    }

    /// Ends every session of the page and forgets what it showed.
    pub(super) fn close_views(&mut self) {
        for (_, block) in self.views.drain() {
            if let Some(session) = &block.session {
                block.port.close_settings_view(session);
            }
        }
    }

    fn view_message(&mut self, pos: Pos, id: u64, message: ViewMessage, cx: &mut Context<Self>) {
        let (ViewMessage::Update { session, .. }
        | ViewMessage::Failed { session, .. }
        | ViewMessage::Ended { session, .. }) = &message;
        if *session != id {
            return;
        }
        let Some(block) = self.views.get_mut(&pos).filter(|block| {
            block
                .session
                .as_ref()
                .is_some_and(|session| session.id == id)
        }) else {
            return;
        };
        match message {
            ViewMessage::Update {
                version,
                tree,
                refused,
                failed,
                effects,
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
                let shown = effects.into_iter().find_map(|effect| match effect {
                    Effect::ShowMessage(text) => Some(text),
                    _ => None,
                });
                if let Some(text) = shown {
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
                block.error = Some(
                    match reason {
                        EndReason::Crashed => "The gadget stopped working.",
                        EndReason::Disabled => "The gadget was turned off.",
                        EndReason::Failed => "The view could not continue.",
                    }
                    .to_owned(),
                );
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
        let ran =
            block
                .port
                .activate_settings_view(session, version, &ui_tree_path, slot, activation);
        if !ran {
            log::debug!("the host dropped the action at {ui_tree_path} of version {version}");
        }
    }

    fn open_view_link(&mut self, pos: Pos, version: u64, path: &str, index: usize, cx: &mut App) {
        let Some(block) = self.views.get(&pos) else {
            return;
        };
        let Some(session) = &block.session else {
            return;
        };
        let ui_tree_path = block.keyboard.ui_tree_path(path).to_owned();
        #[expect(
            clippy::disallowed_methods,
            reason = "the key press or click is the user's input that opens the view's link"
        )]
        let activation =
            UserActivation::from_user_input(cx.default_global::<InteractionCounter>().bump());
        block
            .port
            .open_settings_view_link(session, version, &ui_tree_path, index, activation);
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
            self.open_view_link(pos, version, &path, index, cx);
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
    /// the user sees, and a move of the focus draws the selection again.
    fn view_frame(&mut self, pos: Pos, window: &mut Window, cx: &mut Context<Self>) {
        let Some(block) = self.views.get_mut(&pos) else {
            return;
        };
        if let (Some((version, _)), Some(session)) = (&block.tree, &block.session)
            && block.painted != Some(*version)
        {
            block.painted = Some(*version);
            block.port.report_settings_view_painted(session, *version);
        }
        let focused = block.keyboard.report.focused_stop(window);
        if std::mem::replace(&mut block.focused, focused.clone()) != focused {
            // The frame is being drawn, and GPUI drops a notify made
            // during a draw; the deferred one redraws once it is over.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                torchsnap_ui::released::ignore_released(this.update(cx, |_, cx| cx.notify()));
            });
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
            let focused = match block.keyboard.report.focused_stop(window) {
                Some(FocusedStop::Stop(path)) => block
                    .keyboard
                    .keyboard
                    .stop_at(&path)
                    .filter(|&stop| {
                        matches!(
                            block.keyboard.keyboard.stops()[stop],
                            Stop::Group(_) | Stop::Collection(_)
                        )
                    })
                    .and_then(|stop| block.keyboard.keyboard.current(stop))
                    .map(|current| current.path),
                _ => None,
            };
            let owner = ViewOwner {
                handler,
                session: session.id,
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
            };
            let tree_element = TreeElement::new(
                block.keyboard.root().clone(),
                Arc::clone(&tree.tree),
                Rc::new(owner) as Rc<dyn TreeOwner<String>>,
            )
            .report_to(block.keyboard.report.clone())
            .on_frame(move |window, cx| {
                torchsnap_ui::released::ignore_released(
                    weak.update(cx, |this, cx| this.view_frame(pos, window, cx)),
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

/// What a refusal to open a view tells the page.
fn refusal_text(view: &str, refused: &OpenRefused) -> String {
    match refused {
        OpenRefused::NoSuchView(_) => format!("The gadget has no view \"{view}\"."),
        OpenRefused::Closed => "The gadget is not running.".to_owned(),
        OpenRefused::AlreadyOpen | OpenRefused::TooMany { .. } => {
            "The gadget has too many views open.".to_owned()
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
        _session: u64,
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
    fn dismiss_overlay(&self, _: u64, _: u64, _: &str, _: &mut App) {}

    fn open_link(
        &self,
        _session: u64,
        version: u64,
        path: &str,
        index: usize,
        _window: &mut Window,
        cx: &mut App,
    ) {
        let (pos, path) = (self.pos, path.to_owned());
        torchsnap_ui::released::ignore_released(self.page.update(cx, |this, cx| {
            this.open_view_link(pos, version, &path, index, cx);
        }));
    }

    fn point(&self, _: u64, _: &str, _: Point<Pixels>, _: &mut Window, _: &mut App) {}
}

#[cfg(test)]
#[path = "view_item_tests.rs"]
mod tests;
