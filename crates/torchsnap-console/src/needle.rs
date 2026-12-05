// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The text a user typed into the console's filter, folded to lower case
//! once so that searching a record allocates nothing (see
//! [`Record::matches`](super::Record::matches)).

/// What the user typed into the filter, folded to lower case once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Needle {
    folded: String,
    /// An ASCII needle takes the byte search; anything else (`ä`, `ß`)
    /// takes the one that lower-cases the searched text.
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
            haystack.to_lowercase().contains(&self.folded)
        }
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
