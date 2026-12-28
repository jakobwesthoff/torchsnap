// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Text, selection, marked range, movement, deletion, undo and UTF-16
//! conversion, without GPUI.
//!
//! Offsets are byte offsets into the UTF-8 text and always lie on a char
//! boundary. Moves and deletions step by grapheme cluster, so a flag, a
//! ZWJ emoji sequence or a letter with a combining mark is one step. The
//! platform's text services count in UTF-16 units; the `*_utf16`
//! methods convert.
//!
//! The text is one line: control characters in anything inserted become
//! spaces.

use std::collections::VecDeque;
use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// Undo steps kept. The oldest step is dropped beyond this.
const MAX_UNDO_STEPS: usize = 100;

/// What an edit did, for grouping edits into undo steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
    /// Characters typed at the cursor.
    Typing,
    /// Backspace or Delete of a single cluster.
    Deleting,
    /// Anything else: paste, word and line deletion, a composition.
    Other,
}

#[derive(Debug, Clone)]
struct Snapshot {
    text: String,
    selection: Range<usize>,
    reversed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct EditorState {
    text: String,
    selection: Range<usize>,
    /// True when the cursor is `selection.start` and the anchor its end.
    reversed: bool,
    /// The open IME composition, shown underlined.
    marked: Option<Range<usize>>,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    /// The kind of the last edit while the next edit of the same kind
    /// still joins its undo step. A move or a selection change closes it.
    open_group: Option<EditKind>,
    /// A secret: the whole text counts as one word, since its word
    /// boundaries would show where its spaces are.
    masked: bool,
}

impl EditorState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_masked(&mut self, masked: bool) {
        self.masked = masked;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn selection(&self) -> Range<usize> {
        self.selection.clone()
    }

    pub fn is_reversed(&self) -> bool {
        self.reversed
    }

    /// The end of the selection that moves, where the caret is drawn.
    pub fn cursor(&self) -> usize {
        if self.reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    fn anchor(&self) -> usize {
        if self.reversed {
            self.selection.end
        } else {
            self.selection.start
        }
    }

    pub fn has_selection(&self) -> bool {
        !self.selection.is_empty()
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection.clone()]
    }

    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    /// Replaces the whole text, puts the cursor at the end and forgets the
    /// undo history, since a text set by the owner is a new starting
    /// point rather than an edit.
    pub fn set_text(&mut self, text: &str) {
        self.text = single_line(text);
        let end = self.text.len();
        self.selection = end..end;
        self.reversed = false;
        self.marked = None;
        self.undo.clear();
        self.redo.clear();
        self.open_group = None;
    }

    // =========================================================
    // Movement and selection
    // =========================================================

    pub fn move_to(&mut self, offset: usize) {
        let offset = self.char_boundary(offset);
        self.selection = offset..offset;
        self.reversed = false;
        self.open_group = None;
    }

    /// Moves the cursor to `offset` and keeps the anchor where it is.
    pub fn select_to(&mut self, offset: usize) {
        let offset = self.char_boundary(offset);
        let anchor = self.anchor();
        self.reversed = offset < anchor;
        self.selection = anchor.min(offset)..anchor.max(offset);
        self.open_group = None;
    }

    /// Sets the selection the platform's text services ask for.
    pub fn set_selection(&mut self, range: Range<usize>, reversed: bool) {
        let start = self.char_boundary(range.start);
        let end = self.char_boundary(range.end).max(start);
        self.selection = start..end;
        self.reversed = reversed && start != end;
        self.open_group = None;
    }

    /// Left collapses a selection to its start, otherwise steps one
    /// cluster.
    pub fn move_left(&mut self) {
        let target = if self.has_selection() {
            self.selection.start
        } else {
            self.previous_cluster(self.cursor())
        };
        self.move_to(target);
    }

    pub fn move_right(&mut self) {
        let target = if self.has_selection() {
            self.selection.end
        } else {
            self.next_cluster(self.cursor())
        };
        self.move_to(target);
    }

    /// Option+Left: to the start of the word at or before the cursor, from
    /// the selection's start if there is a selection.
    pub fn move_word_left(&mut self) {
        let from = if self.has_selection() {
            self.selection.start
        } else {
            self.cursor()
        };
        self.move_to(self.previous_word_start(from));
    }

    pub fn move_word_right(&mut self) {
        let from = if self.has_selection() {
            self.selection.end
        } else {
            self.cursor()
        };
        self.move_to(self.next_word_end(from));
    }

    pub fn move_to_start(&mut self) {
        self.move_to(0);
    }

    pub fn move_to_end(&mut self) {
        self.move_to(self.text.len());
    }

    pub fn select_left(&mut self) {
        self.select_to(self.previous_cluster(self.cursor()));
    }

    pub fn select_right(&mut self) {
        self.select_to(self.next_cluster(self.cursor()));
    }

    pub fn select_word_left(&mut self) {
        self.select_to(self.previous_word_start(self.cursor()));
    }

    pub fn select_word_right(&mut self) {
        self.select_to(self.next_word_end(self.cursor()));
    }

    pub fn select_to_start(&mut self) {
        self.select_to(0);
    }

