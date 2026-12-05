// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The text a user typed into the console's filter, folded to lower case
//! once so that searching a record allocates nothing (see
//! [`Record::matches`](super::Record::matches)).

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

/// What the user typed into the filter, folded to lower case once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Needle {
    folded: String,
    /// An ASCII needle takes the byte search; anything else (`ä`, `ß`)
    /// takes the one that lower-cases the searched text as it goes.
    ascii: bool,
    /// Whether the needle can occur in what each [`Printed`] kind prints,
    /// indexed by [`Printed::index`].
    occurs_in: [bool; Printed::ALL.len()],
}

/// The kinds of value whose printed form the filter has to format before
/// it can search it. Text is searched as it is and needs no kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Printed {
    Int,
    Float,
    Flag,
    Duration,
}

impl Printed {
    pub(super) const ALL: [Printed; 4] = [Self::Int, Self::Float, Self::Flag, Self::Duration];

    fn index(self) -> usize {
        self as usize
    }

    /// Whether `text` (lower case) can be a piece of what this kind
    /// prints, anywhere in it.
    ///
    /// For the kinds that print digits the test is on the characters
    /// alone, so it is a superset of what can occur: it never skips a
    /// needle that occurs, and a needle such as `4-2` formats a value
    /// it does not occur in. A flag prints one of two words, so its test
    /// is exact.
    fn can_contain(self, text: &str) -> bool {
        match self {
            Self::Flag => "true".contains(text) || "false".contains(text),
            _ => text.chars().all(|c| self.prints(c)),
        }
    }

    /// Whether `text` (lower case) can be the start of what this kind
    /// prints.
    fn can_start(self, text: &str) -> bool {
        match self {
            Self::Flag => "true".starts_with(text) || "false".starts_with(text),
            _ => text.chars().all(|c| self.prints(c)),
        }
    }

    /// Whether `c` (lower case) is in the characters a value of this
    /// kind prints: `i64`'s `Display` for `Int`, `f64`'s (`inf`, `NaN`,
    /// never an exponent) for `Float` and `write_duration`'s for
    /// `Duration`. A `Flag` is handled by its two words.
    fn prints(self, c: char) -> bool {
        match self {
            Self::Int => c.is_ascii_digit() || c == '-',
            Self::Float => c.is_ascii_digit() || matches!(c, '-' | '.' | 'i' | 'n' | 'f' | 'a'),
            Self::Duration => c.is_ascii_digit() || matches!(c, '.' | ' ' | 'u' | 'm' | 's'),
            Self::Flag => false,
        }
    }
}

impl Needle {
    /// `None` for empty text, which filters nothing.
    pub fn new(text: &str) -> Option<Self> {
        if text.is_empty() {
            return None;
        }
        let folded = text.to_lowercase();
        let ascii = folded.is_ascii();
        let occurs_in = Printed::ALL.map(|kind| Self::occurs_in_kind(&folded, kind));
        Some(Self {
            folded,
            ascii,
            occurs_in,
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
    pub(super) fn narrows(&self, earlier: &Needle) -> bool {
        (self.ascii || !earlier.ascii) && self.folded.contains(&earlier.folded)
    }

    /// Whether the filter has to format a value of this kind to test the
    /// needle against it. When not, searching the empty text in its place
    /// gives the same answer: the needle is in no value of the kind, and
    /// it spans the `=` before one only with an empty part after the `=`.
    pub(super) fn can_occur_in(&self, kind: Printed) -> bool {
        self.occurs_in[kind.index()]
    }

    fn occurs_in_kind(folded: &str, kind: Printed) -> bool {
        kind.can_contain(folded)
            || folded.match_indices('=').any(|(at, _)| {
                let after = &folded[at + 1..];
                !after.is_empty() && kind.can_start(after)
            })
    }

    /// Whether `haystack` contains the needle, ignoring case.
    pub(super) fn found_in(&self, haystack: &str) -> bool {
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

    /// Whether the needle runs across the `=` that the row shows between a
    /// field's key and its value: some `=` of the needle has the end of
    /// `key` before it and the start of `value` after it.
    pub(super) fn spans(&self, key: &str, value: &str) -> bool {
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

#[cfg(test)]
#[path = "needle_tests.rs"]
mod tests;
