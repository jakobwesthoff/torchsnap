// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's actions, their key bindings and their handlers
//! (`useKeyboardNavigation.ts` and `actionSlots.ts` under `src/launcher/`
//! at `7181e771`).
//!
//! The slot keys come from the same table as the footer's key caps
//! (`slots::slot_key`), so a key shown in the footer is the key that runs.
//!
//! The slot keys are not in the keymap: `Launcher::key_rule` matches them
//! on the window's root. GPUI runs a keystroke's bindings before any key
//! listener, and only a key listener sees whether the platform repeats a
//! key that stays down (`KeyDownEvent::is_held`), so a slot key with a
//! binding would run on every repeat. The keymap holds one `NoAction` for
//! Cmd+, (Ctrl+, on Linux), which keeps the app's binding of that key from
//! taking it before the key rule (`open_settings_slot_unbinding`).

use gpui::{
    App, Context, EntityInputHandler as _, Focusable as _, InteractiveElement, KeyBinding,
    KeyDownEvent, Keystroke, MouseDownEvent, OperatingSystem, Window, actions,
};
use torchsnap_ui::actions::{FocusNext, FocusPrev, focus_keys};
use torchsnap_ui::key_table::{KeyTable, all};
use torchsnap_ui::keys::{key_system, runtime_binding};
use torchsnap_ui::primitive::SCROLLER_FOCUS;
use torchsnap_ui_kit::Slot;

use super::results::{self, PageTarget};
use super::session;
use super::{Launcher, Stop};
use crate::shared::launcher_parts::slots::{self, ALL_SLOTS, RunSlot};
use crate::views::activation::UserActivation;
pub use crate::views::keyboard::ViewSelectionMove;

actions!(launcher, [Cancel]);

/// Scrolls the shown detail half a page from the field, a list of lines
/// by half its rows in view: down for `true` (Ctrl+D), up for `false`
/// (Ctrl+U).
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct ScrollDetail(pub bool);

/// The launcher's context key while the shown detail is taller than its
/// pane; Ctrl+D and Ctrl+U scroll it then, and the field's Ctrl+U does not
/// delete.
pub(crate) const DETAIL_OVERFLOW: &str = "detail_overflow";

/// Scrolls the scrolling `div` of a view that has the focus by a line or,
/// for `page`, by its height; down for `down`.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct ScrollStop {
    pub down: bool,
    pub page: bool,
}

/// Moves the selection by one step.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = launcher, no_json)]
pub struct MoveSelection(pub ViewSelectionMove);

pub(super) const LAUNCHER_CONTEXT: &str = "Launcher";

/// The key context of a control of the card other than the field that has
/// focus: a notice's or a confirmation's button, or a link or a scrolling
/// `div` of a view (`torchsnap_ui::primitive::CONTENT_FOCUS`, which the
/// view's own elements carry). The arrows and Return then reach that
/// control.
pub(crate) use torchsnap_ui::primitive::CONTENT_FOCUS;

/// The key context of a waiting confirmation, around its dialog.
pub(super) const CONFIRM_CONTEXT: &str = "LauncherConfirm";

/// The launcher's context key while the shown view's stop that takes the
/// field's keys moves left and right: a grid of more than one column or a
/// row of buttons. Left and Right then move its selection; the search
/// field leaves them alone, its bindings require the key's absence.
pub(crate) const LEFT_RIGHT_TAKEN: &str = torchsnap_ui::text::text_field::LEFT_RIGHT_TAKEN;

/// The key context a slot's key requires. Enter always belongs to the
/// launcher, so it never reaches the search input; every other slot key
/// requires the selected entry to fill the slot, so an empty slot leaves
/// its key to the input.
fn slot_binding_context(slot: Slot) -> String {
    match slot {
        Slot::Primary => format!("{LAUNCHER_CONTEXT} && !{CONTENT_FOCUS}"),
        _ => format!("{LAUNCHER_CONTEXT} && {}", slots::slot_context_key(slot)),
    }
}