    pub fn select_to_end(&mut self) {
        self.select_to(self.text.len());
    }

    pub fn select_all(&mut self) {
        self.move_to(0);
        self.select_to(self.text.len());
    }

    /// A double click: selects the word, the run of spaces or the
    /// punctuation under `offset` (UAX 29 word segments). At the end of
    /// the text it takes the last segment.
    pub fn select_word_at(&mut self, offset: usize) {
        if self.masked {
            return self.select_all();
        }
        let offset = self.char_boundary(offset);
        let segment = self
            .text
            .split_word_bound_indices()
            .map(|(start, segment)| start..start + segment.len())
            .find(|segment| segment.contains(&offset) || segment.end == self.text.len());
        if let Some(segment) = segment {
            self.move_to(segment.start);
            self.select_to(segment.end);
        }
    }

    // =========================================================
    // Editing
    // =========================================================

    /// Typed text: replaces the open composition, otherwise the selection.
    pub fn insert(&mut self, text: &str) -> bool {
        self.replace(None, text)
    }

    /// Pasted text: like typing, but always an undo step of its own.
    pub fn paste(&mut self, text: &str) -> bool {
        let range = self.marked.clone().unwrap_or(self.selection());
        self.edit(range, text, EditKind::Other)
    }

    /// Replaces `range`, or else the open composition, or else the
    /// selection, with `text`, and commits the composition. This is
    /// `insertText` of the platform's text services.
    pub fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> bool {
        if self.marked.is_some() {
            // The composition's first step opened the undo step that this
            // commit closes.
            let range = range
                .map(|range| self.clamp_range(range))
                .or_else(|| self.marked.clone())
                .unwrap_or(self.selection());
            let changed = self.splice(range, &single_line(text));
            self.open_group = None;
            return changed;
        }
        let range = range
            .map(|range| self.clamp_range(range))
            .unwrap_or(self.selection());
        // Typing over a selection starts a new step, so undo brings the
        // selection back.
        if !range.is_empty() {
            self.open_group = None;
        }
        self.edit(range, text, EditKind::Typing)
    }

    /// One step of an IME composition (`setMarkedText`): puts `text` in
    /// place of `range`, the open composition or the selection, and marks
    /// it. `selected_utf16` is the selection inside the new text in UTF-16
    /// units; without it the cursor goes after the text. Empty text ends
    /// the composition, which is how the IME cancels one.
    pub fn replace_and_mark(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected_utf16: Option<Range<usize>>,
    ) -> bool {
        let text = single_line(text);
        let range = range
            .map(|range| self.clamp_range(range))
            .or_else(|| self.marked.clone())
            .unwrap_or(self.selection());
        // The whole composition, from its first step to the commit, is one
        // undo step.
        if self.marked.is_none() {
            self.push_undo();
        }
        let changed = self.splice(range.clone(), &text);
        let inserted = range.start..range.start + text.len();
        if text.is_empty() {
            self.marked = None;
            self.open_group = None;
            self.drop_redundant_undo();
            return changed;
        }
        self.marked = Some(inserted.clone());
        if let Some(selected) = selected_utf16 {
            let start_utf16 = self.offset_to_utf16(inserted.start);
            let len_utf16 = text.encode_utf16().count();
            let start = self.offset_from_utf16(start_utf16 + selected.start.min(len_utf16));
            let end = self.offset_from_utf16(start_utf16 + selected.end.min(len_utf16));
            self.selection = start..end.max(start);
        }
        changed
    }

    /// Ends the composition and keeps its text (`unmarkText`).
    pub fn unmark(&mut self) {
        self.marked = None;
        self.open_group = None;
    }

    pub fn backspace(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        let cursor = self.cursor();
        self.edit(
            self.previous_cluster(cursor)..cursor,
            "",
            EditKind::Deleting,
        )
    }

    pub fn delete(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        let cursor = self.cursor();
        self.edit(cursor..self.next_cluster(cursor), "", EditKind::Deleting)
    }

    /// Option+Backspace: to the start of the word at or before the cursor.
    pub fn delete_word_backward(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        let cursor = self.cursor();
        self.edit(
            self.previous_word_start(cursor)..cursor,
            "",
            EditKind::Other,
        )
    }

    /// Option+Delete: to the end of the word at or after the cursor.
    pub fn delete_word_forward(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        let cursor = self.cursor();
        self.edit(cursor..self.next_word_end(cursor), "", EditKind::Other)
    }

    /// Ctrl+U and Cmd+Backspace: from the cursor to the start of the
    /// line, whatever is selected.
    pub fn delete_to_start(&mut self) -> bool {
        self.edit(0..self.cursor(), "", EditKind::Other)
    }

    /// Ctrl+K: from the cursor to the end of the line.
    pub fn delete_to_end(&mut self) -> bool {
        self.edit(self.cursor()..self.text.len(), "", EditKind::Other)
    }

