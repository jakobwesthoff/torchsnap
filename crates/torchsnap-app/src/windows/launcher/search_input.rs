// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's single-line search field, built on `EntityInputHandler`.
//!
//! Adapted from GPUI's `crates/gpui/examples/input.rs` (Apache-2.0) by way
//! of the GPUI manual's `examples/18_search_input.rs`. Changes: colours from
//! the launcher palette, the readline keys the React launcher adds
//! (`src/hooks/useEmacsBindings.ts`), and Cmd+Backspace yielding to an
//! entry's delete slot.
//!
//! The input owns text, selection, IME marked text, cursor blinking,
//! horizontal scrolling, mouse selection and clipboard. Up, Down, Enter,
//! Escape, Tab and the slot keys are the launcher's, bound in its own key
//! context.

use std::ops::Range;
use std::time::Duration;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId,
    InspectorElementId, KeyBinding, KeyContext, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ShapedLine, SharedString, Style, Subscription,
    Task, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*,
    px, relative, size,
};

use torchsnap_ui::theme;

// =========================================================
// Actions and key bindings
// =========================================================

actions!(
    search_input,
    [
        Backspace,
        Delete,
        DeleteToStart,
        DeleteToEnd,
        DeleteWordBackward,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy,
    ]
);

/// Key context name the input sets on its root element.
const INPUT_CONTEXT: &str = "SearchInput";

/// Context key the input adds while text is selected, so Cmd+C copies text
/// only then and otherwise reaches the launcher's copy slot.
const HAS_SELECTION: &str = "has_selection";

