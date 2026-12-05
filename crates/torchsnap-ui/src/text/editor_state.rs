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
const UNDO_LIMIT: usize = 100;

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
}

impl EditorState {
    pub fn new() -> Self {
        Self::default()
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
        let start = before[..word_end]
            .char_indices()
            .rev()
            .find(|(_, ch)| ch.is_whitespace())
            .map_or(0, |(index, ch)| index + ch.len_utf8());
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
        if self.undo.len() > UNDO_LIMIT {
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
        self.text
            .unicode_word_indices()
            .map(|(start, _)| start)
            .take_while(|start| *start < offset)
            .last()
            .unwrap_or(0)
    }

    fn next_word_end(&self, offset: usize) -> usize {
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
fn single_line(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // =========================================================
    // A notation for text plus selection
    // =========================================================

    // `|` is an empty selection. `[` and `>` enclose a selection whose
    // cursor is at its end, `<` and `]` one whose cursor is at its start.
    // The texts of the tables use none of these characters.

    fn state(notation: &str) -> EditorState {
        let mut text = String::new();
        let (mut anchor, mut cursor) = (None, None);
        for ch in notation.chars() {
            match ch {
                '|' => {
                    anchor = Some(text.len());
                    cursor = Some(text.len());
                }
                '[' | ']' => anchor = Some(text.len()),
                '<' | '>' => cursor = Some(text.len()),
                _ => text.push(ch),
            }
        }
        let mut state = EditorState::new();
        state.set_text(&text);
        state.move_to(anchor.expect("the notation names an anchor"));
        state.select_to(cursor.expect("the notation names a cursor"));
        state
    }

    fn notation(state: &EditorState) -> String {
        let text = state.text();
        let selection = state.selection();
        if selection.is_empty() {
            return format!("{}|{}", &text[..selection.start], &text[selection.start..]);
        }
        let (open, close) = if state.is_reversed() {
            ('<', ']')
        } else {
            ('[', '>')
        };
        format!(
            "{}{open}{}{close}{}",
            &text[..selection.start],
            &text[selection.clone()],
            &text[selection.end..]
        )
    }

    type Operation = fn(&mut EditorState);
    type Edit = fn(&mut EditorState) -> bool;

    /// Runs every row and reports all failing rows at once.
    fn check(table: &[(&str, &str, Operation, &str)]) {
        let failures: Vec<String> = table
            .iter()
            .filter_map(|(before, name, operation, expected)| {
                let mut state = state(before);
                operation(&mut state);
                let actual = notation(&state);
                (actual != *expected)
                    .then(|| format!("{before:?} {name}: expected {expected:?}, got {actual:?}"))
            })
            .collect();
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    #[test]
    fn the_notation_round_trips() {
        for text in ["|", "ab|c", "a[bc>d", "a<bc]d", "[abc>", "<abc]"] {
            assert_eq!(notation(&state(text)), text);
        }
    }

    // =========================================================
    // Movement
    // =========================================================

    const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    const E_ACUTE: &str = "e\u{301}";

    #[test]
    #[rustfmt::skip]
    fn moves_by_grapheme_cluster() {
        let family_end = format!("{FAMILY}|");
        let family_start = format!("|{FAMILY}");
        let accent_end = format!("a{E_ACUTE}|");
        let accent_middle = format!("a|{E_ACUTE}");
        let accent_before = format!("|a{E_ACUTE}");
        check(&[
            ("ab|c", "left", EditorState::move_left, "a|bc"),
            ("|abc", "left at start", EditorState::move_left, "|abc"),
            ("a[bc>", "left collapses", EditorState::move_left, "a|bc"),
            ("a<bc]", "left collapses reversed", EditorState::move_left, "a|bc"),
            ("a|bc", "right", EditorState::move_right, "ab|c"),
            ("abc|", "right at end", EditorState::move_right, "abc|"),
            ("[ab>c", "right collapses", EditorState::move_right, "ab|c"),
            (&family_end, "left over ZWJ family", EditorState::move_left, &family_start),
            (&family_start, "right over ZWJ family", EditorState::move_right, &family_end),
            (&accent_end, "left over combining mark", EditorState::move_left, &accent_middle),
            (&accent_middle, "right over combining mark", EditorState::move_right, &accent_end),
            (&accent_middle, "left before the cluster", EditorState::move_left, &accent_before),
            ("🇩🇪🇫🇷|", "left over one flag", EditorState::move_left, "🇩🇪|🇫🇷"),
            ("|🇩🇪🇫🇷", "right over one flag", EditorState::move_right, "🇩🇪|🇫🇷"),
            ("|\u{1100}\u{1161}\u{11A8}", "right over jamo", EditorState::move_right, "\u{1100}\u{1161}\u{11A8}|"),
            ("ab|c", "start", EditorState::move_to_start, "|abc"),
            ("a[b>c", "end", EditorState::move_to_end, "abc|"),
        ]);
    }

    #[test]
    #[rustfmt::skip]
    fn moves_by_word() {
        check(&[
            ("foo bar|", "word left", EditorState::move_word_left, "foo |bar"),
            ("foo ba|r", "word left mid-word", EditorState::move_word_left, "foo |bar"),
            ("foo |bar", "word left over space", EditorState::move_word_left, "|foo bar"),
            ("  |foo", "word left without word", EditorState::move_word_left, "|  foo"),
            ("foo, |bar", "word left over punctuation", EditorState::move_word_left, "|foo, bar"),
            ("don't stop|", "apostrophe", EditorState::move_word_left, "don't |stop"),
            ("grüße| welt", "umlauts", EditorState::move_word_left, "|grüße welt"),
            ("foo [bar> baz", "word left from selection", EditorState::move_word_left, "|foo bar baz"),
            ("|don't", "word right apostrophe", EditorState::move_word_right, "don't|"),
            ("fo|o bar", "word right mid-word", EditorState::move_word_right, "foo| bar"),
            ("foo| bar", "word right over space", EditorState::move_word_right, "foo bar|"),
            ("foo bar|", "word right at end", EditorState::move_word_right, "foo bar|"),
            ("foo|  ", "word right without word", EditorState::move_word_right, "foo  |"),
            ("foo <bar] baz", "word right from selection", EditorState::move_word_right, "foo bar baz|"),
        ]);
    }

    #[test]
    #[rustfmt::skip]
    fn shift_variants_extend_from_the_anchor() {
        check(&[
            ("ab|c", "select left", EditorState::select_left, "a<b]c"),
            ("a<b]c", "select left again", EditorState::select_left, "<ab]c"),
            ("a[b>c", "select left shrinks", EditorState::select_left, "a|bc"),
            ("a|bc", "select right", EditorState::select_right, "a[b>c"),
            ("a[b>c", "select right again", EditorState::select_right, "a[bc>"),
            ("a<b]c", "select right shrinks", EditorState::select_right, "ab|c"),
            ("|🇩🇪🇫🇷", "select right flag", EditorState::select_right, "[🇩🇪>🇫🇷"),
            ("foo bar|", "select word left", EditorState::select_word_left, "foo <bar]"),
            ("|foo bar", "select word right", EditorState::select_word_right, "[foo> bar"),
            ("fo[o> bar", "select word left crosses anchor", EditorState::select_word_left, "<fo]o bar"),
            ("ab|c", "select to start", EditorState::select_to_start, "<ab]c"),
            ("ab|c", "select to end", EditorState::select_to_end, "ab[c>"),
            ("a<b]c", "select to end crosses anchor", EditorState::select_to_end, "ab[c>"),
            ("ab|c", "select all", EditorState::select_all, "[abc>"),
            ("|", "select all empty", EditorState::select_all, "|"),
        ]);
    }

    #[test]
    fn a_double_click_selects_the_segment_under_the_pointer() {
        let at = |notation_before: &str, offset: usize| {
            let mut state = state(notation_before);
            state.select_word_at(offset);
            notation(&state)
        };
        assert_eq!(at("foo bar|", 5), "foo [bar>");
        assert_eq!(at("foo bar|", 4), "foo [bar>");
        assert_eq!(at("foo bar|", 3), "foo[ >bar");
        assert_eq!(at("foo bar|", 7), "foo [bar>");
        assert_eq!(at("|", 0), "|");
    }

    #[test]
    fn offsets_from_outside_are_clamped_to_char_boundaries() {
        let mut state = state("a🙂b|");
        state.move_to(99);
        assert_eq!(notation(&state), "a🙂b|");
        // Bytes 2 and 3 lie inside the emoji's four bytes and move
        // forward to its end.
        state.move_to(2);
        assert_eq!(notation(&state), "a🙂|b");
        state.select_to(3);
        assert_eq!(notation(&state), "a🙂|b");
        state.set_selection(1..99, false);
        assert_eq!(notation(&state), "a[🙂b>");
        state.set_selection(0..1, true);
        assert_eq!(notation(&state), "<a]🙂b");
    }

    // =========================================================
    // Editing
    // =========================================================

    #[test]
    #[rustfmt::skip]
    fn deletes_by_grapheme_word_and_line() {
        let family_end = format!("a{FAMILY}|");
        let accent_middle = format!("a|{E_ACUTE}b");
        let accent_end = format!("a{E_ACUTE}|");
        check(&[
            ("ab|c", "backspace", |s| _ = s.backspace(), "a|c"),
            ("|abc", "backspace at start", |s| _ = s.backspace(), "|abc"),
            ("a[b>c", "backspace selection", |s| _ = s.backspace(), "a|c"),
            (&family_end, "backspace ZWJ family", |s| _ = s.backspace(), "a|"),
            (&accent_end, "backspace cluster", |s| _ = s.backspace(), "a|"),
            ("a|bc", "delete", |s| _ = s.delete(), "a|c"),
            ("abc|", "delete at end", |s| _ = s.delete(), "abc|"),
            ("a<b]c", "delete selection", |s| _ = s.delete(), "a|c"),
            (&accent_middle, "delete cluster", |s| _ = s.delete(), "a|b"),
            ("foo bar|", "word backward", |s| _ = s.delete_word_backward(), "foo |"),
            ("foo ba|r", "word backward mid-word", |s| _ = s.delete_word_backward(), "foo |r"),
            ("foo, |", "word backward over punctuation", |s| _ = s.delete_word_backward(), "|"),
            ("f[oo b>ar", "word backward selection", |s| _ = s.delete_word_backward(), "f|ar"),
            ("|foo bar", "word forward", |s| _ = s.delete_word_forward(), "| bar"),
            ("foo| bar", "word forward over space", |s| _ = s.delete_word_forward(), "foo|"),
            ("f[oo b>ar", "word forward selection", |s| _ = s.delete_word_forward(), "f|ar"),
            ("ab|cd", "to start", |s| _ = s.delete_to_start(), "|cd"),
            ("ab|cd", "to end", |s| _ = s.delete_to_end(), "ab|"),
            ("a[b>c", "selection", |s| _ = s.delete_selection(), "a|c"),
            ("a|bc", "empty selection", |s| _ = s.delete_selection(), "a|bc"),
        ]);
    }

    /// Ctrl+W is readline's `unix-word-rubout`: words end at whitespace
    /// only, and the whitespace left of the cursor goes with the word.
    #[test]
    #[rustfmt::skip]
    fn unix_word_rubout_deletes_up_to_whitespace() {
        check(&[
            ("foo bar baz|", "word", |s| _ = s.delete_unix_word_backward(), "foo bar |"),
            ("foo bar  |", "trailing space", |s| _ = s.delete_unix_word_backward(), "foo |"),
            ("foo-bar.baz|", "punctuation", |s| _ = s.delete_unix_word_backward(), "|"),
            ("  |", "whitespace only", |s| _ = s.delete_unix_word_backward(), "|"),
            ("|", "empty", |s| _ = s.delete_unix_word_backward(), "|"),
            ("grüße welt|", "umlauts", |s| _ = s.delete_unix_word_backward(), "grüße |"),
            ("foo ba|r", "mid-word", |s| _ = s.delete_unix_word_backward(), "foo |r"),
        ]);
    }

    #[test]
    #[rustfmt::skip]
    fn inserts_replace_the_selection_on_one_line() {
        check(&[
            ("ab|", "insert", |s| _ = s.insert("c"), "abc|"),
            ("a[b>c", "insert over selection", |s| _ = s.insert("x"), "ax|c"),
            ("|", "control characters", |s| _ = s.insert("a\nb\tc\r"), "a b c |"),
            ("a|", "paste", |s| _ = s.paste("bc"), "abc|"),
            ("<ab]", "paste over selection", |s| _ = s.paste("x\ny"), "x y|"),
            ("e|x", "explicit range", |s| _ = s.replace(Some(0..1), "é"), "é|x"),
        ]);
        let mut state = EditorState::new();
        state.set_text("a\nb");
        assert_eq!(notation(&state), "a b|");
    }

    #[test]
    fn edits_report_whether_the_text_changed() {
        let table: &[(&str, Edit, bool)] = &[
            ("|abc", EditorState::backspace, false),
            ("abc|", EditorState::delete, false),
            ("|abc", EditorState::delete_word_backward, false),
            ("abc|", EditorState::delete_word_forward, false),
            ("|abc", EditorState::delete_to_start, false),
            ("abc|", EditorState::delete_to_end, false),
            ("|abc", EditorState::delete_unix_word_backward, false),
            ("a|bc", EditorState::delete_selection, false),
            ("a|bc", |s| s.insert(""), false),
            ("a|bc", |s| s.paste(""), false),
            ("ab|c", EditorState::backspace, true),
            ("a|bc", |s| s.insert("x"), true),
            ("a[b>c", |s| s.insert(""), true),
        ];
        for (before, operation, expected) in table {
            let mut state = state(before);
            assert_eq!(operation(&mut state), *expected, "{before:?}");
        }
    }

    // =========================================================
    // IME composition and UTF-16
    // =========================================================

    #[test]
    fn a_composition_is_marked_then_replaced_by_the_committed_text() {
        let mut state = state("ab|");
        assert!(state.replace_and_mark(None, "か", Some(1..1)));
        assert_eq!(state.text(), "abか");
        assert_eq!(state.marked_range(), Some(2..5));
        assert_eq!(state.selection(), 5..5);

        state.replace_and_mark(None, "かん", Some(2..2));
        assert_eq!(state.text(), "abかん");
        assert_eq!(state.marked_range(), Some(2..8));
        assert_eq!(state.selection(), 8..8);

        assert!(state.replace(None, "漢"));
        assert_eq!(state.text(), "ab漢");
        assert_eq!(state.marked_range(), None);
        assert_eq!(state.selection(), 5..5);
    }

    #[test]
    fn the_composition_selection_is_relative_and_clamped() {
        let mut state = state("ab|");
        state.replace_and_mark(None, "かん", Some(0..1));
        assert_eq!(state.selection(), 2..5);
        state.replace_and_mark(None, "かん", Some(1..9));
        assert_eq!(state.selection(), 5..8);
        state.replace_and_mark(None, "かん", None);
        assert_eq!(state.selection(), 8..8);
    }

    #[test]
    fn a_composition_replaces_the_selection_and_can_be_cancelled() {
        let mut state = state("a[bc>");
        state.replace_and_mark(None, "x", None);
        assert_eq!(state.text(), "ax");
        assert_eq!(state.marked_range(), Some(1..2));

        // The IME cancels by marking empty text in place of the composition.
        state.replace_and_mark(None, "", None);
        assert_eq!(state.text(), "a");
        assert_eq!(state.marked_range(), None);
        assert_eq!(state.selection(), 1..1);
    }

    #[test]
    fn unmarking_keeps_the_composed_text() {
        let mut state = state("ab|");
        state.replace_and_mark(None, "か", None);
        state.unmark();
        assert_eq!(state.text(), "abか");
        assert_eq!(state.marked_range(), None);
    }

    #[test]
    fn an_explicit_range_wins_over_composition_and_selection() {
        let mut state = state("a[b>c");
        state.replace_and_mark(Some(2..3), "x", None);
        assert_eq!(state.text(), "abx");
        assert_eq!(state.marked_range(), Some(2..3));
        state.replace(Some(0..1), "z");
        assert_eq!(state.text(), "zbx");
        assert_eq!(state.marked_range(), None);
    }

    #[test]
    fn converts_between_utf8_and_utf16_offsets() {
        let state = state("a🙂b|");
        assert_eq!(state.len_utf16(), 4);
        let to_utf16 = [(0, 0), (1, 1), (5, 3), (6, 4), (99, 4)];
        for (utf8, utf16) in to_utf16 {
            assert_eq!(state.offset_to_utf16(utf8), utf16, "utf8 {utf8}");
        }
        // UTF-16 offset 2 lies between the emoji's surrogates and rounds
        // up to the next character boundary.
        let from_utf16 = [(0, 0), (1, 1), (2, 5), (3, 5), (4, 6), (99, 6)];
        for (utf16, utf8) in from_utf16 {
            assert_eq!(state.offset_from_utf16(utf16), utf8, "utf16 {utf16}");
        }
        assert_eq!(state.range_to_utf16(&(1..5)), 1..3);
        assert_eq!(state.range_from_utf16(&(1..3)), 1..5);
    }

    // =========================================================
    // Undo and redo
    // =========================================================

    fn typed(text: &str) -> EditorState {
        let mut state = EditorState::new();
        for ch in text.chars() {
            state.insert(&ch.to_string());
        }
        state
    }

    #[test]
    fn a_typing_run_is_one_undo_step() {
        let mut state = typed("abc");
        assert!(state.undo());
        assert_eq!(notation(&state), "|");
        assert!(!state.undo());
        assert!(state.redo());
        assert_eq!(notation(&state), "abc|");
        assert!(!state.redo());
    }

    #[test]
    fn a_move_ends_the_typing_run() {
        let mut state = typed("a");
        state.move_left();
        state.move_right();
        state.insert("b");
        state.undo();
        assert_eq!(notation(&state), "a|");
        state.undo();
        assert_eq!(notation(&state), "|");
    }

    #[test]
    fn a_deletion_run_is_one_step_after_the_typing_run() {
        let mut state = typed("abc");
        state.backspace();
        state.backspace();
        assert_eq!(notation(&state), "a|");
        state.undo();
        assert_eq!(notation(&state), "abc|");
        state.undo();
        assert_eq!(notation(&state), "|");
    }

    #[test]
    fn typing_over_a_selection_restores_the_selection_on_undo() {
        let mut state = state("x[ab>");
        state.insert("c");
        state.insert("d");
        assert_eq!(notation(&state), "xcd|");
        state.undo();
        assert_eq!(notation(&state), "x[ab>");
    }

    #[test]
    fn paste_and_word_deletion_are_steps_of_their_own() {
        let mut state = typed("ab");
        state.paste("cd");
        state.insert("e");
        state.delete_word_backward();
        assert_eq!(notation(&state), "|");
        let steps = ["abcde|", "abcd|", "ab|", "|"];
        for expected in steps {
            assert!(state.undo());
            assert_eq!(notation(&state), expected);
        }
    }

    #[test]
    fn a_composition_is_one_undo_step() {
        let mut state = typed("ab");
        state.move_to_end();
        for step in ["k", "か", "かん"] {
            state.replace_and_mark(None, step, None);
        }
        state.replace(None, "漢");
        state.insert("x");
        assert_eq!(notation(&state), "ab漢x|");
        state.undo();
        assert_eq!(notation(&state), "ab漢|");
        state.undo();
        assert_eq!(notation(&state), "ab|");
    }

    #[test]
    fn a_cancelled_composition_leaves_no_step() {
        let mut state = EditorState::new();
        state.set_text("ab");
        state.replace_and_mark(None, "か", None);
        state.replace_and_mark(None, "", None);
        assert!(!state.undo());
        assert_eq!(notation(&state), "ab|");
    }

    #[test]
    fn undo_during_a_composition_drops_the_mark() {
        let mut state = typed("a");
        state.move_to_end();
        state.replace_and_mark(None, "か", None);
        assert!(state.undo());
        assert_eq!(notation(&state), "a|");
        assert_eq!(state.marked_range(), None);
    }

    #[test]
    fn a_new_edit_clears_redo_and_set_text_clears_history() {
        let mut state = typed("a");
        state.undo();
        state.insert("b");
        assert!(!state.redo());

        state.set_text("x");
        assert!(!state.undo());
        assert_eq!(notation(&state), "x|");
    }

    #[test]
    fn the_undo_history_is_bounded() {
        let mut state = EditorState::new();
        // Each insert after a move is its own step.
        for _ in 0..UNDO_LIMIT + 50 {
            state.insert("a");
            state.move_to_end();
        }
        let mut steps = 0;
        while state.undo() {
            steps += 1;
        }
        assert_eq!(steps, UNDO_LIMIT);
        assert_eq!(state.text().len(), 50);
    }
}