/// The launcher's own keys. The search input's keys are the text field's,
/// from the keymap's component entry.
#[rustfmt::skip]
pub fn keys() -> KeyTable {
    let launcher = Some(LAUNCHER_CONTEXT);
    let selection = format!("{LAUNCHER_CONTEXT} && !{CONTENT_FOCUS}");
    let selection = Some(selection.as_str());
    let grid = format!("{LAUNCHER_CONTEXT} && {LEFT_RIGHT_TAKEN} && !{CONTENT_FOCUS}");
    let grid = Some(grid.as_str());
    // The pane's context sits below the launcher's, and a plain key in a
    // predicate is looked up in the innermost context only.
    let scroller = format!("{LAUNCHER_CONTEXT} > {SCROLLER_FOCUS}");
    let scroller = Some(scroller.as_str());
    let detail = format!("{LAUNCHER_CONTEXT} && {DETAIL_OVERFLOW}");
    let detail = Some(detail.as_str());
    let confirm = Some(CONFIRM_CONTEXT);
    KeyTable::new()
        .bind(all("down"),     MoveSelection(ViewSelectionMove::Next),       selection)
        .bind(all("up"),       MoveSelection(ViewSelectionMove::Previous),   selection)
        .bind(all("pagedown"), MoveSelection(ViewSelectionMove::PageDown),   selection)
        .bind(all("pageup"),   MoveSelection(ViewSelectionMove::PageUp),     selection)
        .bind(all("down"),     ScrollStop { down: true,  page: false },      scroller)
        .bind(all("up"),       ScrollStop { down: false, page: false },      scroller)
        .bind(all("pagedown"), ScrollStop { down: true,  page: true },       scroller)
        .bind(all("pageup"),   ScrollStop { down: false, page: true },       scroller)
        .bind(all("left"),     MoveSelection(ViewSelectionMove::Left),       grid)
        .bind(all("right"),    MoveSelection(ViewSelectionMove::Right),      grid)
        .bind(all("escape"),   Cancel,                                       launcher)
        .bind(all("ctrl-d"),   ScrollDetail(true),                           detail)
        .bind(all("ctrl-u"),   ScrollDetail(false),                          detail)
        // The arrows step between a confirmation's two buttons, as Tab does.
        .bind(all("left"),     FocusPrev,                                    confirm)
        .bind(all("up"),       FocusPrev,                                    confirm)
        .bind(all("right"),    FocusNext,                                    confirm)
        .bind(all("down"),     FocusNext,                                    confirm)
        // Tab and Shift+Tab walk the card's controls; its focus trap keeps
        // them inside.
        .append(focus_keys(LAUNCHER_CONTEXT))
}

/// Every key of the launcher window on `os`: its table and the `NoAction`
/// for the open-settings slot's key, which is made at run time from the
/// slot table (`open_settings_slot_unbinding`).
pub fn bindings(os: OperatingSystem, cx: &App) -> Vec<KeyBinding> {
    let mut bindings = keys().bindings(os);
    bindings.push(open_settings_slot_unbinding(os, cx));
    bindings
}

/// Leaves Cmd+, (Ctrl+, on Linux) to the key rule while the selected
/// entry fills its open-settings slot, so the slot runs and not the app's
/// `OpenSettings`, which opens Torchsnap's settings in every other case.
///
/// The app binds Cmd+, without a context, which GPUI ranks at the depth
/// of the whole focus path, above every launcher binding with a context;
/// and it runs a keystroke's bindings before any key listener. So this
/// `NoAction` must match at that depth too, where it wins as the later
/// binding (`keymap::all_bindings` installs the window keys after the
/// app's) and drops the app's binding from the keystroke's matches.
/// `!!key` holds at the whole path's depth when any context on the path
/// carries `key`, which only the launcher's root does.
///
/// An `OpenSettings` handler on the launcher's root could decide the same,
/// but an action does not tell whether its key repeats, and a held slot
/// key runs its slot once per press (`key_rule`).
fn open_settings_slot_unbinding(os: OperatingSystem, cx: &App) -> KeyBinding {
    let slot = Slot::OpenSettings;
    let filled = format!("!!{}", slots::slot_context_key(slot));
    runtime_binding(
        &slots::slot_key(slot, os)
            .keystroke()
            .expect("every slot key has a GPUI name"),
        gpui::NoAction,
        Some(&filled),
        cx,
    )
}

/// The slot keys of `os` with the key context each requires, in GPUI's
/// binding form so they match a keystroke and a focus path as the keymap
/// would. They stay out of `bindings`: the launcher's key rule matches
/// them.
fn slot_keys(os: OperatingSystem, cx: &App) -> Vec<KeyBinding> {
    ALL_SLOTS
        .map(|slot| {
            runtime_binding(
                &slots::slot_key(slot, os)
                    .keystroke()
                    .expect("every slot key has a GPUI name"),
                RunSlot(slot),
                Some(&slot_binding_context(slot)),
                cx,
            )
        })
        .into()
}