/// Binds the input's keys. Call once at startup.
pub fn bind_keys(cx: &mut App) {
    let ctx = Some(INPUT_CONTEXT);
    let selected = Some("SearchInput && has_selection");
    // `!slot_delete` holds only while no context on the focus path carries
    // the key, so an entry with a delete slot takes Cmd+Backspace.
    let no_delete_slot = Some("SearchInput && !slot_delete");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("shift-backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("cmd-backspace", DeleteToStart, no_delete_slot),
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("cmd-a", SelectAll, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("cmd-left", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("cmd-right", End, ctx),
        KeyBinding::new("cmd-v", Paste, ctx),
        KeyBinding::new("cmd-c", Copy, selected),
        KeyBinding::new("cmd-x", Cut, selected),
        // Readline keys. Ctrl and Cmd are separate keys on macOS, so these
        // never collide with the Cmd bindings above.
        KeyBinding::new("ctrl-a", Home, ctx),
        KeyBinding::new("ctrl-e", End, ctx),
        KeyBinding::new("ctrl-u", DeleteToStart, ctx),
        KeyBinding::new("ctrl-k", DeleteToEnd, ctx),
        KeyBinding::new("ctrl-w", DeleteWordBackward, ctx),
    ]);
}

// =========================================================
// The input entity
// =========================================================

/// Emitted after every change of the text, including each step of an IME
/// composition.
pub enum SearchInputEvent {
    Changed,
}

const CURSOR_WIDTH: Pixels = px(1.5);
const BLINK_INTERVAL: Duration = Duration::from_millis(500);

pub struct SearchInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    /// Byte offsets into `content`, always on char boundaries.
    selected_range: Range<usize>,
    /// True when the cursor end of the selection is `selected_range.start`.
    selection_reversed: bool,
    /// Byte range of the open IME composition, if any.
    marked_range: Option<Range<usize>>,
    /// Layout of the last paint. Mouse hit testing and IME geometry read it.
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// How far the text is shifted left so the cursor stays visible.
    scroll_x: Pixels,
    is_selecting: bool,
    cursor_visible: bool,
    blink_task: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SearchInputEvent> for SearchInput {}

impl Focusable for SearchInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SearchInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        // The blink timer only runs while the input has focus, so a hidden
        // launcher costs no wakeups.
        let focus_subscription = cx.on_focus(&focus_handle, window, |this, _, cx| {
            this.reset_blink(cx);
        });
        let blur_subscription = cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.cursor_visible = false;
            this.blink_task = Task::ready(());
            cx.notify();
        });

        Self {
            focus_handle,
            content: SharedString::default(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll_x: px(0.),
            is_selecting: false,
            cursor_visible: false,
            blink_task: Task::ready(()),
            _subscriptions: vec![focus_subscription, blur_subscription],
        }
    }

    pub fn text(&self) -> &SharedString {
        &self.content
    }

    /// Replaces the whole text and puts the cursor at the end.
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = single_line(text);
        self.content = text.clone().into();
        self.selected_range = text.len()..text.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.content_changed(window, cx);
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_text("", window, cx);
    }

    /// Called after every edit. Tells the platform's text services about the
    /// new content, restarts the blink and notifies observers.
    fn content_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus_handle);
        self.reset_blink(cx);
        cx.emit(SearchInputEvent::Changed);
        cx.notify();
    }

    fn reset_blink(&mut self, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.blink_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK_INTERVAL).await;
                // The update fails once the entity is gone, which ends the loop.
                if this
                    .update(cx, |input, cx| {
                        input.cursor_visible = !input.cursor_visible;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
    }

    // ---- actions ----

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx);
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let previous = self.previous_boundary(self.cursor_offset());
            if previous == self.cursor_offset() {
                return;
            }
            self.select_to(previous, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if next == self.cursor_offset() {
                return;
            }
            self.select_to(next, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_to_start(&mut self, _: &DeleteToStart, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_range(0..self.cursor_offset(), window, cx);
    }

    fn delete_to_end(&mut self, _: &DeleteToEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_range(self.cursor_offset()..self.content.len(), window, cx);
    }

    fn delete_word_backward(
        &mut self,
        _: &DeleteWordBackward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor = self.cursor_offset();
        let kept = word_backward_start(&self.content[..cursor]);
        self.delete_range(kept..cursor, window, cx);
    }

    fn delete_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if range.is_empty() {
            return;
        }
        self.selected_range = range;
        self.selection_reversed = false;
        self.replace_text_in_range(None, "", window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    // ---- mouse ----

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        if event.click_count >= 2 {
            self.select_all(&SelectAll, window, cx);
            return;
        }
        self.is_selecting = true;
        let index = self.index_for_mouse_position(event.position);
        if event.modifiers.shift {
            self.select_to(index, window, cx);
        } else {
            self.move_to(index, window, cx);
        }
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
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if self.content.is_empty() {
            return 0;
        }
        line.closest_index_for_x(position.x - bounds.left() + self.scroll_x)
    }

    // ---- selection helpers ----

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.reset_blink(cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    // Steps by `char`, not by grapheme cluster. Backspace over an emoji with a
    // variation selector or a base letter plus combining mark takes two steps.
    fn previous_boundary(&self, offset: usize) -> usize {
        self.content[..offset]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content[offset..]
            .chars()
            .next()
            .map_or(self.content.len(), |ch| offset + ch.len_utf8())
    }

    // ---- UTF-16 conversion: the platform speaks UTF-16, the text is UTF-8 ----

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }
}

/// A search field has one line. Newlines, tabs and other control characters
/// arrive through paste and through the platform's text services, so they
/// are turned into spaces.
fn single_line(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

/// Where Ctrl+W's deletion starts in `before` (the text left of the
/// cursor): trailing whitespace goes together with the word in front of it,
/// and whitespace alone goes entirely.
fn word_backward_start(before: &str) -> usize {
    let word_end = before.trim_end().len();
    before[..word_end]
        .char_indices()
        .rev()
        .find(|(_, ch)| ch.is_whitespace())
        .map_or(0, |(index, ch)| index + ch.len_utf8())
}

// =========================================================
// Platform text services (IME, dictation, accent menu)
// =========================================================

impl EntityInputHandler for SearchInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        adjusted_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    // Final text. Replaces, in order of preference, the range the platform
    // names, the open composition, or the selection.
    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new_text = single_line(new_text);
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        self.content = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        )
        .into();
        let cursor = range.start + new_text.len();
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        self.marked_range = None;
        self.content_changed(window, cx);
    }

    // Composition text, shown underlined until the IME commits or cancels it.
    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new_text = single_line(new_text);
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        self.content = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        )
        .into();
        self.marked_range =
            (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());

        // The IME's selection is relative to the inserted text, in UTF-16 units.
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_len_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_len_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_len_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        self.content_changed(window, cx);
    }

    // Where the platform puts the candidate window. Window coordinates.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.last_layout.as_ref()?;
        // The layout belongs to the previous paint. Until the next paint
        // catches up it would place the window at stale offsets.
        if layout.text != self.content {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        Some(Bounds::from_corners(
            point(
                element_bounds.left() - self.scroll_x + layout.x_for_index(range.start),
                element_bounds.top(),
            ),
            point(
                element_bounds.left() - self.scroll_x + layout.x_for_index(range.end),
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
        let layout = self.last_layout.as_ref()?;
        if layout.text != self.content {
            return None;
        }
        let local = self.last_bounds?.localize(&point)?;
        let utf8_index = layout.closest_index_for_x(local.x + self.scroll_x);
        Some(self.offset_to_utf16(utf8_index))
    }
}

// =========================================================
// The text element: shaping, selection, cursor, input registration
// =========================================================

struct TextElement {
    input: Entity<SearchInput>,
}

struct Prepaint {
    line: ShapedLine,
    selection: Option<gpui::PaintQuad>,
    cursor: Option<gpui::PaintQuad>,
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
        let input = self.input.read(cx);
        let style = window.text_style();
        let is_placeholder = input.content.is_empty();

        let (display_text, color) = if is_placeholder {
            (input.placeholder.clone(), palette.placeholder)
        } else {
            (input.content.clone(), style.color)
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // Split into runs around the composition so only it is underlined.
        let runs: Vec<TextRun> = match input.marked_range.as_ref().filter(|_| !is_placeholder) {
            Some(marked) => vec![
                TextRun {
                    len: marked.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: display_text.len() - marked.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect(),
            None => vec![run],
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        // Keep the cursor inside the visible width. The placeholder never scrolls.
        let cursor_x = line.x_for_index(if is_placeholder {
            0
        } else {
            input.cursor_offset()
        });
        let visible = bounds.size.width - CURSOR_WIDTH;
        let mut scroll_x = if is_placeholder {
            px(0.)
        } else {
            input.scroll_x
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

        let selection = (!is_placeholder && !input.selected_range.is_empty()).then(|| {
            fill(
                Bounds::from_corners(
                    point(
                        bounds.left() - scroll_x + line.x_for_index(input.selected_range.start),
                        bounds.top(),
                    ),
                    point(
                        bounds.left() - scroll_x + line.x_for_index(input.selected_range.end),
                        bounds.bottom(),
                    ),
                ),
                palette.text_selection,
            )
        });
        let show_cursor = input.cursor_visible
            && input.focus_handle.is_focused(window)
            && (is_placeholder || input.selected_range.is_empty());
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
        // Registers this input as the window's text receiver for the next
        // frame. Without it IME and typed characters never reach the entity.
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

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

        // Hit testing and IME geometry use what was painted.
        let scroll_x = prepaint.scroll_x;
        self.input.update(cx, |input, _| {
            input.last_layout = Some(line);
            input.last_bounds = Some(bounds);
            input.scroll_x = scroll_x;
        });
    }
}

impl Render for SearchInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut context = KeyContext::default();
        context.add(INPUT_CONTEXT);
        if !self.selected_range.is_empty() {
            context.add(HAS_SELECTION);
        }

        div()
            .key_context(context)
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_to_start))
            .on_action(cx.listener(Self::delete_to_end))
            .on_action(cx.listener(Self::delete_word_backward))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .child(TextElement { input: cx.entity() })
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    actions!(search_input_test, [CopyResult]);

    /// A parent in a `Launcher` context, the way the launcher embeds the
    /// input. `delete_slot` adds the context key a delete slot sets.
    struct Host {
        input: Entity<SearchInput>,
        copied_result: bool,
        delete_slot: bool,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut context = KeyContext::default();
            context.add("Launcher");
            if self.delete_slot {
                context.add("slot_delete");
            }
            div()
                .key_context(context)
                .on_action(cx.listener(|this, _: &CopyResult, _, _| this.copied_result = true))
                .child(self.input.clone())
        }
    }

    fn host(cx: &mut TestAppContext) -> (Entity<Host>, &mut VisualTestContext) {
        cx.update(|cx| {
            bind_keys(cx);
            cx.bind_keys([KeyBinding::new("cmd-c", CopyResult, Some("Launcher"))]);
        });
        cx.add_window_view(|window, cx| {
            let input = cx.new(|cx| SearchInput::new("Type to search", window, cx));
            window.focus(&input.focus_handle(cx), cx);
            Host {
                input,
                copied_result: false,
                delete_slot: false,
            }
        })
    }

    fn text(host: &Entity<Host>, cx: &mut VisualTestContext) -> String {
        host.read_with(cx, |host, cx| host.input.read(cx).text().to_string())
    }

    #[gpui::test]
    fn typing_inserts_text(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        cx.simulate_input("ter");
        assert_eq!(text(&host, cx), "ter");
    }

    #[gpui::test]
    fn editing_keys_work_inside_the_input(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        cx.simulate_input("abc");
        cx.simulate_keystrokes("left backspace");
        assert_eq!(text(&host, cx), "ac");
        cx.simulate_keystrokes("cmd-backspace");
        assert_eq!(text(&host, cx), "c");
        cx.simulate_keystrokes("cmd-a backspace");
        assert_eq!(text(&host, cx), "");
        // Backspace on an empty field is a no-op, not a crash.
        cx.simulate_keystrokes("backspace delete");
        assert_eq!(text(&host, cx), "");
    }

    #[gpui::test]
    fn cmd_backspace_yields_to_a_delete_slot(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        cx.simulate_input("abc");
        host.update(cx, |host, cx| {
            host.delete_slot = true;
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-backspace");
        assert_eq!(text(&host, cx), "abc");
    }

    #[gpui::test]
    fn cmd_c_copies_a_selection_and_falls_through_without_one(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        cx.simulate_input("ma");
        cx.simulate_keystrokes("cmd-c");
        host.read_with(cx, |host, _| assert!(host.copied_result));

        cx.simulate_keystrokes("cmd-a cmd-c");
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("ma".into())
        );
    }

    #[gpui::test]
    fn cut_and_paste_round_trip(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        cx.simulate_input("abc");
        cx.simulate_keystrokes("cmd-a cmd-x");
        assert_eq!(text(&host, cx), "");
        cx.simulate_keystrokes("cmd-v cmd-v");
        assert_eq!(text(&host, cx), "abcabc");
    }

    #[gpui::test]
    fn paste_flattens_newlines(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        cx.write_to_clipboard(ClipboardItem::new_string("a\nb\tc".into()));
        cx.simulate_keystrokes("cmd-v");
        assert_eq!(text(&host, cx), "a b c");
    }

    #[gpui::test]
    fn readline_keys_move_and_delete(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        cx.simulate_input("foo bar baz");
        cx.simulate_keystrokes("ctrl-w");
        assert_eq!(text(&host, cx), "foo bar ");
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_input(">");
        assert_eq!(text(&host, cx), ">foo bar ");
        cx.simulate_keystrokes("right right ctrl-k");
        assert_eq!(text(&host, cx), ">fo");
        cx.simulate_keystrokes("left ctrl-u");
        assert_eq!(text(&host, cx), "o");
        cx.simulate_keystrokes("ctrl-e");
        cx.simulate_input("k");
        assert_eq!(text(&host, cx), "ok");
    }

    #[test]
    fn word_backward_eats_trailing_space_then_the_word() {
        let cut = |before: &str| before[..word_backward_start(before)].to_string();
        assert_eq!(cut(" foo bar  baz  "), " foo bar  ");
        assert_eq!(cut(" foo bar  "), " foo ");
        assert_eq!(cut(" foo "), " ");
        assert_eq!(cut(" "), "");
        assert_eq!(cut(""), "");
        assert_eq!(cut("grüße welt"), "grüße ");
    }

    #[gpui::test]
    fn changed_event_fires_per_edit(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        let input = host.read_with(cx, |host, _| host.input.clone());
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let _subscription = cx.update({
            let count = count.clone();
            move |_, cx| {
                cx.subscribe(&input, move |_, _: &SearchInputEvent, _| {
                    count.set(count.get() + 1);
                })
            }
        });
        cx.simulate_input("ab");
        cx.simulate_keystrokes("backspace");
        assert_eq!(count.get(), 3);
    }

    #[gpui::test]
    fn ime_composition_is_marked_then_replaced(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        let input = host.read_with(cx, |host, _| host.input.clone());
        input.update_in(cx, |input, window, cx| {
            input.replace_and_mark_text_in_range(None, "かん", Some(1..1), window, cx);
            assert_eq!(input.content, "かん");
            assert_eq!(input.marked_range, Some(0..6));
            assert_eq!(input.selected_range, 3..3);

            input.replace_text_in_range(None, "漢", window, cx);
            assert_eq!(input.content, "漢");
            assert_eq!(input.marked_range, None);
            assert_eq!(input.selected_range, 3..3);
        });
    }

    #[gpui::test]
    fn utf16_ranges_survive_astral_characters(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        let input = host.read_with(cx, |host, _| host.input.clone());
        input.update_in(cx, |input, window, cx| {
            input.set_text("a🙂b", window, cx);
            assert_eq!(input.text_length_utf16(window, cx), Some(4));
            assert_eq!(input.range_to_utf16(&(1..5)), 1..3);
            assert_eq!(input.range_from_utf16(&(1..3)), 1..5);
            input.set_selected_text_range(1..3, window, cx);
            assert_eq!(input.selected_range, 1..5);
        });
    }
}
