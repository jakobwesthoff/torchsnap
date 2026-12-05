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
//! is the focus ring, which the owner draws round its frame with
//! [`focus_ring`](crate::focus_ring::focus_ring) and the field's focus
//! handle.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla,
    InspectorElementId, KeyBinding, KeyContext, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString, Style,
    Subscription, Task, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point,
    prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::a11y::{Accessible, Role};
use crate::text::editor_state::EditorState;
use crate::theme;
use crate::traits::Disableable;

// =========================================================
// Actions and key bindings
// =========================================================

/// The key context the field sets on its root.
pub const CONTEXT: &str = "TextField";

/// A context key an ancestor sets while Left and Right move through a grid
/// of cells; the field then leaves those keys to it.
pub const GRID_COLUMNS: &str = "grid_columns";

/// The context key the field adds while text is selected. Copy and Cut
/// are bound only then, so without a selection Cmd+C reaches the window's
/// own binding (a list window copies the selected row with it).
pub const HAS_SELECTION: &str = "has_selection";

actions!(
    text,
    [
        Backspace,
        Delete,
        /// Option+Backspace.
        DeleteWordBackward,
        /// Option+Delete.
        DeleteWordForward,
        /// Cmd+Backspace and Ctrl+U.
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

/// The field's keys under [`CONTEXT`]. Each window that shows a field
/// binds these once. A binding in a window's own context loses against
/// these while the field has focus, since the field's context is deeper;
/// keys the field does not bind (Up, Down, Escape, Tab) reach the window.
pub fn bindings() -> Vec<KeyBinding> {
    let field = Some(CONTEXT);
    let with_selection = Some("TextField && has_selection");
    let caret = format!("{CONTEXT} && !{GRID_COLUMNS}");
    vec![
        KeyBinding::new("backspace", Backspace, field),
        KeyBinding::new("shift-backspace", Backspace, field),
        KeyBinding::new("delete", Delete, field),
        KeyBinding::new("alt-backspace", DeleteWordBackward, field),
        KeyBinding::new("alt-delete", DeleteWordForward, field),
        KeyBinding::new("cmd-backspace", DeleteToStart, field),
        KeyBinding::new("left", Left, Some(&caret)),
        KeyBinding::new("right", Right, Some(&caret)),
        KeyBinding::new("alt-left", WordLeft, field),
        KeyBinding::new("alt-right", WordRight, field),
        KeyBinding::new("home", Home, field),
        KeyBinding::new("cmd-left", Home, field),
        KeyBinding::new("end", End, field),
        KeyBinding::new("cmd-right", End, field),
        KeyBinding::new("shift-left", SelectLeft, field),
        KeyBinding::new("shift-right", SelectRight, field),
        KeyBinding::new("shift-alt-left", SelectWordLeft, field),
        KeyBinding::new("shift-alt-right", SelectWordRight, field),
        KeyBinding::new("shift-home", SelectToStart, field),
        KeyBinding::new("shift-cmd-left", SelectToStart, field),
        KeyBinding::new("shift-end", SelectToEnd, field),
        KeyBinding::new("shift-cmd-right", SelectToEnd, field),
        KeyBinding::new("cmd-a", SelectAll, field),
        KeyBinding::new("cmd-c", Copy, with_selection),
        KeyBinding::new("cmd-x", Cut, with_selection),
        KeyBinding::new("cmd-v", Paste, field),
        KeyBinding::new("cmd-z", Undo, field),
        KeyBinding::new("shift-cmd-z", Redo, field),
        KeyBinding::new("enter", Submit, field),
        // Readline keys. Ctrl and Cmd are separate modifiers on macOS, so
        // these never collide with the Cmd bindings above.
        KeyBinding::new("ctrl-a", Home, field),
        KeyBinding::new("ctrl-e", End, field),
        KeyBinding::new("ctrl-u", DeleteToStart, field),
        KeyBinding::new("ctrl-k", DeleteToEnd, field),
        KeyBinding::new("ctrl-w", DeleteToPreviousWhitespace, field),
    ]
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

// =========================================================
// Text for assistive technology
// =========================================================

/// What the field measured of its painted line in one frame, kept for the
/// text run node. The node is described in `render`, one step before
/// layout, so the line of the same frame reaches it through a cell that
/// `TextElement::prepaint` fills.
struct LineMeasure {
    line: ShapedLine,
    /// Where the text element sits in the window, in logical pixels.
    bounds: Bounds<Pixels>,
    scroll_x: Pixels,
    /// Physical pixels per logical pixel. Node bounds are physical.
    scale: f32,
}

/// Where the characters of a text run are on screen, in the physical
/// window pixels AccessKit nodes use. Positions and widths are relative to
/// the left edge of `bounds`, one per grapheme like the run's lengths.
struct RunGeometry {
    bounds: gpui::accesskit::Rect,
    positions: Vec<f32>,
    widths: Vec<f32>,
    word_starts: Vec<u8>,
}

/// Whether the field measures its line for assistive technology: only
/// while a reader is connected, and never for a masked field, whose
/// characters are not exposed.
fn should_measure(active: bool, masked: bool) -> bool {
    active && !masked
}

/// Grapheme indices at which the editor's words start (`EditorState`
/// moves by the same UAX 29 words). AccessKit stores them as `u8`, and the
/// consumer casts the end caret's index to `u8` as well, so a run of more
/// than 255 graphemes gets none rather than boundaries that wrap around.
fn word_starts(text: &str) -> Vec<u8> {
    if text.graphemes(true).count() > usize::from(u8::MAX) {
        return Vec::new();
    }
    text.unicode_word_indices()
        .map(|(start, _)| {
            u8::try_from(text[..start].graphemes(true).count())
                .expect("a word starts inside at most 255 graphemes")
        })
        .collect()
}

impl RunGeometry {
    /// `None` when the measured line shows other text than `text` (the field
    /// was edited after the line was shaped), as positions of the wrong
    /// text would not match the run's lengths.
    fn measure(text: &str, measure: &LineMeasure) -> Option<Self> {
        let scale = measure.scale;
        // The text element is as tall as one line; a scrolled field draws
        // its line shifted left, so the run starts left of the element.
        let left = f32::from(measure.bounds.left() - measure.scroll_x) * scale;
        let top = f32::from(measure.bounds.top()) * scale;
        let bottom = f32::from(measure.bounds.bottom()) * scale;
        let rect = |width: f32| gpui::accesskit::Rect {
            x0: f64::from(left),
            y0: f64::from(top),
            x1: f64::from(left + width),
            y1: f64::from(bottom),
        };

        // An empty field shows its placeholder in the measured line, which
        // is no text of the run. The run keeps a zero-width box where the
        // caret sits.
        if text.is_empty() {
            return Some(Self {
                bounds: rect(0.),
                positions: Vec::new(),
                widths: Vec::new(),
                word_starts: Vec::new(),
            });
        }
        if measure.line.text.as_ref() != text {
            return None;
        }

        let line_width = f32::from(measure.line.width) * scale;
        let positions: Vec<f32> = text
            .grapheme_indices(true)
            .map(|(start, _)| f32::from(measure.line.x_for_index(start)) * scale)
            .collect();
        let widths = positions
            .iter()
            .enumerate()
            .map(|(index, position)| {
                let end = positions.get(index + 1).copied().unwrap_or(line_width);
                (end - position).max(0.)
            })
            .collect();
        Some(Self {
            bounds: rect(line_width),
            positions,
            widths,
            word_starts: word_starts(text),
        })
    }
}

/// The run node of the whole line, with the geometry when there is some.
/// A screen reader reads the field's text and echoes typed characters from
/// it. A character is a grapheme, the unit the caret moves by, so the
/// lengths (in UTF-8 bytes) are per grapheme.
fn text_run(text: &str, geometry: Option<&RunGeometry>) -> gpui::accesskit::Node {
    let mut run = gpui::accesskit::Node::new(Role::TextRun);
    run.set_value(text);
    run.set_character_lengths(
        text.graphemes(true)
            .map(|grapheme| u8::try_from(grapheme.len()).unwrap_or(u8::MAX))
            .collect::<Vec<_>>(),
    );
    if let Some(geometry) = geometry {
        run.set_bounds(geometry.bounds);
        run.set_character_positions(geometry.positions.clone());
        run.set_character_widths(geometry.widths.clone());
        run.set_word_starts(geometry.word_starts.clone());
        // The consumer computes no bounding boxes of a run without a
        // direction.
        run.set_text_direction(gpui::accesskit::TextDirection::LeftToRight);
    }
    run
}

/// The run node for `text` as `measure` describes the painted line.
fn run_node(text: &str, measure: Option<&LineMeasure>) -> gpui::accesskit::Node {
    let geometry = measure.and_then(|measure| RunGeometry::measure(text, measure));
    text_run(text, geometry.as_ref())
}

/// Where the caret (a collapsed selection) or the selection sits in the
/// text run `run`, counted in graphemes like the run's lengths. A reversed
/// selection has its focus, the end the caret moves, at the start.
fn text_selection(
    run: gpui::accesskit::NodeId,
    text: &str,
    selection: Range<usize>,
    reversed: bool,
) -> gpui::accesskit::TextSelection {
    let position = |offset: usize| gpui::accesskit::TextPosition {
        node: run,
        character_index: text[..offset].graphemes(true).count(),
    };
    let (start, end) = (position(selection.start), position(selection.end));
    let (anchor, focus) = if reversed { (end, start) } else { (start, end) };
    gpui::accesskit::TextSelection { anchor, focus }
}

/// The option of a list next to the field that a keyboard user has moved
/// to, while keyboard focus stays in the field (a combo box).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveOption {
    /// Tells options apart. A new key is a new node, which readers announce
    /// as a focus change.
    pub key: SharedString,
    /// What the reader says for the option.
    pub label: SharedString,
    /// Counted from 1.
    pub position: usize,
    pub size: usize,
}

/// The option as a node under the field. The field names it as its active
/// descendant, which AccessKit reports as the focused node. GPUI's own
/// `aria_active_descendant` needs the option below the focused element, and
/// the owner's list is a sibling of the field, so the field carries a node
/// of its own for the option.
fn option_node(option: &ActiveOption) -> gpui::accesskit::Node {
    let mut node = gpui::accesskit::Node::new(Role::ListBoxOption);
    node.set_label(option.label.to_string());
    node.set_selected(true);
    node.set_position_in_set(option.position);
    node.set_size_of_set(option.size);
    node
}

/// What a masked field paints for each grapheme of its text.
const MASK_CHAR: char = '\u{2022}';

const CURSOR_WIDTH: Pixels = px(1.5);
const BLINK_INTERVAL: Duration = Duration::from_millis(500);

pub struct TextField {
    id: ElementId,
    aria_label: SharedString,
    placeholder: SharedString,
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

    /// Selection, marked range and the rest, for reading.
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

    /// A disabled field ignores keys, mouse and typed text, passes its
    /// keys on to the window and is no tab stop.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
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
        cx.notify();
    }

    /// Selects the whole text from the owner's side, as Cmd+A does.
    pub(crate) fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        if operation(&mut self.state) {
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
            let operation = if this.masked {
                EditorState::delete_to_start
            } else {
                EditorState::delete_word_backward
            };
            this.editing(window, cx, operation)
        }))
        .on_action(cx.listener(|this, _: &DeleteWordForward, window, cx| {
            let operation = if this.masked {
                EditorState::delete_to_end
            } else {
                EditorState::delete_word_forward
            };
            this.editing(window, cx, operation)
        }))
        .on_action(cx.listener(|this, _: &DeleteToStart, window, cx| {
            this.editing(window, cx, EditorState::delete_to_start)
        }))
        .on_action(cx.listener(|this, _: &DeleteToEnd, window, cx| {
            this.editing(window, cx, EditorState::delete_to_end)
        }))
        .on_action(
            cx.listener(|this, _: &DeleteToPreviousWhitespace, window, cx| {
                let operation = if this.masked {
                    EditorState::delete_to_start
                } else {
                    EditorState::delete_unix_word_backward
                };
                this.editing(window, cx, operation)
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
            let operation = if this.masked {
                EditorState::move_to_start
            } else {
                EditorState::move_word_left
            };
            this.moving(window, cx, operation)
        }))
        .on_action(cx.listener(|this, _: &WordRight, window, cx| {
            let operation = if this.masked {
                EditorState::move_to_end
            } else {
                EditorState::move_word_right
            };
            this.moving(window, cx, operation)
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
            let operation = if this.masked {
                EditorState::select_to_start
            } else {
                EditorState::select_word_left
            };
            this.moving(window, cx, operation)
        }))
        .on_action(cx.listener(|this, _: &SelectWordRight, window, cx| {
            let operation = if this.masked {
                EditorState::select_to_end
            } else {
                EditorState::select_word_right
            };
            this.moving(window, cx, operation)
        }))
        .on_action(cx.listener(|this, _: &SelectToStart, window, cx| {
            this.moving(window, cx, EditorState::select_to_start)
        }))
        .on_action(cx.listener(|this, _: &SelectToEnd, window, cx| {
            this.moving(window, cx, EditorState::select_to_end)
        }))
        .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
            this.moving(window, cx, EditorState::select_all)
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
            // Word boundaries of a secret would show where its spaces are.
            2 if self.masked => self.state.select_all(),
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

    /// The string the field paints and its colour: the placeholder while
    /// the field is empty, the text muted while disabled, otherwise the
    /// text in the surrounding text colour.
    fn display(&self, palette: &theme::Palette, text_color: Hsla) -> (SharedString, Hsla) {
        if self.state.text().is_empty() {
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
        let range = range_utf16.map(|range| self.state.range_from_utf16(&range));
        if self.state.replace(range, text) {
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
        let range = range_utf16.map(|range| self.state.range_from_utf16(&range));
        if self
            .state
            .replace_and_mark(range, new_text, new_selected_range)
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

// =========================================================
// The text element: shaping, selection, cursor, input registration
// =========================================================

struct TextElement {
    field: Entity<TextField>,
}

struct Prepaint {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: Option<PaintQuad>,
    scroll_x: Pixels,
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl gpui::Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let palette = theme::palette(cx);
        let field = self.field.read(cx);
        let state = &field.state;
        let style = window.text_style();
        let is_placeholder = state.text().is_empty();

        let (display_text, color) = field.display(&palette, style.color);
        let runs = field.runs(TextRun {
            len: display_text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        });

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        // Keep the cursor inside the visible width. The placeholder never
        // scrolls.
        let cursor_x = line.x_for_index(if is_placeholder {
            0
        } else {
            field.shown_offset(state.cursor())
        });
        let visible = bounds.size.width - CURSOR_WIDTH;
        let mut scroll_x = if is_placeholder {
            px(0.)
        } else {
            field.scroll_x
        };
        if cursor_x - scroll_x > visible {
            scroll_x = cursor_x - visible;
        }
        if cursor_x < scroll_x {
            scroll_x = cursor_x;
        }
        if scroll_x < px(0.) {
            scroll_x = px(0.);
        }

        let selection = state.selection();
        let selection = field.shown_offset(selection.start)..field.shown_offset(selection.end);
        let selection = (!is_placeholder && !selection.is_empty()).then(|| {
            fill(
                Bounds::from_corners(
                    point(
                        bounds.left() - scroll_x + line.x_for_index(selection.start),
                        bounds.top(),
                    ),
                    point(
                        bounds.left() - scroll_x + line.x_for_index(selection.end),
                        bounds.bottom(),
                    ),
                ),
                palette.text_selection,
            )
        });
        let show_cursor = field.cursor_visible
            && !field.disabled
            && field.focus_handle.is_focused(window)
            && !state.has_selection();
        let cursor = show_cursor.then(|| {
            fill(
                Bounds::new(
                    point(bounds.left() - scroll_x + cursor_x, bounds.top()),
                    size(CURSOR_WIDTH, bounds.size.height),
                ),
                style.color,
            )
        });

        Prepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Registers the field as the window's text receiver for the next
        // frame. Without it typed characters and the IME never reach the
        // entity, which is how a disabled field ignores them.
        let (focus_handle, disabled) = {
            let field = self.field.read(cx);
            (field.focus_handle.clone(), field.disabled)
        };
        if !disabled {
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, self.field.clone()),
                cx,
            );
        }

        let a11y_active = window.is_a11y_active();
        let line = prepaint.line.clone();
        let selection = prepaint.selection.take();
        let cursor = prepaint.cursor.take();
        let origin = point(bounds.left() - prepaint.scroll_x, bounds.top());
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = selection {
                window.paint_quad(selection);
            }
            line.paint(
                origin,
                window.line_height(),
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .expect("the line was shaped by this window's text system");
            if let Some(cursor) = cursor {
                window.paint_quad(cursor);
            }
        });

        let scroll_x = prepaint.scroll_x;
        let scale = window.scale_factor();
        self.field.update(cx, |field, _| {
            *field.a11y_measure.borrow_mut() =
                should_measure(a11y_active, field.masked).then(|| LineMeasure {
                    line: line.clone(),
                    bounds,
                    scroll_x,
                    scale,
                });
            field.last_layout = Some(line);
            field.last_bounds = Some(bounds);
            field.scroll_x = scroll_x;
        });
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
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{
        ClipboardItem, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
        TestAppContext, VisualTestContext, point,
    };

    use super::*;
    use crate::actions::{FocusNext, FocusPrev, focus_bindings, move_focus};

    actions!(text_field_test, [HostCopy, HostConfirm, HostUp]);

    /// A window root in a `Host` context that binds Cmd+C, Enter and Up
    /// itself, so a test sees which keys the field passes on.
    struct Host {
        field: Entity<TextField>,
        other: FocusHandle,
        copied: bool,
        confirmed: bool,
        up: bool,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("Host")
                .on_action(cx.listener(|this, _: &HostCopy, _, _| this.copied = true))
                .on_action(cx.listener(|this, _: &HostConfirm, _, _| this.confirmed = true))
                .on_action(cx.listener(|this, _: &HostUp, _, _| this.up = true))
                .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
                .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
                .child(self.field.clone())
                .child(div().id("other").track_focus(&self.other).h_4())
        }
    }

    fn host(cx: &mut TestAppContext) -> (Entity<Host>, Entity<TextField>, &mut VisualTestContext) {
        cx.update(|cx| {
            cx.bind_keys(bindings());
            cx.bind_keys(focus_bindings("Host"));
            cx.bind_keys([
                KeyBinding::new("cmd-c", HostCopy, Some("Host")),
                KeyBinding::new("enter", HostConfirm, Some("Host")),
                KeyBinding::new("up", HostUp, Some("Host")),
            ]);
        });
        let (host, cx) = cx.add_window_view(|window, cx| {
            let field = cx.new(|cx| TextField::new("query", "Search", window, cx));
            window.focus(&field.focus_handle(cx), cx);
            Host {
                field,
                other: cx.focus_handle().tab_stop(true),
                copied: false,
                confirmed: false,
                up: false,
            }
        });
        let field = host.read_with(cx, |host, _| host.field.clone());
        // GPUI reports focus changes only for the active window.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (host, field, cx)
    }

    fn read(field: &Entity<TextField>, cx: &mut VisualTestContext) -> (String, Range<usize>) {
        field.read_with(cx, |field, _| {
            (field.text().to_string(), field.state().selection())
        })
    }

    fn set_text(field: &Entity<TextField>, text: &str, cx: &mut VisualTestContext) {
        field.update_in(cx, |field, window, cx| field.set_text(text, window, cx));
        cx.run_until_parked();
    }

    /// Records every event `field` emits.
    fn record(
        field: &Entity<TextField>,
        cx: &mut VisualTestContext,
    ) -> (Rc<RefCell<Vec<TextFieldEvent>>>, gpui::Subscription) {
        let events = Rc::new(RefCell::new(Vec::new()));
        let subscription = cx.update({
            let events = events.clone();
            let field = field.clone();
            move |_, cx| {
                cx.subscribe(&field, move |_, event: &TextFieldEvent, _| {
                    events.borrow_mut().push(*event)
                })
            }
        });
        (events, subscription)
    }

    /// Sets each row's text, presses its keys and collects the rows whose
    /// text or selection differ.
    fn check_keys(rows: &[(&str, &str, &str, Range<usize>)], cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        let failures: Vec<String> = rows
            .iter()
            .filter_map(|(before, keys, text, selection)| {
                set_text(&field, before, cx);
                cx.simulate_keystrokes(keys);
                let actual = read(&field, cx);
                (actual != (text.to_string(), selection.clone())).then(|| {
                    format!(
                        "{before:?} {keys:?}: expected ({text:?}, {selection:?}), got {actual:?}"
                    )
                })
            })
            .collect();
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    // =========================================================
    // Keys
    // =========================================================

    #[gpui::test]
    fn typing_inserts_text(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        cx.simulate_input("ter");
        assert_eq!(read(&field, cx), ("ter".into(), 3..3));
    }

    #[gpui::test]
    #[rustfmt::skip]
    fn editing_and_movement_keys(cx: &mut TestAppContext) {
        check_keys(&[
            ("abc", "left backspace", "ac", 1..1),
            ("abc", "left left delete", "ac", 1..1),
            ("", "backspace delete", "", 0..0),
            ("ae\u{301}", "backspace", "a", 1..1),
            ("foo bar", "alt-left", "foo bar", 4..4),
            ("foo bar", "alt-left alt-left alt-right", "foo bar", 3..3),
            ("foo bar", "alt-backspace", "foo ", 4..4),
            ("foo bar", "cmd-left alt-delete", " bar", 0..0),
            ("foo bar", "cmd-left", "foo bar", 0..0),
            ("foo bar", "home end", "foo bar", 7..7),
            ("foo bar", "cmd-left cmd-right", "foo bar", 7..7),
            ("foo bar", "left cmd-backspace", "r", 0..0),
            ("foo bar", "shift-left shift-left", "foo bar", 5..7),
            ("foo bar", "shift-alt-left", "foo bar", 4..7),
            ("foo bar", "cmd-left shift-alt-right", "foo bar", 0..3),
            ("foo bar", "left shift-cmd-left", "foo bar", 0..6),
            ("foo bar", "cmd-left shift-cmd-right", "foo bar", 0..7),
            ("foo bar", "shift-home", "foo bar", 0..7),
            ("foo bar", "home shift-end", "foo bar", 0..7),
            ("foo bar", "cmd-left shift-right shift-right right", "foo bar", 2..2),
            ("foo bar", "cmd-a", "foo bar", 0..7),
            ("foo bar", "cmd-a backspace", "", 0..0),
        ], cx);
    }

    /// The five readline keys of the launcher (H11).
    #[gpui::test]
    #[rustfmt::skip]
    fn readline_keys(cx: &mut TestAppContext) {
        check_keys(&[
            ("foo bar", "ctrl-a", "foo bar", 0..0),
            ("foo bar", "ctrl-a ctrl-e", "foo bar", 7..7),
            ("foo bar", "left left ctrl-u", "ar", 0..0),
            ("foo bar", "left left ctrl-k", "foo b", 5..5),
            ("foo bar baz", "ctrl-w", "foo bar ", 8..8),
            ("foo-bar baz ", "ctrl-w", "foo-bar ", 8..8),
        ], cx);
    }

    #[gpui::test]
    fn keys_the_field_does_not_handle_reach_the_window(cx: &mut TestAppContext) {
        let (host, _, cx) = host(cx);
        cx.simulate_keystrokes("up");
        host.read_with(cx, |host, _| assert!(host.up));
    }

    // =========================================================
    // Clipboard
    // =========================================================

    #[gpui::test]
    fn cmd_c_copies_a_selection_and_falls_through_without_one(cx: &mut TestAppContext) {
        let (host, _, cx) = host(cx);
        cx.simulate_input("ma");
        cx.simulate_keystrokes("cmd-c");
        host.read_with(cx, |host, _| assert!(host.copied));
        assert_eq!(cx.read_from_clipboard(), None);

        host.update(cx, |host, _| host.copied = false);
        cx.simulate_keystrokes("cmd-a cmd-c");
        host.read_with(cx, |host, _| assert!(!host.copied));
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("ma".into())
        );
    }

    #[gpui::test]
    fn cut_and_paste_go_through_the_clipboard(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        cx.simulate_input("abc");
        cx.simulate_keystrokes("cmd-a cmd-x");
        assert_eq!(read(&field, cx), ("".into(), 0..0));
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("abc".into())
        );
        cx.simulate_keystrokes("cmd-v cmd-v");
        assert_eq!(read(&field, cx), ("abcabc".into(), 6..6));

        cx.write_to_clipboard(ClipboardItem::new_string("a\nb\tc".into()));
        cx.simulate_keystrokes("cmd-a cmd-v");
        assert_eq!(read(&field, cx), ("a b c".into(), 5..5));
    }

    // =========================================================
    // Undo, IME, events
    // =========================================================

    #[gpui::test]
    fn cmd_z_undoes_and_shift_cmd_z_redoes(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        cx.simulate_input("ab");
        cx.simulate_keystrokes("left");
        cx.simulate_input("x");
        assert_eq!(read(&field, cx), ("axb".into(), 2..2));
        cx.simulate_keystrokes("cmd-z");
        assert_eq!(read(&field, cx), ("ab".into(), 1..1));
        cx.simulate_keystrokes("cmd-z");
        assert_eq!(read(&field, cx), ("".into(), 0..0));
        cx.simulate_keystrokes("cmd-shift-z cmd-shift-z");
        assert_eq!(read(&field, cx), ("axb".into(), 2..2));
    }

    #[gpui::test]
    fn ime_marked_text_is_replaced_by_the_committed_text(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        set_text(&field, "ab", cx);
        let (events, _subscription) = record(&field, cx);
        field.update_in(cx, |field, window, cx| {
            field.replace_and_mark_text_in_range(None, "かん", Some(1..1), window, cx);
            assert_eq!(field.text(), "abかん");
            // The platform counts in UTF-16 units.
            assert_eq!(field.marked_text_range(window, cx), Some(2..4));
            assert_eq!(
                field
                    .selected_text_range(false, window, cx)
                    .map(|s| s.range),
                Some(3..3)
            );
            assert_eq!(field.text_length_utf16(window, cx), Some(4));

            field.replace_text_in_range(None, "漢", window, cx);
            assert_eq!(field.text(), "ab漢");
            assert_eq!(field.marked_text_range(window, cx), None);

            let mut adjusted = None;
            assert_eq!(
                field.text_for_range(2..3, &mut adjusted, window, cx),
                Some("漢".into())
            );
            assert_eq!(adjusted, Some(2..3));

            field.set_selected_text_range(0..3, window, cx);
            assert_eq!(field.state().selection(), 0..5);
        });
        assert_eq!(*events.borrow(), [TextFieldEvent::Changed; 2]);
    }

    #[gpui::test]
    fn unmark_keeps_the_composed_text(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        field.update_in(cx, |field, window, cx| {
            field.replace_and_mark_text_in_range(None, "か", None, window, cx);
            field.unmark_text(window, cx);
            assert_eq!(field.text(), "か");
            assert_eq!(field.marked_text_range(window, cx), None);
        });
    }

    #[gpui::test]
    fn events_fire_once_per_change(cx: &mut TestAppContext) {
        let (host, field, cx) = host(cx);
        let (events, _subscription) = record(&field, cx);
        cx.simulate_input("ab");
        cx.simulate_keystrokes("left right shift-left");
        cx.simulate_keystrokes("backspace");
        assert_eq!(*events.borrow(), [TextFieldEvent::Changed; 3]);

        events.borrow_mut().clear();
        cx.simulate_keystrokes("enter");
        assert_eq!(*events.borrow(), [TextFieldEvent::Submitted]);
        // Enter is passed on after `Submitted`, so the window's own Enter
        // runs too.
        host.read_with(cx, |host, _| assert!(host.confirmed));

        events.borrow_mut().clear();
        set_text(&field, "x", cx);
        set_text(&field, "x", cx);
        assert_eq!(*events.borrow(), [TextFieldEvent::Changed]);

        events.borrow_mut().clear();
        let other = host.read_with(cx, |host, _| host.other.clone());
        cx.update(|window, cx| window.focus(&other, cx));
        cx.run_until_parked();
        assert_eq!(*events.borrow(), [TextFieldEvent::Blurred]);
    }

    #[gpui::test]
    fn set_text_is_no_undo_step(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        cx.simulate_input("a");
        set_text(&field, "query", cx);
        cx.simulate_keystrokes("cmd-z");
        assert_eq!(read(&field, cx), ("query".into(), 5..5));
    }

    // =========================================================
    // Disabled, focus, mouse, painting
    // =========================================================

    #[gpui::test]
    fn a_disabled_field_takes_no_input_and_no_tab_stop(cx: &mut TestAppContext) {
        let (host, field, cx) = host(cx);
        set_text(&field, "ab", cx);
        field.update(cx, |field, cx| field.set_disabled(true, cx));
        cx.run_until_parked();
        cx.simulate_input("x");
        cx.simulate_keystrokes("backspace cmd-a");
        assert_eq!(read(&field, cx), ("ab".into(), 2..2));
        cx.simulate_keystrokes("up");
        host.read_with(cx, |host, _| assert!(host.up));

        let other = host.read_with(cx, |host, _| host.other.clone());
        let field_focus = field.read_with(cx, |field, cx| field.focus_handle(cx));
        cx.update(|window, cx| window.focus(&other, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        assert!(!cx.update(|window, _| field_focus.is_focused(window)));

        field.update(cx, |field, cx| field.set_disabled(false, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, _| field_focus.is_focused(window)));
    }

    /// The window position of the boundary before byte `index`, from the
    /// layout the field painted.
    fn position_of(
        field: &Entity<TextField>,
        index: usize,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        field.read_with(cx, |field, _| {
            let bounds = field.last_bounds.expect("the field has painted");
            let line = field.last_layout.as_ref().expect("the field has painted");
            point(
                bounds.left() + line.x_for_index(index),
                bounds.top() + bounds.size.height / 2.,
            )
        })
    }

    #[gpui::test]
    fn the_mouse_places_extends_and_drags_the_selection(cx: &mut TestAppContext) {
        let (host, field, cx) = host(cx);
        set_text(&field, "hello world", cx);
        let other = host.read_with(cx, |host, _| host.other.clone());
        cx.update(|window, cx| window.focus(&other, cx));
        cx.run_until_parked();

        let at_2 = position_of(&field, 2, cx);
        cx.simulate_click(at_2, Modifiers::none());
        assert_eq!(read(&field, cx).1, 2..2);
        let field_focus = field.read_with(cx, |field, cx| field.focus_handle(cx));
        assert!(cx.update(|window, _| field_focus.is_focused(window)));

        let at_5 = position_of(&field, 5, cx);
        cx.simulate_click(at_5, Modifiers::shift());
        assert_eq!(read(&field, cx).1, 2..5);

        let at_0 = position_of(&field, 0, cx);
        let at_4 = position_of(&field, 4, cx);
        cx.simulate_mouse_down(at_0, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(at_4, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at_4, MouseButton::Left, Modifiers::none());
        assert_eq!(read(&field, cx).1, 0..4);

        // Double click selects the word, triple click everything.
        let at_8 = position_of(&field, 8, cx);
        let expected = [8..8, 6..11, 0..11];
        for (click_count, expected) in (1..).zip(expected) {
            cx.simulate_event(MouseDownEvent {
                position: at_8,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count,
                first_mouse: false,
            });
            cx.simulate_event(MouseUpEvent {
                position: at_8,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count,
            });
            assert_eq!(read(&field, cx).1, expected, "{click_count} clicks");
        }
    }

    #[gpui::test]
    fn the_painted_colour_follows_placeholder_disabled_and_theme(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        let palette = cx.update(|_, cx| theme::palette(cx));
        let text_color = palette.text_primary;
        field.update_in(cx, |field, window, cx| {
            field.set_placeholder("Name", cx);
            assert_eq!(
                field.display(&palette, text_color),
                ("Name".into(), palette.placeholder)
            );
            field.set_text("Ada", window, cx);
            assert_eq!(
                field.display(&palette, text_color),
                ("Ada".into(), text_color)
            );
            field.set_disabled(true, cx);
            assert_eq!(
                field.display(&palette, text_color),
                ("Ada".into(), palette.text_muted)
            );
        });
    }

    #[gpui::test]
    fn only_the_composition_is_underlined(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        let summary = |field: &TextField| -> Vec<(usize, bool)> {
            let run = TextRun {
                len: field.text().len(),
                font: gpui::font("Inter"),
                color: theme::Palette::light().text_primary,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            field
                .runs(run)
                .iter()
                .map(|run| (run.len, run.underline.is_some()))
                .collect()
        };
        field.update_in(cx, |field, window, cx| {
            field.set_text("ab", window, cx);
            assert_eq!(summary(field), [(2, false)]);
            field.replace_and_mark_text_in_range(Some(1..1), "かん", None, window, cx);
            assert_eq!(summary(field), [(1, false), (6, true), (1, false)]);
            field.replace_and_mark_text_in_range(Some(0..4), "x", None, window, cx);
            assert_eq!(summary(field), [(1, true)]);
        });
    }

    #[gpui::test]
    fn the_placeholder_shows_while_the_field_is_empty(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        field.update(cx, |field, cx| field.set_placeholder("Type to search", cx));
        cx.run_until_parked();
        let painted = |cx: &mut VisualTestContext| {
            field.read_with(cx, |field, _| {
                field.last_layout.as_ref().map(|line| line.text.to_string())
            })
        };
        assert_eq!(painted(cx), Some("Type to search".into()));
        cx.simulate_input("x");
        assert_eq!(painted(cx), Some("x".into()));
    }

    #[gpui::test]
    fn the_field_names_its_role_and_label(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        field.read_with(cx, |field, _| {
            assert_eq!(
                field.accessible(),
                Accessible::labelled(Role::TextInput, "Search").valued("")
            );
        });
    }

    #[gpui::test]
    fn the_field_exposes_what_was_typed_as_its_value(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        cx.simulate_input("torch");
        field.read_with(cx, |field, _| {
            assert_eq!(field.accessible().value.as_deref(), Some("torch"));
        });
    }

    // =========================================================
    // Text run, caret and placeholder for assistive technology
    // =========================================================

    #[test]
    fn the_text_run_holds_the_line_and_one_length_per_grapheme() {
        // "a", e + combining accent (3 bytes), a CJK character (3 bytes),
        // an emoji (4 bytes).
        let text = "ae\u{301}\u{4e2d}\u{1f44d}";
        let run = text_run(text, None);
        assert_eq!(run.role(), Role::TextRun);
        assert_eq!(run.value(), Some(text));
        assert_eq!(run.character_lengths(), &[1, 3, 3, 4]);
    }

    #[test]
    fn the_text_run_of_an_empty_field_has_no_characters() {
        let run = text_run("", None);
        assert_eq!(run.value(), Some(""));
        assert!(run.character_lengths().is_empty());
    }

    // =========================================================
    // Where the text run is on screen
    // =========================================================

    /// `text` shaped by the test window's text system, like the field
    /// shapes its display text.
    fn shaped(text: &str, cx: &mut VisualTestContext) -> ShapedLine {
        cx.update(|window, _| {
            let runs = if text.is_empty() {
                Vec::new()
            } else {
                vec![TextRun {
                    len: text.len(),
                    font: gpui::font("Inter"),
                    color: theme::Palette::light().text_primary,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }]
            };
            window.text_system().shape_line(
                SharedString::from(text.to_owned()),
                px(14.),
                &runs,
                None,
            )
        })
    }

    /// A measure of `line` in a text element at (20, 10), 100 by 16
    /// logical pixels.
    fn measure_of(line: ShapedLine, scroll_x: f32, scale: f32) -> LineMeasure {
        LineMeasure {
            line,
            bounds: Bounds::new(point(px(20.), px(10.)), size(px(100.), px(16.))),
            scroll_x: px(scroll_x),
            scale,
        }
    }

    fn geometry_of(text: &str, measure: &LineMeasure) -> RunGeometry {
        RunGeometry::measure(text, measure).expect("the line shows this text")
    }

    #[gpui::test]
    fn a_run_has_one_position_and_width_per_grapheme(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        // "a", e + combining accent, a CJK character, "x".
        let text = "ae\u{301}\u{4e2d}x";
        let measure = measure_of(shaped(text, cx), 0., 1.);
        let geometry = geometry_of(text, &measure);
        let run = text_run(text, Some(&geometry));

        let positions = run.character_positions().expect("positions are set");
        let widths = run.character_widths().expect("widths are set");
        assert_eq!(positions.len(), 4);
        assert_eq!(widths.len(), run.character_lengths().len());
        assert_eq!(positions[0], 0.);
        for index in 0..3 {
            assert!(
                positions[index] < positions[index + 1],
                "grapheme {index} starts left of grapheme {}",
                index + 1
            );
            assert!(
                (positions[index] + widths[index] - positions[index + 1]).abs() < 1e-3,
                "grapheme {index} ends where the next starts"
            );
        }
        let bounds = run.bounds().expect("bounds are set");
        let end = positions[3] + widths[3];
        assert!((end - (bounds.x1 - bounds.x0) as f32).abs() < 1e-3);
    }

    #[gpui::test]
    fn the_run_bounds_are_window_relative_physical_pixels(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        let line = shaped("torch", cx);
        let width = f32::from(line.width);
        let measure = measure_of(line, 0., 2.);
        let run = text_run("torch", Some(&geometry_of("torch", &measure)));
        let bounds = run.bounds().expect("bounds are set");
        assert_eq!((bounds.x0, bounds.y0, bounds.y1), (40., 20., 52.));
        assert!((bounds.x1 - (40. + f64::from(width) * 2.)).abs() < 1e-3);
    }

    #[gpui::test]
    fn the_positions_scale_with_the_display(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        let line = shaped("torch", cx);
        let one = geometry_of("torch", &measure_of(line.clone(), 0., 1.));
        let two = geometry_of("torch", &measure_of(line, 0., 2.));
        for (a, b) in one.positions.iter().zip(&two.positions) {
            assert!((a * 2. - b).abs() < 1e-3);
        }
        for (a, b) in one.widths.iter().zip(&two.widths) {
            assert!((a * 2. - b).abs() < 1e-3);
        }
    }

    #[gpui::test]
    fn a_scrolled_field_moves_the_run_left_and_keeps_the_positions(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        let line = shaped("torch", cx);
        let still = geometry_of("torch", &measure_of(line.clone(), 0., 2.));
        let scrolled = geometry_of("torch", &measure_of(line, 30., 2.));
        assert_eq!(still.bounds.x0 - scrolled.bounds.x0, 60.);
        assert_eq!(still.bounds.x1 - scrolled.bounds.x1, 60.);
        assert_eq!(still.positions, scrolled.positions);
    }

    #[gpui::test]
    fn an_empty_field_has_a_zero_width_box_and_no_characters(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        // The line of an empty field shows the placeholder.
        let measure = measure_of(shaped("Search", cx), 0., 1.);
        let run = text_run("", Some(&geometry_of("", &measure)));
        let bounds = run.bounds().expect("bounds are set");
        assert_eq!((bounds.x0, bounds.x1), (20., 20.));
        assert_eq!((bounds.y0, bounds.y1), (10., 26.));
        assert_eq!(run.character_positions(), Some(&[][..]));
        assert_eq!(run.character_widths(), Some(&[][..]));
    }

    #[gpui::test]
    fn a_run_with_geometry_declares_left_to_right(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        let measure = measure_of(shaped("torch", cx), 0., 1.);
        let run = text_run("torch", Some(&geometry_of("torch", &measure)));
        assert_eq!(
            run.text_direction(),
            Some(gpui::accesskit::TextDirection::LeftToRight)
        );
    }

    #[test]
    fn a_run_without_geometry_has_none_of_it() {
        let run = text_run("torch", None);
        assert_eq!(run.bounds(), None);
        assert_eq!(run.character_positions(), None);
        assert_eq!(run.character_widths(), None);
        assert!(run.word_starts().is_empty());
        assert_eq!(run.text_direction(), None);
    }

    #[gpui::test]
    fn the_run_carries_the_word_starts(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        let measure = measure_of(shaped("ab cd", cx), 0., 1.);
        let run = text_run("ab cd", Some(&geometry_of("ab cd", &measure)));
        assert_eq!(run.word_starts(), &[0, 3]);
    }

    #[test]
    fn words_start_where_the_editor_words_start() {
        assert_eq!(word_starts("hello world"), [0, 6]);
    }

    #[test]
    fn leading_spaces_and_punctuation_are_no_word_starts() {
        assert_eq!(word_starts("  hello, don't  x"), [2, 9, 16]);
    }

    #[test]
    fn word_starts_count_graphemes_not_bytes_or_scalars() {
        // e + combining accent is one grapheme, three bytes, two scalars.
        assert_eq!(word_starts("e\u{301} yz"), [0, 2]);
        assert_eq!(word_starts("\u{1f44d} yz"), [2]);
    }

    #[test]
    fn text_without_words_has_no_word_starts() {
        assert_eq!(word_starts(""), Vec::<u8>::new());
        assert_eq!(word_starts("  ..  "), Vec::<u8>::new());
    }

    #[test]
    fn a_line_of_255_graphemes_keeps_its_word_starts() {
        let text = format!("ab {}", "c".repeat(252));
        assert_eq!(text.graphemes(true).count(), 255);
        assert_eq!(word_starts(&text), [0, 3]);
    }

    #[test]
    fn a_line_of_256_graphemes_has_no_word_starts() {
        // The end caret of this run has index 256, which wraps to 0 as a u8.
        let text = format!("ab {}", "c".repeat(253));
        assert_eq!(text.graphemes(true).count(), 256);
        assert_eq!(word_starts(&text), Vec::<u8>::new());
    }

    #[gpui::test]
    fn a_line_of_other_text_gives_no_geometry(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        let measure = measure_of(shaped("torch", cx), 0., 1.);
        assert!(RunGeometry::measure("torches", &measure).is_none());
    }

    #[gpui::test]
    fn a_stale_measure_leaves_the_characters_but_no_geometry(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        let measure = measure_of(shaped("torch", cx), 0., 1.);
        let run = run_node("torches", Some(&measure));
        assert_eq!(run.value(), Some("torches"));
        assert_eq!(run.character_lengths().len(), 7);
        assert_eq!(run.bounds(), None);
        assert_eq!(run.character_positions(), None);
    }

    #[gpui::test]
    fn a_measure_for_the_text_gives_the_run_its_geometry(cx: &mut TestAppContext) {
        let (_, _, cx) = host(cx);
        let measure = measure_of(shaped("torch", cx), 0., 1.);
        let run = run_node("torch", Some(&measure));
        assert_eq!(run.character_positions().map(<[f32]>::len), Some(5));
        assert!(run.bounds().is_some());
        assert!(run_node("torch", None).bounds().is_none());
    }

    #[test]
    fn the_line_is_measured_only_for_a_connected_reader_and_never_masked() {
        assert!(should_measure(true, false));
        assert!(!should_measure(false, false));
        assert!(!should_measure(true, true));
        assert!(!should_measure(false, true));
    }

    #[test]
    fn a_caret_is_a_collapsed_selection_counted_in_graphemes() {
        let run = gpui::accesskit::NodeId(7);
        // Byte 4 follows "ae\u{301}", which is two graphemes.
        let selection = text_selection(run, "ae\u{301}xy", 4..4, false);
        assert_eq!(selection.anchor.node, run);
        assert_eq!(selection.focus.node, run);
        assert_eq!(selection.anchor.character_index, 2);
        assert_eq!(selection.focus.character_index, 2);
    }

    #[test]
    fn the_caret_at_the_end_sits_after_the_last_character() {
        let run = gpui::accesskit::NodeId(7);
        let selection = text_selection(run, "torch", 5..5, false);
        assert_eq!(selection.focus.character_index, 5);
        let empty = text_selection(run, "", 0..0, false);
        assert_eq!(empty.focus.character_index, 0);
    }

    #[test]
    fn a_selection_anchors_at_its_start_and_focuses_at_its_end() {
        let run = gpui::accesskit::NodeId(7);
        let selection = text_selection(run, "torch", 1..4, false);
        assert_eq!(selection.anchor.character_index, 1);
        assert_eq!(selection.focus.character_index, 4);
    }

    #[test]
    fn a_reversed_selection_anchors_at_its_end() {
        let run = gpui::accesskit::NodeId(7);
        let selection = text_selection(run, "torch", 1..4, true);
        assert_eq!(selection.anchor.character_index, 4);
        assert_eq!(selection.focus.character_index, 1);
    }

    #[gpui::test]
    fn the_field_exposes_its_placeholder(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        field.update(cx, |field, cx| field.set_placeholder("Type to search", cx));
        field.read_with(cx, |field, _| {
            assert_eq!(
                field.accessible().placeholder.as_deref(),
                Some("Type to search")
            );
        });
    }

    #[gpui::test]
    fn a_disabled_field_is_exposed_as_disabled(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        field.read_with(cx, |field, _| assert!(!field.accessible().disabled));
        field.update(cx, |field, cx| field.set_disabled(true, cx));
        field.read_with(cx, |field, _| assert!(field.accessible().disabled));
        let (_, secret, cx) = masked(cx);
        secret.update(cx, |field, cx| field.set_disabled(true, cx));
        secret.read_with(cx, |field, _| assert!(field.accessible().disabled));
    }

    #[gpui::test]
    fn a_field_without_a_placeholder_exposes_none(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        field.read_with(cx, |field, _| {
            assert_eq!(field.accessible().placeholder, None);
        });
    }

    #[gpui::test]
    fn a_masked_field_exposes_no_placeholder(cx: &mut TestAppContext) {
        let (_, field, cx) = masked(cx);
        field.update(cx, |field, cx| field.set_placeholder("Password", cx));
        field.read_with(cx, |field, _| {
            assert_eq!(field.accessible().placeholder, None);
        });
    }

    // =========================================================
    // Active option for assistive technology
    // =========================================================

    fn safari() -> ActiveOption {
        ActiveOption {
            key: "apps/safari".into(),
            label: "Safari, Web browser".into(),
            position: 1,
            size: 12,
        }
    }

    #[test]
    fn the_option_node_is_a_selected_option_with_its_place_in_the_list() {
        let node = option_node(&safari());
        assert_eq!(node.role(), Role::ListBoxOption);
        assert_eq!(node.label(), Some("Safari, Web browser"));
        assert_eq!(node.is_selected(), Some(true));
        assert_eq!(node.position_in_set(), Some(1));
        assert_eq!(node.size_of_set(), Some(12));
    }

    #[gpui::test]
    fn the_field_exposes_the_option_its_owner_moved_to(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        field.update(cx, |field, cx| field.set_active_option(Some(safari()), cx));
        field.read_with(cx, |field, _| {
            assert_eq!(field.exposed_active_option(), Some(&safari()));
        });
        field.update(cx, |field, cx| field.set_active_option(None, cx));
        field.read_with(cx, |field, _| {
            assert_eq!(field.exposed_active_option(), None);
        });
    }

    #[gpui::test]
    fn a_masked_field_exposes_no_option(cx: &mut TestAppContext) {
        let (_, field, cx) = masked(cx);
        field.update(cx, |field, cx| field.set_active_option(Some(safari()), cx));
        field.read_with(cx, |field, _| {
            assert_eq!(field.exposed_active_option(), None);
        });
    }

    #[gpui::test]
    fn setting_the_same_option_again_does_not_redraw(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        field.update(cx, |field, cx| field.set_active_option(Some(safari()), cx));
        let redraws = Rc::new(RefCell::new(0));
        let counter = redraws.clone();
        let _subscription =
            cx.update(|_, cx| cx.observe(&field, move |_, _| *counter.borrow_mut() += 1));
        field.update(cx, |field, cx| field.set_active_option(Some(safari()), cx));
        assert_eq!(*redraws.borrow(), 0);
        let mut mail = safari();
        mail.key = "apps/mail".into();
        field.update(cx, |field, cx| field.set_active_option(Some(mail), cx));
        assert_eq!(*redraws.borrow(), 1);
    }

    // =========================================================
    // Enter, masking
    // =========================================================

    /// A window with nothing bound but the field's own keys.
    struct Bare {
        field: Entity<TextField>,
    }

    impl Render for Bare {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child(self.field.clone())
        }
    }

    fn bare(cx: &mut TestAppContext) -> (Entity<TextField>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(bindings()));
        let (bare, cx) = cx.add_window_view(|window, cx| {
            let field = cx.new(|cx| TextField::new("bare", "Name", window, cx));
            window.focus(&field.focus_handle(cx), cx);
            Bare { field }
        });
        let field = bare.read_with(cx, |bare, _| bare.field.clone());
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (field, cx)
    }

    #[gpui::test]
    fn enter_in_a_window_without_handlers_leaves_the_text_alone(cx: &mut TestAppContext) {
        let (field, cx) = bare(cx);
        cx.simulate_input("ab");
        cx.simulate_keystrokes("enter");
        assert_eq!(read(&field, cx), ("ab".into(), 2..2));
        cx.simulate_keystrokes("left enter");
        assert_eq!(read(&field, cx), ("ab".into(), 1..1));
    }

    #[gpui::test]
    fn a_platform_newline_is_no_text(cx: &mut TestAppContext) {
        let (field, cx) = bare(cx);
        field.update_in(cx, |field, window, cx| {
            field.replace_text_in_range(None, "a", window, cx);
            field.replace_text_in_range(None, "\n", window, cx);
            field.replace_text_in_range(None, "\r", window, cx);
        });
        assert_eq!(read(&field, cx).0, "a");
    }

    /// The launcher focuses its search field while it builds the window,
    /// before the field's focus subscription can see a focus change.
    #[gpui::test]
    fn a_field_focused_while_its_window_is_built_shows_its_caret_at_once(cx: &mut TestAppContext) {
        let (bare, cx) = cx.add_window_view(|window, cx| {
            let field = cx.new(|cx| TextField::new("bare", "Name", window, cx));
            window.focus(&field.focus_handle(cx), cx);
            Bare { field }
        });
        let field = bare.read_with(cx, |bare, _| bare.field.clone());
        cx.run_until_parked();
        assert!(
            field.read_with(cx, |field, _| field.cursor_visible),
            "the focused field's caret is hidden after the first frame"
        );
    }

    /// Focus given later, once the window is active, still reaches the
    /// focus subscription: the blink must not start twice or stop.
    #[gpui::test]
    fn a_blurred_field_hides_its_caret_and_a_refocus_shows_it(cx: &mut TestAppContext) {
        let (field, cx) = bare(cx);
        assert!(field.read_with(cx, |field, _| field.cursor_visible));
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        assert!(!field.read_with(cx, |field, _| field.cursor_visible));
        field.update_in(cx, |field, window, cx| {
            window.focus(&field.focus_handle, cx)
        });
        cx.run_until_parked();
        assert!(field.read_with(cx, |field, _| field.cursor_visible));
    }

    const BULLET: &str = "\u{2022}";

    fn masked(
        cx: &mut TestAppContext,
    ) -> (Entity<Host>, Entity<TextField>, &mut VisualTestContext) {
        let (host, field, cx) = host(cx);
        field.update(cx, |field, cx| field.set_masked(true, cx));
        cx.run_until_parked();
        (host, field, cx)
    }

    fn painted(field: &Entity<TextField>, cx: &mut VisualTestContext) -> Option<String> {
        field.read_with(cx, |field, _| {
            field.last_layout.as_ref().map(|line| line.text.to_string())
        })
    }

    #[gpui::test]
    fn the_owner_can_select_the_whole_text(cx: &mut TestAppContext) {
        let (_, field, cx) = host(cx);
        cx.simulate_input("calculator");
        field.update_in(cx, |field, window, cx| {
            field.state.move_to(3);
            field.select_all(window, cx);
        });

        assert_eq!(read(&field, cx), ("calculator".to_string(), 0..10));
        assert!(field.read_with(cx, |field, _| field.state().has_selection()));
    }

    #[gpui::test]
    fn a_masked_field_paints_one_bullet_per_grapheme(cx: &mut TestAppContext) {
        let (_, field, cx) = masked(cx);
        cx.simulate_input("ae\u{301}x");
        assert_eq!(read(&field, cx).0, "ae\u{301}x", "the text stays real");
        assert_eq!(painted(&field, cx), Some(BULLET.repeat(3)));

        field.update(cx, |field, cx| field.set_masked(false, cx));
        cx.run_until_parked();
        assert_eq!(painted(&field, cx), Some("ae\u{301}x".into()));
    }

    #[gpui::test]
    fn a_masked_field_neither_copies_nor_cuts(cx: &mut TestAppContext) {
        let (host, field, cx) = masked(cx);
        cx.simulate_input("hunter2");
        cx.simulate_keystrokes("cmd-a cmd-c");
        assert_eq!(cx.read_from_clipboard(), None);
        host.read_with(cx, |host, _| {
            assert!(host.copied, "Cmd+C reaches the window")
        });
        cx.simulate_keystrokes("cmd-x");
        assert_eq!(cx.read_from_clipboard(), None);
        assert_eq!(read(&field, cx), ("hunter2".into(), 0..7));

        field.update(cx, |field, cx| field.set_masked(false, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-c");
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("hunter2".into())
        );
    }

    #[gpui::test]
    fn a_masked_field_does_not_expose_its_text_to_assistive_technology(cx: &mut TestAppContext) {
        let (_, field, cx) = masked(cx);
        cx.simulate_input("hunter2");
        field.read_with(cx, |field, _| {
            assert_eq!(
                field.accessible(),
                Accessible::labelled(Role::PasswordInput, "Search")
            );
        });
    }

    #[gpui::test]
    fn masked_positions_map_between_bullets_and_text(cx: &mut TestAppContext) {
        let (_, field, cx) = masked(cx);
        // "a", "e" with an accent (one grapheme, 3 bytes), "\u{4e2d}" (3 bytes).
        cx.simulate_input("ae\u{301}\u{4e2d}");
        field.update_in(cx, |field, window, cx| {
            // Every grapheme boundary of the text and its bullet position.
            for (text_at, shown_at) in [(0, 0), (1, 3), (4, 6), (7, 9)] {
                assert_eq!(field.shown_offset(text_at), shown_at);
                assert_eq!(field.text_offset(shown_at), text_at);
            }
            // The platform counts UTF-16 units of the text: 1..3 covers the
            // accented grapheme, bytes 1..4.
            field.set_selected_text_range(1..3, window, cx);
        });
        assert_eq!(read(&field, cx).1, 1..4);

        // The candidate window sits at the bullets, which are narrower or
        // wider than the glyphs they hide.
        let (left, right) = field.update_in(cx, |field, window, cx| {
            let bounds = field.last_bounds.expect("the field has painted");
            let line = field.last_layout.clone().expect("the field has painted");
            let mut at = |range| {
                field
                    .bounds_for_range(range, bounds, window, cx)
                    .expect("the layout shows the current text")
            };
            let first = at(0..1);
            assert_eq!(first.right() - bounds.left(), line.x_for_index(3));
            (first, at(1..3))
        });
        assert_eq!(left.right(), right.left());

        // A click on the second bullet lands after the second grapheme.
        let second = field.read_with(cx, |field, _| {
            let bounds = field.last_bounds.expect("the field has painted");
            let line = field.last_layout.as_ref().expect("the field has painted");
            point(
                bounds.left() + line.x_for_index(6),
                bounds.top() + bounds.size.height / 2.,
            )
        });
        cx.simulate_click(second, Modifiers::none());
        assert_eq!(read(&field, cx).1, 4..4);
    }

    #[gpui::test]
    fn a_masked_field_treats_its_whole_text_as_one_word(cx: &mut TestAppContext) {
        let (_, field, cx) = masked(cx);
        let mut failures = Vec::new();
        for (keys, text, selection) in [
            ("alt-left", "foo bar-baz", 0..0),
            ("cmd-left alt-right", "foo bar-baz", 11..11),
            ("shift-alt-left", "foo bar-baz", 0..11),
            ("cmd-left shift-alt-right", "foo bar-baz", 0..11),
            ("alt-backspace", "", 0..0),
            ("cmd-left alt-delete", "", 0..0),
            ("ctrl-w", "", 0..0),
            ("left left alt-backspace", "az", 0..0),
        ] {
            set_text(&field, "foo bar-baz", cx);
            cx.simulate_keystrokes(keys);
            let actual = read(&field, cx);
            if actual != (text.to_string(), selection.clone()) {
                failures.push(format!(
                    "{keys:?}: expected ({text:?}, {selection:?}), got {actual:?}"
                ));
            }
        }
        // A double click is a select-all, wherever it lands.
        set_text(&field, "foo bar-baz", cx);
        let at = position_of(&field, 5, cx);
        cx.simulate_event(MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: 2,
        });
        let selection = read(&field, cx).1;
        if selection != (0..11) {
            failures.push(format!("double click selected {selection:?}"));
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[gpui::test]
    fn dropping_the_field_releases_it(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Blank);
        let field = cx.update(|window, cx| cx.new(|cx| TextField::new("f", "Name", window, cx)));
        let weak = field.downgrade();
        drop(field);
        cx.run_until_parked();
        assert!(weak.upgrade().is_none());
    }
}
