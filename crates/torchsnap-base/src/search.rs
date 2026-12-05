// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Case-insensitive text search over a list of items, such as the console's
//! filter.
//!
//! An item makes itself searchable by implementing [`Searchable`], which
//! only hands out its data as [`Haystack`]s. A [`CaselessNeedle`] decides
//! everything else: how case folds, which parts it looks at, when a value
//! has to be written out as text and how a `key=value` pair is read. A list
//! that is filtered while the user types also holds a [`Narrowing`], which
//! knows when the rows shown for the previous text can serve as the
//! candidates for the next one.

use std::collections::VecDeque;

/// Size of the stack buffer a non-ASCII search lower-cases the haystack
/// into.
const WINDOW: usize = 512;

/// A character lower-cases to at most three characters of up to three
/// bytes each; the buffer is searched when less than this plus one is left.
const ROOM_FOR_ONE_STEP: usize = 16;

/// The longest folded needle, in bytes, the buffer search takes: it keeps
/// that much of a searched buffer in front of the next piece. A longer
/// needle lower-cases the haystack whole.
const MAX_WINDOWED_NEEDLE: usize = 128;

// =========================================================
// What an item offers
// =========================================================

/// A value that becomes text only when it is written out.
///
/// Writing a number or a duration into a buffer costs more than comparing
/// it, so the search asks [`may_contain`](LazyText::may_contain) first and
/// writes only a value that could hold the needle.
pub trait LazyText {
    /// Appends the text of the value to `out`.
    fn write(&self, out: &mut String);

    /// Whether `needle`, in lower case, can occur in the text
    /// [`write`](LazyText::write) appends. `true` is always correct, and
    /// `false` lets the search skip writing the value. A value that
    /// answers `false` for a needle that does occur in it hides itself from
    /// the search.
    fn may_contain(&self, needle: &str) -> bool {
        let _ = needle;
        true
    }
}

