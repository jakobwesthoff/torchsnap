// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `TextField` entity, its painting element and input handler.
//!
//! The painting element and the `EntityInputHandler` follow GPUI's
//! `crates/gpui/examples/input.rs` (Zed, Apache-2.0, see
//! `THIRD-PARTY-NOTICES`). Editing itself lives in
//! [`EditorState`]; this module turns
//! keys, mouse and the platform's text services into calls on it, paints
//! it and reports changes as [`TextFieldEvent`]s.
//!
//! The field is one line, takes every string (placeholder, accessible
//! label, text) from its owner and reads its colours from the theme. Font,
//! size and line height come from the surrounding text style; the frame
//! around the field (border, padding, background) is the owner's, and so
//! is the focus ring. [`FieldFrame`](crate::controls::FieldFrame) draws
//! both, as a [`Select`](crate::controls::Select) of the same size has
//! them.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, Hsla, KeyContext, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ShapedLine, SharedString, Subscription, Task, TextRun,
    UTF16Selection, UnderlineStyle, Window, actions, div, point, prelude::*, px,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::a11y::{Accessible, Role};
use crate::key_table::{KeyTable, Keys, all, linux, mac};
use crate::text::editor_state::EditorState;
use crate::theme;
use crate::traits::Disableable;

mod a11y;
mod element;

pub use a11y::ActiveOption;
#[cfg(test)]
use a11y::should_measure;
use a11y::{LineMeasure, option_node, run_node, text_selection};
#[cfg(test)]
use a11y::{RunGeometry, text_run, word_starts};
use element::TextElement;

// =========================================================
// Actions and key bindings
// =========================================================

/// The key context the field sets on its root.
pub const CONTEXT: &str = "TextField";

/// A context key an ancestor sets while Left and Right move a selection,
/// such as through a grid's cells or a row of buttons; the field then
/// leaves those keys to it.
pub const LEFT_RIGHT_TAKEN: &str = "left_right_taken";

/// The context key the field adds while text is selected. Copy and Cut
/// are bound only then, so without a selection Cmd+C reaches the window's
/// own binding (a list window copies the selected row with it).
pub const HAS_SELECTION: &str = "has_selection";

actions!(
    text,
    [
        Backspace,
        Delete,
        /// Option+Backspace, Ctrl+Backspace on Linux.
        DeleteWordBackward,
        /// Option+Delete, Ctrl+Delete on Linux.
        DeleteWordForward,
        /// Cmd+Backspace and Ctrl+U, macOS only.
        DeleteToStart,
        /// Ctrl+K.
        DeleteToEnd,
        /// Ctrl+W, readline's `unix-word-rubout`.
        DeleteToPreviousWhitespace,
        Left,
        Right,
        WordLeft,
        WordRight,
        Home,
        End,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectToStart,
        SelectToEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        /// Enter. The field emits `Submitted` and passes the key on.
        Submit,
    ]
);

/// Cmd+Backspace, one key of [`DeleteToStart`]. The app binds the same key
/// for something else in some windows and narrows this row's context
/// there ([`KeyTable::narrow`]), which finds the row by these keys.
pub const DELETE_TO_START_KEYS: Keys = mac("cmd-backspace");

/// Ctrl+U, readline's `unix-line-discard`, the other key of
/// [`DeleteToStart`], public for the same reason as
/// [`DELETE_TO_START_KEYS`].
pub const LINE_DISCARD_KEYS: Keys = mac("ctrl-u");

/// Ctrl+Backspace, [`DeleteWordBackward`] on Linux, public for the same
/// reason as [`DELETE_TO_START_KEYS`]. It is a row of its own so the app
/// can narrow it without touching Option+Backspace on macOS.
pub const DELETE_WORD_LINUX_KEYS: Keys = linux("ctrl-backspace");