    /// Ctrl+W, readline's `unix-word-rubout`: words end at whitespace
    /// only, and whitespace left of the cursor goes with the word in front
    /// of it.
    pub fn delete_unix_word_backward(&mut self) -> bool {
        let cursor = self.cursor();
        let before = &self.text[..cursor];
        let word_end = before.trim_end().len();
        let start = if self.masked {
            0
        } else {
            before[..word_end]
                .char_indices()
                .rev()
                .find(|(_, ch)| ch.is_whitespace())
                .map_or(0, |(index, ch)| index + ch.len_utf8())
        };
        self.edit(start..cursor, "", EditKind::Other)
    }

    pub fn delete_selection(&mut self) -> bool {
        self.edit(self.selection(), "", EditKind::Other)
    }

    // =========================================================
    // Undo and redo
    // =========================================================

    /// Steps back one undo step and drops an open composition.
    pub fn undo(&mut self) -> bool {
        self.marked = None;
        self.open_group = None;
        self.drop_redundant_undo();
        let Some(snapshot) = self.undo.pop_back() else {
            return false;
        };
        self.redo.push(self.snapshot());
        self.restore(snapshot);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo.pop() else {
            return false;
        };
        self.marked = None;
        self.open_group = None;
        self.undo.push_back(self.snapshot());
        self.restore(snapshot);
        true
    }

    /// Applies an edit that the undo history records. Grouping: an edit of
    /// the kind of the still open group joins its step; any other edit
    /// starts a step.
    fn edit(&mut self, range: Range<usize>, text: &str, kind: EditKind) -> bool {
        let text = single_line(text);
        if range.is_empty() && text.is_empty() {
            return false;
        }
        let joins_open_group = kind != EditKind::Other && self.open_group == Some(kind);
        if !joins_open_group {
            self.push_undo();
        }
        let changed = self.splice(range, &text);
        self.open_group = (kind != EditKind::Other).then_some(kind);
        changed
    }

    /// Replaces `range` with `text` and puts the cursor after it. Leaves
    /// the undo history alone.
    fn splice(&mut self, range: Range<usize>, text: &str) -> bool {
        let changed = !(range.is_empty() && text.is_empty());
        self.text.replace_range(range.clone(), text);
        let cursor = range.start + text.len();
        self.selection = cursor..cursor;
        self.reversed = false;
        self.marked = None;
        changed
    }

    fn push_undo(&mut self) {
        self.undo.push_back(self.snapshot());
        if self.undo.len() > MAX_UNDO_STEPS {
            self.undo.pop_front();
        }
        self.redo.clear();
    }

    /// Drops undo steps whose text equals the current text, such as the
    /// step a cancelled composition opened, so undo never does nothing.
    fn drop_redundant_undo(&mut self) {
        while self
            .undo
            .back()
            .is_some_and(|snapshot| snapshot.text == self.text)
        {
            self.undo.pop_back();
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.clone(),
            selection: self.selection(),
            reversed: self.reversed,
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.text = snapshot.text;
        self.selection = snapshot.selection;
        self.reversed = snapshot.reversed;
    }

    // =========================================================
    // Boundaries
    // =========================================================

    /// `offset` clamped to the text and moved forward to a char boundary.
    fn char_boundary(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset += 1;
        }
        offset
    }

    fn clamp_range(&self, range: Range<usize>) -> Range<usize> {
        let start = self.char_boundary(range.start);
        start..self.char_boundary(range.end).max(start)
    }

    fn previous_cluster(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .map(|(start, _)| start)
            .take_while(|start| *start < offset)
            .last()
            .unwrap_or(0)
    }

    fn next_cluster(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .map(|(start, cluster)| start + cluster.len())
            .find(|end| *end > offset)
            .unwrap_or(self.text.len())
    }

    /// Words are UAX 29 word segments holding a letter or digit, so
    /// "don't" is one word and punctuation and spaces are skipped.
    fn previous_word_start(&self, offset: usize) -> usize {
        if self.masked {
            return 0;
        }
        self.text
            .unicode_word_indices()
            .map(|(start, _)| start)
            .take_while(|start| *start < offset)
            .last()
            .unwrap_or(0)
    }

    fn next_word_end(&self, offset: usize) -> usize {
        if self.masked {
            return self.text.len();
        }
        self.text
            .unicode_word_indices()
            .map(|(start, word)| start + word.len())
            .find(|end| *end > offset)
            .unwrap_or(self.text.len())
    }

    // =========================================================
    // UTF-16, the unit of the platform's text services
    // =========================================================

    pub fn len_utf16(&self) -> usize {
        self.text.encode_utf16().count()
    }

    pub fn offset_to_utf16(&self, offset: usize) -> usize {
        let offset = self.char_boundary(offset);
        self.text[..offset].encode_utf16().count()
    }

    /// A UTF-16 offset inside a surrogate pair rounds up to the end of
    /// that character; one past the text clamps to its end.
    pub fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf16_count = 0;
        for (index, ch) in self.text.char_indices() {
            if utf16_count >= offset {
                return index;
            }
            utf16_count += ch.len_utf16();
        }
        self.text.len()
    }

    pub fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    pub fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }
}

/// Control characters (newlines and tabs from a paste, for instance)
/// become spaces, since the field shows one line.
pub fn single_line(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

#[cfg(test)]
#[path = "editor_state_tests.rs"]
mod tests;