/// The text of a value in a field of a [`Haystack`].
#[derive(Clone, Copy)]
pub enum FieldValue<'a> {
    /// A value that already is text.
    Text(&'a str),
    /// A value that is written out when the search needs it.
    Lazy(&'a dyn LazyText),
}

/// One part of an item the search looks into.
#[derive(Clone, Copy)]
pub enum Haystack<'a> {
    /// Text searched as it is.
    Text(&'a str),
    /// Text that is written out when the search needs it.
    Lazy(&'a dyn LazyText),
    /// A key and its value. The needle is looked for in the key, in the
    /// value and across the `=` between them, as in `key=value`.
    Field {
        /// The name of the field.
        key: &'a str,
        /// What the field holds.
        value: FieldValue<'a>,
    },
}

/// Something a text search runs over. It only supplies its data: the
/// search decides what is looked at and how.
pub trait Searchable {
    /// The parts of the item the search looks into, in the order they are
    /// tried. A needle is never looked for across two of them, except
    /// across the `=` of a [`Haystack::Field`].
    fn haystacks(&self) -> impl Iterator<Item = Haystack<'_>>;
}

// =========================================================
// The needle
// =========================================================

/// What the user typed into a search box, folded to lower case once so that
/// searching an item allocates nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaselessNeedle {
    folded: String,
    /// An ASCII needle takes the byte search; anything else (`ä`, `ß`)
    /// takes the one that lower-cases the searched text as it goes.
    ascii: bool,
    /// Whether the needle has an `=`, so that it can run across the one of
    /// a field. Most needles have none, which spares each field a scan.
    has_equals: bool,
}

impl CaselessNeedle {
    /// The needle for `text`, or `None` for empty text, which filters
    /// nothing.
    pub fn new(text: &str) -> Option<Self> {
        if text.is_empty() {
            return None;
        }
        let folded = text.to_lowercase();
        let ascii = folded.is_ascii();
        let has_equals = folded.contains('=');
        Some(Self {
            folded,
            ascii,
            has_equals,
        })
    }

    /// The needle in lower case.
    pub fn as_str(&self) -> &str {
        &self.folded
    }

    /// Whether every text this needle is found in is also found by
    /// `earlier`, which lets a list built for `earlier` be narrowed to this
    /// needle instead of built again.
    ///
    /// That holds when `earlier`'s text is a piece of this one's. It fails
    /// for an ASCII `earlier` and a needle with other characters, as the
    /// two searches fold case differently: `k` misses the Kelvin sign
    /// (U+212A), which `äk` finds by lower-casing it.
    pub fn narrows(&self, earlier: &CaselessNeedle) -> bool {
        (self.ascii || !earlier.ascii) && self.folded.contains(&earlier.folded)
    }

    /// Whether any part of `item` contains the needle, ignoring case.
    ///
    /// `scratch` is the buffer the values that are not text are written
    /// into. The caller reuses one for every item of a pass, so a pass
    /// allocates it once.
    pub fn matches(&self, item: &impl Searchable, scratch: &mut String) -> bool {
        item.haystacks().any(|haystack| match haystack {
            Haystack::Text(text) => self.found_in(text),
            Haystack::Lazy(lazy) => self.found_in_lazy(lazy, scratch),
            Haystack::Field { key, value } => self.matches_field(key, value, scratch),
        })
    }

    /// Whether `haystack` contains the needle, ignoring case.
    pub fn found_in(&self, haystack: &str) -> bool {
        if self.ascii {
            contains_ascii_folded(haystack.as_bytes(), self.folded.as_bytes())
        } else if haystack.is_ascii() {
            // Lower-casing ASCII gives ASCII, which cannot hold the
            // non-ASCII character this needle has.
            false
        } else {
            self.found_in_lowered(haystack)
        }
    }

    fn found_in_lazy(&self, lazy: &dyn LazyText, scratch: &mut String) -> bool {
        if !lazy.may_contain(&self.folded) {
            return false;
        }
        scratch.clear();
        lazy.write(scratch);
        self.found_in(scratch)
    }

    fn matches_field(&self, key: &str, value: FieldValue<'_>, scratch: &mut String) -> bool {
        if self.found_in(key) {
            return true;
        }
        match value {
            FieldValue::Text(text) => self.found_in(text) || self.spans(key, text),
            FieldValue::Lazy(lazy) => {
                if !self.may_hit_value(lazy) {
                    // A needle that is in no value is not across the `=`
                    // either, except one that ends in `=`, which needs
                    // no value at all: it is searched against the empty
                    // text.
                    return self.spans(key, "");
                }
                scratch.clear();
                lazy.write(scratch);
                self.found_in(scratch) || self.spans(key, scratch)
            }
        }
    }

    /// Whether writing `value` out can change the answer: the needle can
    /// be in it, or the part of the needle after an `=` can be the start
    /// of it.
    fn may_hit_value(&self, value: &dyn LazyText) -> bool {
        value.may_contain(&self.folded)
            || (self.has_equals
                && self.folded.match_indices('=').any(|(at, _)| {
                    let after = &self.folded[at + 1..];
                    !after.is_empty() && value.may_contain(after)
                }))
    }

    /// `haystack.to_lowercase().contains(&self.folded)` without a heap
    /// copy of the haystack.
    ///
    /// The haystack is lower-cased piece by piece into a buffer on the
    /// stack, and each full buffer is searched. The last bytes of a
    /// searched buffer stay in front of the next piece, so a match that
    /// crosses two pieces is found. Searching UTF-8 bytes finds exactly
    /// the character matches, as no character's bytes occur inside
    /// another's.
    fn found_in_lowered(&self, haystack: &str) -> bool {
        let needle = self.folded.as_bytes();
        if needle.len() > MAX_WINDOWED_NEEDLE {
            return haystack.to_lowercase().contains(&self.folded);
        }
        // Bytes kept from one piece to the next: a match that ends in the
        // next piece starts in them at the latest.
        let keep = needle.len() - 1;
        let bytes = haystack.as_bytes();
        let mut window = [0_u8; WINDOW];
        let mut filled = 0;
        let mut at = 0;
        while at < bytes.len() {
            if WINDOW - filled <= ROOM_FOR_ONE_STEP {
                if memchr::memmem::find(&window[..filled], needle).is_some() {
                    return true;
                }
                window.copy_within(filled - keep..filled, 0);
                filled = keep;
            }
            // ASCII lower-cases to ASCII one byte at a time, so a run of it
            // is copied and folded in one go.
            let room = WINDOW - ROOM_FOR_ONE_STEP - filled;
            let run = bytes[at..]
                .iter()
                .take(room)
                .take_while(|byte| byte.is_ascii())
                .count();
            if run > 0 {
                let folded = &mut window[filled..filled + run];
                folded.copy_from_slice(&bytes[at..at + run]);
                folded.make_ascii_lowercase();
                filled += run;
                at += run;
                continue;
            }
            let letter = haystack[at..]
                .chars()
                .next()
                .expect("at is inside the haystack, on a character boundary");
            // The only character `to_lowercase` reads in context is the
            // capital sigma, which ends a word as `ς` and stands elsewhere
            // as `σ`. A text with one is lower-cased whole, so that both
            // give the same answer.
            if letter == 'Σ' {
                return haystack.to_lowercase().contains(&self.folded);
            }
            for lower in letter.to_lowercase() {
                filled += lower.encode_utf8(&mut window[filled..]).len();
            }
            at += letter.len_utf8();
        }
        memchr::memmem::find(&window[..filled], needle).is_some()
    }

    /// Whether the needle runs across the `=` that is shown between a
    /// field's key and its value: some `=` of the needle has the end of
    /// `key` before it and the start of `value` after it.
    fn spans(&self, key: &str, value: &str) -> bool {
        if !self.has_equals {
            return false;
        }
        self.folded.match_indices('=').any(|(at, _)| {
            let (left, right) = (&self.folded[..at], &self.folded[at + 1..]);
            self.ends(key, left) && self.starts(value, right)
        })
    }

    fn ends(&self, text: &str, tail: &str) -> bool {
        if self.ascii {
            text.len() >= tail.len()
                && text.as_bytes()[text.len() - tail.len()..].eq_ignore_ascii_case(tail.as_bytes())
        } else {
            text.to_lowercase().ends_with(tail)
        }
    }

    fn starts(&self, text: &str, head: &str) -> bool {
        if self.ascii {
            text.len() >= head.len()
                && text.as_bytes()[..head.len()].eq_ignore_ascii_case(head.as_bytes())
        } else {
            text.to_lowercase().starts_with(head)
        }
    }
}

/// Case-insensitive substring search for an ASCII needle that is already
/// lower case. Allocates nothing.
///
/// Working on bytes is exact: every byte of a multi-byte UTF-8 character
/// is at least 0x80, so an ASCII needle never matches inside one.
fn contains_ascii_folded(haystack: &[u8], needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else {
        return true;
    };
    let Some(last_start) = haystack.len().checked_sub(needle.len()) else {
        return false;
    };
    let upper = first.to_ascii_uppercase();
    // Only the starts where the whole needle still fits are searched.
    let starts = &haystack[..=last_start];
    let mut from = 0;
    // `memchr2` jumps to the next byte that is the first letter in either
    // case, so the rest of the needle is compared only there.
    while let Some(found) = memchr::memchr2(first, upper, &starts[from..]) {
        let at = from + found;
        if haystack[at + 1..at + needle.len()].eq_ignore_ascii_case(rest) {
            return true;
        }
        from = at + 1;
    }
    false
}

// =========================================================
// Narrowing while typing
// =========================================================

/// How the list a window keeps relates to the filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// The items that pass the filters.
    Exact,
    /// The items that passed before the text was extended: a superset of
    /// what passes now, in which every item that passes now is held.
    Wider,
    /// Anything else, or not known.
    Unknown,
}