/// The field's keys under [`CONTEXT`]. Each window that shows a field
/// binds these once. A binding in a window's own context loses against
/// these while the field has focus, since the field's context is deeper;
/// keys the field does not bind (Up, Down, Escape, Tab) reach the window.
#[rustfmt::skip]
pub fn keys() -> KeyTable {
    let field = Some(CONTEXT);
    let with_selection = format!("{CONTEXT} && {HAS_SELECTION}");
    let with_selection = Some(with_selection.as_str());
    let caret = format!("{CONTEXT} && !{LEFT_RIGHT_TAKEN}");
    let caret = Some(caret.as_str());
    KeyTable::new()
        .bind(all("backspace"),                                 Backspace,                  field)
        .bind(all("shift-backspace"),                           Backspace,                  field)
        .bind(all("delete"),                                    Delete,                     field)
        .bind(mac("alt-backspace"),                             DeleteWordBackward,         field)
        .bind(DELETE_WORD_LINUX_KEYS,                           DeleteWordBackward,         field)
        .bind(mac("alt-delete").linux("ctrl-delete"),           DeleteWordForward,          field)
        .bind(DELETE_TO_START_KEYS,                             DeleteToStart,              field)
        .bind(all("left"),                                      Left,                       caret)
        .bind(all("right"),                                     Right,                      caret)
        .bind(mac("alt-left").linux("ctrl-left"),               WordLeft,                   field)
        .bind(mac("alt-right").linux("ctrl-right"),             WordRight,                  field)
        .bind(all("home"),                                      Home,                       field)
        .bind(mac("cmd-left"),                                  Home,                       field)
        .bind(all("end"),                                       End,                        field)
        .bind(mac("cmd-right"),                                 End,                        field)
        .bind(all("shift-left"),                                SelectLeft,                 field)
        .bind(all("shift-right"),                               SelectRight,                field)
        .bind(mac("shift-alt-left").linux("ctrl-shift-left"),   SelectWordLeft,             field)
        .bind(mac("shift-alt-right").linux("ctrl-shift-right"), SelectWordRight,            field)
        .bind(all("shift-home"),                                SelectToStart,              field)
        .bind(mac("shift-cmd-left"),                            SelectToStart,              field)
        .bind(all("shift-end"),                                 SelectToEnd,                field)
        .bind(mac("shift-cmd-right"),                           SelectToEnd,                field)
        .bind(mac("cmd-a").linux("ctrl-a"),                     SelectAll,                  field)
        .bind(mac("cmd-c").linux("ctrl-c"),                     Copy,                       with_selection)
        .bind(mac("cmd-x").linux("ctrl-x"),                     Cut,                        with_selection)
        .bind(mac("cmd-v").linux("ctrl-v"),                     Paste,                      field)
        .bind(mac("cmd-z").linux("ctrl-z"),                     Undo,                       field)
        .bind(mac("shift-cmd-z").linux("ctrl-shift-z"),         Redo,                       field)
        .bind(all("enter"),                                     Submit,                     field)
        // Readline keys, macOS only. Ctrl and Cmd are separate modifiers
        // there, so these never collide with the Cmd keys above; on Linux
        // Ctrl takes Cmd's place and Ctrl+A selects all.
        .bind(mac("ctrl-a"),                                    Home,                       field)
        .bind(mac("ctrl-e"),                                    End,                        field)
        .bind(LINE_DISCARD_KEYS,                                DeleteToStart,              field)
        .bind(mac("ctrl-k"),                                    DeleteToEnd,                field)
        .bind(mac("ctrl-w"),                                    DeleteToPreviousWhitespace, field)
}

// =========================================================
// The entity
// =========================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFieldEvent {
    /// The text changed: an edit, each step of an IME composition, undo,
    /// redo, or `set_text` with a different text.
    Changed,
    /// Enter was pressed.
    Submitted,
    /// The field lost focus.
    Blurred,
}

/// What a masked field paints for each grapheme of its text.
const MASK_CHAR: char = '\u{2022}';

const BLINK_INTERVAL: Duration = Duration::from_millis(500);

/// Tells a field what to show in place of its text, given the field's
/// current text. See [`TextField::set_preview_source`].
pub type PreviewSource = Rc<dyn Fn(&str, &Window, &App) -> Option<SharedString>>;

