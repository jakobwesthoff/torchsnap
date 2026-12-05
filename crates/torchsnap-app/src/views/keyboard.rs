// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The keyboard of an open view, in the launcher and on a settings page: the renderer's keyboard state over the
//! view's trees (`torchsnap_ui::primitive::keyboard`), the report of the
//! last frame it moves by, and what the launcher asks of both.
//!
//! The selection that counts is the focused stop's while Tab put the focus
//! on a tabgroup, a list or a grid, and else the active stop's, the one that
//! takes the search field's keys. Everything that reads the selection goes
//! by it: the arrows, Return, the slot keys and the key context that enables
//! them, the footer, the view's `selection-changed`, the dwell and the item
//! remembered for the way back.

use gpui::{App, SharedString, Window};
use torchsnap_ui::primitive::keyboard::{Current, Keyboard};
use torchsnap_ui::primitive::report::{FocusedStop, FrameReport};
use torchsnap_ui::primitive::stops::{self, Arrow, Arrows, TabStop};
use torchsnap_ui::scroll::handle_steps;

use crate::ports::launcher::{RememberedItem, ViewTree};

/// How far a selection move goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewSelectionMove {
    Next,
    Previous,
    PageDown,
    PageUp,
    /// One member left or right in a view's tabgroup or grid.
    Left,
    Right,
}

/// The keyboard of one view session.
pub(crate) struct ViewKeyboard {
    pub(crate) keyboard: Keyboard,
    /// Filled by the renderer with every frame of the view's tree.
    pub(crate) report: FrameReport,
    /// The first segment of every path of the view's tree.
    root: SharedString,
    /// What Ctrl+D and Ctrl+U scroll from the search field, by path: the
    /// scrolling `div` marked `scroll_from_field`, else the first list of
    /// lines to read (`stops::scroll_from_field`).
    scroll_from_field: Option<SharedString>,
}

impl ViewKeyboard {
    pub(crate) fn new(session: u64) -> Self {
        let root: SharedString = format!("view:{session}").into();
        Self {
            keyboard: Keyboard::new(root.clone()),
            report: FrameReport::default(),
            root,
            scroll_from_field: None,
        }
    }

    pub(crate) fn root(&self) -> &SharedString {
        &self.root
    }