/// What a filtered list holds, compared with the filters as they are now.
///
/// While the user types, each key press usually extends the text, which
/// only removes items. A list that knows this checks the items it shows
/// against the new text instead of every item it could show. The owner of
/// the list reports each change of the filters here and calls
/// [`refilter`](Narrowing::refilter) when the list has to catch up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Narrowing {
    state: State,
}

impl Default for Narrowing {
    /// The state of a list that is empty and filtered by nothing.
    fn default() -> Self {
        Self {
            state: State::Exact,
        }
    }
}

impl Narrowing {
    /// Records that the search text went from `old` to `new`. The list
    /// stays serviceable only when the new text holds the old one, or is
    /// the first, and the list was not already out of date.
    pub fn needle_changed(&mut self, old: Option<&CaselessNeedle>, new: Option<&CaselessNeedle>) {
        let extends = match (new, old) {
            (Some(new), Some(old)) => new.narrows(old),
            (Some(_), None) => true,
            (None, _) => false,
        };
        self.state = if extends && self.state != State::Unknown {
            State::Wider
        } else {
            State::Unknown
        };
    }

    /// Records that the items changed under the list: a batch arrived or
    /// the oldest were evicted. The items are judged by the filters as they
    /// are, which a list that has not caught up with them cannot take, so
    /// only an exact list stays so.
    pub fn items_changed(&mut self) {
        if self.state != State::Exact {
            self.state = State::Unknown;
        }
    }

    /// Records a change of the filters that can add items as well as
    /// remove them, or that the list was emptied. The next
    /// [`refilter`](Narrowing::refilter) reads every item.
    pub fn invalidate(&mut self) {
        self.state = State::Unknown;
    }

    /// Brings `shown`, the list of the items that pass, up to the filters.
    ///
    /// `shown` has to be what the owner and the last call of this method
    /// left it as, with every change of the items applied to it. When the
    /// only change since is a text that extends the one before, every item
    /// that passes now is in `shown` already, so `shown` is checked against
    /// `passes` and `all` is not read. Any other change, or two changes
    /// before this call, replaces `shown` by the items of `all` that pass.
    pub fn refilter<'a, T: Clone + 'a>(
        &mut self,
        all: impl Iterator<Item = &'a T>,
        shown: &mut VecDeque<T>,
        mut passes: impl FnMut(&T) -> bool,
    ) {
        if self.state == State::Wider {
            shown.retain(|item| passes(item));
        } else {
            *shown = all.filter(|item| passes(item)).cloned().collect();
        }
        self.state = State::Exact;
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