pub struct TextField {
    id: ElementId,
    aria_label: SharedString,
    placeholder: SharedString,
    /// Asked on every paint and edit for a text to show instead of the
    /// field's own.
    preview_source: Option<PreviewSource>,
    active_option: Option<ActiveOption>,
    disabled: bool,
    /// Paints one bullet per grapheme instead of the text.
    masked: bool,
    focus_handle: FocusHandle,
    state: EditorState,
    /// Layout and bounds of the last paint, for mouse hit testing and the
    /// IME's candidate window.
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// How far the text is shifted left so the cursor stays visible.
    scroll_x: Pixels,
    /// The line of the current frame for the text run node, filled by the
    /// text element's prepaint and emptied by the node's callback.
    a11y_measure: Rc<RefCell<Option<LineMeasure>>>,
    is_selecting: bool,
    cursor_visible: bool,
    /// Whether the blink task runs. It is false for a field that gained focus
    /// without a focus event reaching it.
    blinking: bool,
    blink_task: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextField {
    /// `aria_label` is the name assistive technology reads for the field.
    pub fn new(
        id: impl Into<ElementId>,
        aria_label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(true);

        // The blink timer runs only while the field has focus, so a hidden
        // window costs no wakeups.
        let focus_subscription = cx.on_focus(&focus_handle, window, |this, _, cx| {
            this.reset_blink(cx);
        });
        let blur_subscription = cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.cursor_visible = false;
            this.blinking = false;
            this.is_selecting = false;
            this.blink_task = Task::ready(());
            cx.emit(TextFieldEvent::Blurred);
            cx.notify();
        });