/// The slot whose key `keystroke` is, if the key context on the focus
/// path, `contexts` from the root down, holds for it. The slot keys are
/// those of the system the keys are bound for.
fn slot_of(keystroke: &Keystroke, contexts: &[gpui::KeyContext], cx: &App) -> Option<Slot> {
    slot_keys(key_system(cx), cx).iter().find_map(|key| {
        let typed = key.match_keystrokes(std::slice::from_ref(keystroke)) == Some(false);
        let enabled = key
            .predicate()
            .is_none_or(|predicate| predicate.depth_of(contexts).is_some());
        let slot = key.action().as_any().downcast_ref::<RunSlot>()?.0;
        (typed && enabled).then_some(slot)
    })
}

impl Launcher {
    /// Registers the handler of every launcher action and the key rule on
    /// `element`, the view's root.
    pub(super) fn on_actions<E: InteractiveElement>(element: E, cx: &mut Context<Self>) -> E {
        element
            .on_action(cx.listener(Self::move_selection_action))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::scroll_detail_action))
            .on_action(cx.listener(Self::scroll_stop_action))
            .on_action(cx.listener(Self::run_slot_action))
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| {
                this.step_focus(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPrev, window, cx| {
                this.step_focus(false, window, cx);
            }))
            .on_key_down(cx.listener(Self::type_into_field))
            .capture_key_down(cx.listener(Self::key_rule))
            .capture_any_mouse_down(cx.listener(Self::watch_click_focus))
    }

    /// A press of the mouse may put the focus on another stop of the view,
    /// a list or tabgroup clicked on its empty area or frame. GPUI moves
    /// the focus while the press goes to the elements, after this capture
    /// listener, so the stop that counts is read now and again once the
    /// press is through. A press that ends on another counted stop is the
    /// user's move of the selection, as a Tab onto it is. A click on an
    /// entry tells the view through its own click path.
    fn watch_click_focus(
        &mut self,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.counted_stop(window);
        let launcher = cx.entity();
        window.defer(cx, move |window, cx| {
            launcher.update(cx, |launcher, cx| {
                if launcher.counted_stop(window) != before {
                    launcher.focus_moved_view_selection(window, cx);
                }
            });
        });
    }

    /// The launcher's rule for Return, Space and the slot keys, in the
    /// capture phase of the window's root: after the keystroke's bindings,
    /// which GPUI runs first, and before any other key listener. A
    /// key that stays down repeats on the platform; the press acts, its
    /// repeats do nothing:
    ///
    /// - Under an overlay, the host's confirmation or a view's, a repeat
    ///   of Return or Space presses no button, wherever the focus is and
    ///   whatever modifiers are down. GPUI clicks a focused button on the
    ///   key up after a Return or Space went down, and a stopped repeat
    ///   does not ask for that click.
    /// - A slot key runs its slot once per press, in the result list and
    ///   in a view.
    ///
    /// Every other key, a held letter in the field among them, goes on.
    fn key_rule(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let presses_a_button = matches!(event.keystroke.key.as_str(), "enter" | "space");
        if event.is_held && presses_a_button && self.overlay_open() {
            cx.stop_propagation();
            return;
        }
        let Some(slot) = slot_of(&event.keystroke, &window.context_stack(), cx) else {
            return;
        };
        cx.stop_propagation();
        if event.is_held {
            return;
        }
        // Any key ends the footer line, through a keystroke observer
        // (`Launcher::new`), and GPUI observes no key a listener stopped.
        if self.footer_line.take().is_some() {
            cx.notify();
        }
        self.run_slot_key(slot, window, cx);
    }

    /// Tab and Shift+Tab: the card's focus trap steps the focus along the
    /// controls of the card. A step onto a stop of a view that changes whose
    /// selection counts, such as from the field's active list to another
    /// list, is the user's move of the selection, as an arrow is.
    fn step_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.counted_stop(window);
        self.trap.step(forward, window, cx);
        if self.counted_stop(window) != before {
            self.focus_moved_view_selection(window, cx);
        }
    }

    /// The stop of the open view whose selection counts in `window`.
    fn counted_stop(&self, window: &Window) -> Option<usize> {
        self.view
            .as_ref()
            .and_then(|open| open.keyboard.current_stop(Some(window)))
    }

    /// A letter typed while a stop of the view has focus goes to the search
    /// field, which takes the focus back with it. The key's text is put in
    /// the field here, so it cannot start a dead-key or IME composition: the
    /// platform sends a composition to the element that has focus when the
    /// key goes down.
    ///
    /// Shortcuts and whitespace stay out. Space presses the focused control,
    /// and a shortcut belongs to its binding. A confirmation or a view's
    /// overlay holds the focus in its dialog, so nothing typed there reaches
    /// the field behind it.
    fn type_into_field(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = event.keystroke.key_char.as_deref() else {
            return;
        };
        let modifiers = event.keystroke.modifiers;
        let is_text = text.chars().all(|c| !c.is_control() && !c.is_whitespace());
        let on_a_stop = self.confirm.is_none()
            && self.view.as_ref().is_some_and(|open| {
                !open.keyboard.keyboard.overlay_shows()
                    && open.keyboard.report.focused_stop(window).is_some()
            });
        if !on_a_stop || !is_text || modifiers.control || modifiers.platform || modifiers.function {
            return;
        }
        cx.stop_propagation();
        window.focus(&self.input.focus_handle(cx), cx);
        // The field tells the launcher that its text changed, which cannot
        // happen while the launcher handles this key.
        let (input, text) = (self.input.clone(), text.to_owned());
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| {
                input.replace_text_in_range(None, &text, window, cx);
            });
        });
    }

    fn move_selection_action(
        &mut self,
        action: &MoveSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stamp = session::interaction(cx).bump();
        // A key that moves the selection overrides a row a Back remembered.
        self.remembered_row = None;
        if self.view.is_some() {
            self.move_view_selection(action.0, stamp, Some(window), cx);
            return;
        }
        self.move_selection(action.0);
        cx.notify();
    }

    /// Moves the selection one step through the inline view, which sits
    /// above the first row, and the rows.
    pub(super) fn move_selection(&mut self, step: ViewSelectionMove) {
        // The result list is no grid; Left and Right only reach a view's.
        if matches!(step, ViewSelectionMove::Left | ViewSelectionMove::Right) {
            return;
        }
        self.user_moved = true;
        let count = self.results.len();
        if matches!(
            step,
            ViewSelectionMove::PageDown | ViewSelectionMove::PageUp
        ) {
            self.page_selection(step == ViewSelectionMove::PageDown, count);
            return;
        }
        let up = step == ViewSelectionMove::Previous;
        match self.stop {
            Stop::Inline if !up && count > 0 => {
                self.stop = Stop::Row;
                self.list.select_first();
            }
            Stop::Inline => {}
            Stop::Row if up && self.list.selected() == 0 && self.live_inline().is_some() => {
                self.stop = Stop::Inline;
            }
            Stop::Row => self.list.move_by(if up { -1 } else { 1 }, count),
        }
    }

    /// Pages the selection through the rows: a page is the rows that fit
    /// beside the inline view, a page down from the view selects the last
    /// row of the first page, and a page up from the first row reaches the
    /// view.
    fn page_selection(&mut self, down: bool, count: usize) {
        let inline_live = self.live_inline().is_some();
        // The selection can rest on a row of a list that emptied under it;
        // the way out is up to the inline view.
        if count == 0 {
            if !down && self.stop == Stop::Row && inline_live {
                self.stop = Stop::Inline;
            }
            return;
        }
        let from = match self.stop {
            Stop::Inline if !inline_live => return,
            Stop::Inline => None,
            Stop::Row => Some(self.list.selected()),
        };
        match results::page_target(from, count, self.list.page_size(), inline_live, down) {
            PageTarget::Row(row) => {
                // From the view the rows show from their top.
                if self.stop == Stop::Inline {
                    self.list.select_first();
                }
                self.stop = Stop::Row;
                self.list.select(row, count);
            }
            PageTarget::Inline => self.stop = Stop::Inline,
            PageTarget::Stay => {}
        }
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.escape(window, cx);
    }

    fn scroll_detail_action(
        &mut self,
        action: &ScrollDetail,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &self.view {
            open.scroll_detail(action.0, cx);
            cx.notify();
        }
    }

    fn scroll_stop_action(
        &mut self,
        action: &ScrollStop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &self.view
            && open
                .keyboard
                .scroll_focused(action.down, action.page, window)
        {
            cx.notify();
        }
    }

    /// A click on a hint of the footer, which does what the slot's key does.
    fn run_slot_action(&mut self, action: &RunSlot, window: &mut Window, cx: &mut Context<Self>) {
        self.run_slot_key(action.0, window, cx);
    }

    fn run_slot_key(&mut self, slot: Slot, window: &mut Window, cx: &mut Context<Self>) {
        if self.view.is_some() {
            // The key press is the user's input that runs the view's action.
            let stamp = session::interaction(cx).bump();
            #[expect(
                clippy::disallowed_methods,
                reason = "the key press is the user's input that runs the view's action"
            )]
            let activation = UserActivation::from_user_input(stamp);
            self.run_view_slot(slot, activation, Some(window), cx);
            return;
        }
        self.run_slot(slot, window, cx);
    }
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