    /// The UI tree path of the node the renderer names `path`: the path of
    /// a node inside a view's UI tree, which is the renderer's path without
    /// its root segment (`view:7/#0/rows/r1` gives `/#0/rows/r1`). The
    /// tree's tables (actionables, markdown, overlays) look nodes up by it.
    pub(crate) fn ui_tree_path<'p>(&self, path: &'p str) -> &'p str {
        path.strip_prefix(self.root.as_ref()).unwrap_or(path)
    }

    /// The renderer's path of the node at the UI tree path `ui_tree_path`.
    pub(crate) fn render_path(&self, ui_tree_path: &str) -> SharedString {
        format!("{}{ui_tree_path}", self.root).into()
    }

    /// Takes up `tree`, a new tree on screen; `reset` selects the first
    /// member of every stop, as for a new query.
    pub(crate) fn settle(&mut self, tree: &ViewTree, reset: bool) {
        let root = self.root.clone();
        let documents = |path: &str, _: &torchsnap_ui_kit::text::Block| {
            let host = path.strip_prefix(root.as_ref()).unwrap_or(path);
            tree.markdown.get(host).cloned()
        };
        self.keyboard.settle(&tree.tree, &documents, reset);
        self.scroll_from_field = stops::scroll_from_field(&tree.tree, &self.root);
    }

    /// The stop the selection that counts lives in: the focused tabgroup,
    /// list or grid, else the active stop.
    pub(crate) fn current_stop(&self, window: Option<&Window>) -> Option<usize> {
        let focused = window
            .and_then(|window| self.report.focused_stop(window))
            .and_then(|focused| match focused {
                FocusedStop::Stop(path) => self.keyboard.stop_at(&path),
                FocusedStop::Link { .. } => None,
            })
            .filter(|&stop| {
                matches!(
                    self.keyboard.stops()[stop],
                    TabStop::Group { .. } | TabStop::Collection { .. }
                )
            });
        focused.or(self.keyboard.active())
    }

    /// The selection that counts.
    pub(crate) fn current(&self, window: Option<&Window>) -> Option<Current> {
        self.keyboard.current(self.current_stop(window)?)
    }

    /// The key selected in the list or grid at `key_path`, also one behind
    /// an overlay, which an excerpt asked for centres on.
    pub(crate) fn selected_key_in(&self, key_path: &str) -> Option<String> {
        self.keyboard.selected_key_in(key_path)
    }

    /// The arrows the stop of the selection that counts takes.
    pub(crate) fn takes(&self, window: Option<&Window>) -> Arrows {
        self.current_stop(window)
            .map_or_else(Arrows::default, |stop| {
                self.keyboard.takes(stop, &self.report)
            })
    }

    /// The selection to remember when the view stack leaves the view: the
    /// key of the selection that counts and the stop it lives in. Under an
    /// overlay it is the selection behind it, which the view shows again
    /// once the overlay goes, not a button of the overlay.
    pub(crate) fn remembered(&self, window: Option<&Window>) -> Option<RememberedItem> {
        let current = if self.keyboard.overlay_shows() {
            self.keyboard.behind_overlay()?
        } else {
            self.current(window)?
        };
        Some(RememberedItem {
            key_path: current.stop_key_path,
            key: current.key?,
        })
    }

    /// Moves the selection that counts one step. Returns whether it moved.
    pub(crate) fn step(&mut self, step: ViewSelectionMove, window: Option<&Window>) -> bool {
        let Some(stop) = self.current_stop(window) else {
            return false;
        };
        match step {
            ViewSelectionMove::Next => self.keyboard.move_in(stop, Arrow::Down, &self.report),
            ViewSelectionMove::Previous => self.keyboard.move_in(stop, Arrow::Up, &self.report),
            ViewSelectionMove::Left => self.keyboard.move_in(stop, Arrow::Left, &self.report),
            ViewSelectionMove::Right => self.keyboard.move_in(stop, Arrow::Right, &self.report),
            ViewSelectionMove::PageDown => self.keyboard.page(stop, true, &self.report),
            ViewSelectionMove::PageUp => self.keyboard.page(stop, false, &self.report),
        }
    }

    /// Whether what Ctrl+D and Ctrl+U scroll holds more than it shows.
    pub(crate) fn detail_overflows(&self) -> bool {
        self.scroll_from_field
            .as_ref()
            .and_then(|path| self.report.scroll_handle(path))
            .is_some_and(|handle| handle_steps::overflows(&handle))
    }

    /// Scrolls it by half a page, down for `down`: a list of lines by half
    /// the rows in view, a `div` by half its height
    /// (`FrameReport::scroll_half_page`).
    pub(crate) fn scroll_detail(&self, down: bool, cx: &mut App) {
        if let Some(path) = &self.scroll_from_field {
            self.report.scroll_half_page(path, down, cx);
        }
    }

    /// The scrolling `div` that has the focus, by path.
    fn focused_scroller(&self, window: &Window) -> Option<SharedString> {
        let FocusedStop::Stop(path) = self.report.focused_stop(window)? else {
            return None;
        };
        let stop = self.keyboard.stop_at(&path)?;
        matches!(self.keyboard.stops()[stop], TabStop::Scroller { .. }).then_some(path)
    }

    /// Whether a scrolling `div` of the view has the focus.
    pub(crate) fn scroller_focused(&self, window: &Window) -> bool {
        self.focused_scroller(window).is_some()
    }

    /// Scrolls the scrolling `div` that has the focus by a line, or by its
    /// height for `page`, down for `down`. Returns whether one had it.
    pub(crate) fn scroll_focused(&self, down: bool, page: bool, window: &Window) -> bool {
        let Some(handle) = self
            .focused_scroller(window)
            .and_then(|path| self.report.scroll_handle(&path))
        else {
            return false;
        };
        let step = if page {
            f32::from(handle.bounds().size.height)
        } else {
            handle_steps::LINE_STEP
        };
        handle_steps::scroll_by(&handle, if down { step } else { -step });
        true
    }

    /// The markdown link that has the focus, if one has: the markdown's
    /// path as the renderer names it and the link's index in reading order.
    pub(crate) fn focused_link(&self, window: &Window) -> Option<(SharedString, usize)> {
        match self.report.focused_stop(window)? {
            FocusedStop::Link { path, index } => Some((path, index)),
            FocusedStop::Stop(_) => None,
        }
    }

    /// Whether the focus is on a link or a scrolling `div` of the view, which
    /// take Return and the arrows themselves.
    pub(crate) fn content_stop_focused(&self, window: &Window) -> bool {
        match self.report.focused_stop(window) {
            Some(FocusedStop::Link { .. }) => true,
            Some(FocusedStop::Stop(path)) => self.keyboard.stop_at(&path).is_some_and(|stop| {
                matches!(self.keyboard.stops()[stop], TabStop::Scroller { .. })
            }),
            None => false,
        }
    }
}

#[cfg(test)]
#[path = "keyboard_tests.rs"]
mod tests;