        Self {
            id: id.into(),
            aria_label: aria_label.into(),
            placeholder: SharedString::default(),
            preview_source: None,
            active_option: None,
            disabled: false,
            masked: false,
            focus_handle,
            state: EditorState::new(),
            last_layout: None,
            last_bounds: None,
            scroll_x: px(0.),
            a11y_measure: Rc::default(),
            is_selecting: false,
            cursor_visible: false,
            blinking: false,
            blink_task: Task::ready(()),
            _subscriptions: vec![focus_subscription, blur_subscription],
        }
    }

    pub fn text(&self) -> &str {
        self.state.text()
    }

    /// Names the option of the owner's list the user moved to, such as the
    /// selected search result, so assistive technology announces it while
    /// focus stays in the field. `None` when there is none.
    pub fn set_active_option(&mut self, option: Option<ActiveOption>, cx: &mut Context<Self>) {
        if self.active_option != option {
            self.active_option = option;
            cx.notify();
        }
    }

    /// The active option as assistive technology sees it: none for a
    /// masked field.
    pub fn exposed_active_option(&self) -> Option<&ActiveOption> {
        self.active_option.as_ref().filter(|_| !self.masked)
    }

    /// Selection, marked range and the rest, for reading.
    pub fn state(&self) -> &EditorState {
        &self.state
    }

    /// A masked field reports the password role and neither value,
    /// placeholder, text run nor caret, so assistive technology never reads
    /// the secret out.
    pub fn accessible(&self) -> Accessible {
        if self.masked {
            return Accessible::labelled(Role::PasswordInput, self.aria_label.clone())
                .disabled(self.disabled);
        }
        let accessible = Accessible::labelled(Role::TextInput, self.aria_label.clone())
            .valued(self.text().to_owned())
            .disabled(self.disabled);
        if self.placeholder.is_empty() {
            accessible
        } else {
            accessible.placeholdered(self.placeholder.clone())
        }
    }

    /// The text shown in a muted colour while the field is empty.
    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// Gives the field a way to ask what it should show instead of its
    /// text. While the source returns a text, the field paints it with the
    /// caret at its end and keeps its own text and its `Changed` events
    /// out of it: the preview is display only. The first thing that
    /// changes the field then makes the preview the field's text, see
    /// [`Self::adopt_preview`].
    pub fn set_preview_source(
        &mut self,
        source: impl Fn(&str, &Window, &App) -> Option<SharedString> + 'static,
    ) {
        self.preview_source = Some(Rc::new(source));
    }

    /// What the field shows instead of its text right now, if anything.
    fn preview(&self, window: &Window, cx: &App) -> Option<SharedString> {
        let source = self.preview_source.as_ref()?;
        source(self.state.text(), window, cx)
    }

    /// Makes the shown preview the field's text, the caret at its end, and
    /// says whether there was one. The caller then applies its edit or move
    /// to that text, so typing continues after the preview and a cursor
    /// key moves inside it. An edit emits `Changed` once for the adoption
    /// and the edit together (also when the edit itself changed nothing,
    /// as the text did change from what the owner holds); a move emits
    /// nothing, and from then on the text differs from what the owner
    /// showed the preview for, so the source stops answering.
    fn adopt_preview(&mut self, window: &Window, cx: &App) -> bool {
        let Some(preview) = self.preview(window, cx) else {
            return false;
        };
        self.state.set_text(&preview);
        true
    }

    /// A disabled field ignores keys, mouse and typed text, passes its
    /// keys on to the window and is no tab stop.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        // An owner may pass the state on every frame, and a notify per
        // frame would redraw the window without end.
        if self.disabled == disabled {
            return;
        }
        self.disabled = disabled;
        self.focus_handle = self.focus_handle.clone().tab_stop(!disabled);
        cx.notify();
    }

    /// Hides the text behind one bullet per grapheme, for secrets. Copy
    /// and Cut do nothing while masked and reach the window instead, so
    /// the text cannot leave through the clipboard. The whole text counts
    /// as one word, as in a macOS secure field: word moves, word deletes
    /// and a double click go to the ends, since word boundaries would show
    /// where the spaces are.
    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        self.masked = masked;
        self.state.set_masked(masked);
        cx.notify();
    }

    /// Selects the whole text from the owner's side, as Cmd+A does.
    pub fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.select_all();
        self.selection_changed(window, cx);
    }

    /// The text as painted: the text itself, or its bullets while masked.
    fn shown_text(&self) -> Cow<'_, str> {
        if self.masked {
            Cow::Owned(
                MASK_CHAR
                    .to_string()
                    .repeat(self.state.text().graphemes(true).count()),
            )
        } else {
            Cow::Borrowed(self.state.text())
        }
    }

    /// The painted position of the byte `offset` of the text. A bullet
    /// takes the place of a whole grapheme, so offsets inside one round
    /// down to its start.
    fn shown_offset(&self, offset: usize) -> usize {
        if !self.masked {
            return offset;
        }
        let before = self
            .state
            .text()
            .grapheme_indices(true)
            .take_while(|(start, _)| *start < offset)
            .count();
        before * MASK_CHAR.len_utf8()
    }

    /// The byte offset of the text for a painted position, the inverse of
    /// [`Self::shown_offset`] on grapheme boundaries.
    fn text_offset(&self, offset: usize) -> usize {
        if !self.masked {
            return offset;
        }
        let graphemes = offset / MASK_CHAR.len_utf8();
        let text = self.state.text();
        text.grapheme_indices(true)
            .nth(graphemes)
            .map_or(text.len(), |(start, _)| start)
    }

    pub fn is_masked(&self) -> bool {
        self.masked
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Replaces the text from the owner's side: the cursor goes to the
    /// end and the undo history starts over. Emits `Changed` only if the
    /// text differs.
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.state.text().to_string();
        self.state.set_text(text);
        if self.state.text() == before {
            self.selection_changed(window, cx);
        } else {
            self.content_changed(window, cx);
        }
    }

    /// Tells the platform's text services about the new text, restarts the
    /// blink and emits `Changed`.
    fn content_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus_handle);
        self.reset_blink(cx);
        cx.emit(TextFieldEvent::Changed);
        cx.notify();
    }

    fn selection_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus_handle);
        self.reset_blink(cx);
        cx.notify();
    }

    fn reset_blink(&mut self, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.blinking = true;
        self.blink_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK_INTERVAL).await;
                // The update fails once the entity is gone, which ends the loop.
                if this
                    .update(cx, |field, cx| {
                        field.cursor_visible = !field.cursor_visible;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
    }

    // =========================================================
    // Action handlers
    // =========================================================

    /// Runs a move or selection change, or passes the key on while
    /// disabled.
    fn moving(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        operation: impl FnOnce(&mut EditorState),
    ) {
        if self.disabled {
            cx.propagate();
            return;
        }
        self.adopt_preview(window, cx);
        operation(&mut self.state);
        self.selection_changed(window, cx);
    }

    /// Runs an edit, or passes the key on while disabled.
    fn editing(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        operation: impl FnOnce(&mut EditorState) -> bool,
    ) {
        if self.disabled {
            cx.propagate();
            return;
        }
        let adopted = self.adopt_preview(window, cx);
        if operation(&mut self.state) || adopted {
            self.content_changed(window, cx);
        } else {
            self.selection_changed(window, cx);
        }
    }

    fn copy_selection(&self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(
            self.state.selected_text().to_string(),
        ));
    }

    /// Wires every `text::*` action to the root element.
    fn on_actions(
        &self,
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        root.on_action(cx.listener(|this, _: &Backspace, window, cx| {
            this.editing(window, cx, EditorState::backspace)
        }))
        .on_action(
            cx.listener(|this, _: &Delete, window, cx| {
                this.editing(window, cx, EditorState::delete)
            }),
        )
        .on_action(cx.listener(|this, _: &DeleteWordBackward, window, cx| {
            this.editing(window, cx, EditorState::delete_word_backward)
        }))
        .on_action(cx.listener(|this, _: &DeleteWordForward, window, cx| {
            this.editing(window, cx, EditorState::delete_word_forward)
        }))
        .on_action(cx.listener(|this, _: &DeleteToStart, window, cx| {
            this.editing(window, cx, EditorState::delete_to_start)
        }))
        .on_action(cx.listener(|this, _: &DeleteToEnd, window, cx| {
            this.editing(window, cx, EditorState::delete_to_end)
        }))
        .on_action(
            cx.listener(|this, _: &DeleteToPreviousWhitespace, window, cx| {
                this.editing(window, cx, EditorState::delete_unix_word_backward)
            }),
        )
        .on_action(
            cx.listener(|this, _: &Left, window, cx| {
                this.moving(window, cx, EditorState::move_left)
            }),
        )
        .on_action(cx.listener(|this, _: &Right, window, cx| {
            this.moving(window, cx, EditorState::move_right)
        }))
        .on_action(cx.listener(|this, _: &WordLeft, window, cx| {
            this.moving(window, cx, EditorState::move_word_left)
        }))
        .on_action(cx.listener(|this, _: &WordRight, window, cx| {
            this.moving(window, cx, EditorState::move_word_right)
        }))
        .on_action(cx.listener(|this, _: &Home, window, cx| {
            this.moving(window, cx, EditorState::move_to_start)
        }))
        .on_action(cx.listener(|this, _: &End, window, cx| {
            this.moving(window, cx, EditorState::move_to_end)
        }))
        .on_action(cx.listener(|this, _: &SelectLeft, window, cx| {
            this.moving(window, cx, EditorState::select_left)
        }))
        .on_action(cx.listener(|this, _: &SelectRight, window, cx| {
            this.moving(window, cx, EditorState::select_right)
        }))
        .on_action(cx.listener(|this, _: &SelectWordLeft, window, cx| {
            this.moving(window, cx, EditorState::select_word_left)
        }))
        .on_action(cx.listener(|this, _: &SelectWordRight, window, cx| {
            this.moving(window, cx, EditorState::select_word_right)
        }))
        .on_action(cx.listener(|this, _: &SelectToStart, window, cx| {
            this.moving(window, cx, EditorState::select_to_start)
        }))
        .on_action(cx.listener(|this, _: &SelectToEnd, window, cx| {
            this.moving(window, cx, EditorState::select_to_end)
        }))
        .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
            // A preview has no selection to select.
            if this.preview(window, cx).is_none() {
                this.moving(window, cx, EditorState::select_all)
            }
        }))
        .on_action(cx.listener(|this, _: &Copy, _, cx| {
            if this.disabled || this.masked || !this.state.has_selection() {
                cx.propagate();
                return;
            }
            this.copy_selection(cx);
        }))
        .on_action(cx.listener(|this, _: &Cut, window, cx| {
            if this.disabled || this.masked || !this.state.has_selection() {
                cx.propagate();
                return;
            }
            this.copy_selection(cx);
            this.editing(window, cx, EditorState::delete_selection);
        }))
        .on_action(cx.listener(|this, _: &Paste, window, cx| {
            let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
                return;
            };
            this.editing(window, cx, |state| state.paste(&text));
        }))
        .on_action(
            cx.listener(|this, _: &Undo, window, cx| this.editing(window, cx, EditorState::undo)),
        )
        .on_action(
            cx.listener(|this, _: &Redo, window, cx| this.editing(window, cx, EditorState::redo)),
        )
        .on_action(cx.listener(|this, _: &Submit, _, cx| {
            // Passed on in any case, so a window's own Enter (run the
            // selected result, confirm a dialog) still fires.
            cx.propagate();
            if !this.disabled {
                cx.emit(TextFieldEvent::Submitted);
            }
        }))
    }

    // =========================================================
    // Mouse
    // =========================================================

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        window.focus(&self.focus_handle, cx);
        // The painted preview is not the text a position would point into.
        if self.preview(window, cx).is_some() {
            return;
        }
        let index = self.index_for_position(event.position);
        match event.click_count {
            1 => {
                self.is_selecting = true;
                if event.modifiers.shift {
                    self.state.select_to(index);
                } else {
                    self.state.move_to(index);
                }
            }
            2 => self.state.select_word_at(index),
            _ => self.state.select_all(),
        }
        self.selection_changed(window, cx);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting && !self.disabled {
            self.state
                .select_to(self.index_for_position(event.position));
            self.selection_changed(window, cx);
        }
    }

    fn index_for_position(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if self.state.text().is_empty() {
            return 0;
        }
        self.text_offset(line.closest_index_for_x(position.x - bounds.left() + self.scroll_x))
    }

    // =========================================================
    // What gets painted
    // =========================================================

    /// The string the field paints and its colour: a preview in the text
    /// colour, else the placeholder while the field is empty, the text
    /// muted while disabled, otherwise the text in the surrounding text
    /// colour.
    fn display(
        &self,
        preview: Option<&SharedString>,
        palette: &theme::Colors,
        text_color: Hsla,
    ) -> (SharedString, Hsla) {
        if let Some(preview) = preview {
            (preview.clone(), text_color)
        } else if self.state.text().is_empty() {
            (self.placeholder.clone(), palette.placeholder)
        } else if self.disabled {
            (
                SharedString::from(self.shown_text().into_owned()),
                palette.text_muted,
            )
        } else {
            (
                SharedString::from(self.shown_text().into_owned()),
                text_color,
            )
        }
    }

    /// `run` covers the whole painted string. Splits it around the open
    /// composition so only that is underlined.
    fn runs(&self, run: TextRun) -> Vec<TextRun> {
        let marked = self
            .state
            .marked_range()
            .filter(|_| !self.state.text().is_empty());
        let Some(marked) = marked else {
            return vec![run];
        };
        let total = run.len;
        let marked = self.shown_offset(marked.start)..self.shown_offset(marked.end);
        let underlined = TextRun {
            len: marked.len(),
            underline: Some(UnderlineStyle {
                color: Some(run.color),
                thickness: px(1.),
                wavy: false,
            }),
            ..run.clone()
        };
        vec![
            TextRun {
                len: marked.start,
                ..run.clone()
            },
            underlined,
            TextRun {
                len: total - marked.end,
                ..run
            },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect()
    }

    /// The painted layout, if it shows the current text. Until the next
    /// paint catches up after an edit it describes stale offsets.
    fn current_layout(&self) -> Option<&ShapedLine> {
        self.last_layout
            .as_ref()
            .filter(|line| line.text.as_ref() == self.shown_text())
    }
}

// =========================================================
// Platform text services (IME, dictation, the accent menu)
// =========================================================

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.state.range_from_utf16(&range_utf16);
        adjusted_range.replace(self.state.range_to_utf16(&range));
        Some(self.state.text()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.state.range_to_utf16(&self.state.selection()),
            reversed: self.state.is_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.state
            .marked_range()
            .map(|range| self.state.range_to_utf16(&range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.unmark();
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The platform delivers an Enter that no action took as a
        // newline. The field is one line, so that key never becomes text.
        if matches!(text, "\n" | "\r" | "\r\n") {
            return;
        }
        let adopted = self.adopt_preview(window, cx);
        let range = range_utf16.map(|range| self.state.range_from_utf16(&range));
        if self.state.replace(range, text) || adopted {
            self.content_changed(window, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let adopted = self.adopt_preview(window, cx);
        let range = range_utf16.map(|range| self.state.range_from_utf16(&range));
        if self
            .state
            .replace_and_mark(range, new_text, new_selected_range)
            || adopted
        {
            self.content_changed(window, cx);
        } else {
            cx.notify();
        }
    }

    /// Where the platform puts the candidate window, in window
    /// coordinates.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.current_layout()?;
        let range = self.state.range_from_utf16(&range_utf16);
        let left = element_bounds.left() - self.scroll_x;
        Some(Bounds::from_corners(
            point(
                left + line.x_for_index(self.shown_offset(range.start)),
                element_bounds.top(),
            ),
            point(
                left + line.x_for_index(self.shown_offset(range.end)),
                element_bounds.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let line = self.current_layout()?;
        let local = self.last_bounds?.localize(&point)?;
        let index = self.text_offset(line.closest_index_for_x(local.x + self.scroll_x));
        Some(self.state.offset_to_utf16(index))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.state.range_from_utf16(&range_utf16);
        self.state.set_selection(range, false);
        self.selection_changed(window, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.state.len_utf16())
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A field focused before its focus subscription existed (a
        // window focuses it while building itself) gets no focus
        // event, so the first render starts the blink instead.
        if !self.blinking && self.focus_handle.is_focused(window) {
            self.reset_blink(cx);
        }
        let mut context = KeyContext::default();
        context.add(CONTEXT);
        if self.state.has_selection() && !self.masked {
            context.add(HAS_SELECTION);
        }

        let root = div()
            .id(self.id.clone())
            .key_context(context)
            .track_focus(&self.focus_handle)
            .w_full();
        // The text run, the caret and the active option are built only while assistive
        // technology is connected, which forces a redraw when it connects.
        let text = (!self.masked && window.is_a11y_active()).then(|| self.text().to_owned());
        let selection = self.state.selection();
        let option = self.exposed_active_option().cloned();
        let reversed = self.state.is_reversed();
        let measure = self.a11y_measure.clone();
        let root = self.accessible().apply_with_children(root, move |builder| {
            let Some(text) = text else {
                return;
            };
            let run = builder.synthetic_node_id("text");
            let caret = text_selection(run, &text, selection, reversed);
            let measure = measure.take();
            builder.push_child(run, run_node(&text, measure.as_ref()));
            builder.parent_node().set_text_selection(caret);
            if let Some(option) = option {
                let id = builder.synthetic_node_id(("option", &option.key));
                if builder.push_child(id, option_node(&option)) {
                    builder.parent_node().set_active_descendant(id);
                }
            }
        });
        let root = if self.disabled {
            root
        } else {
            root.cursor(CursorStyle::IBeam)
        };
        self.on_actions(root, cx)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { field: cx.entity() })
    }
}

#[cfg(test)]
#[path = "text_field_tests.rs"]
mod tests;
