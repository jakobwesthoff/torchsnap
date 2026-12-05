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
}

impl Needle {
    /// `None` for empty text, which filters nothing.
    pub fn new(text: &str) -> Option<Self> {
        if text.is_empty() {
            return None;
        }
        let folded = text.to_lowercase();
        let ascii = folded.is_ascii();
        Some(Self { folded, ascii })
    }

    /// The needle in lower case.
    pub fn as_str(&self) -> &str {
        &self.folded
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
    let mut at = 0;
    while at <= last_start {
        let byte = haystack[at];
        if (byte == first || byte == upper)
            && haystack[at + 1..at + needle.len()].eq_ignore_ascii_case(rest)
        {
            return true;
        }
        at += 1;
    }
    false
}

#[cfg(test)]
#[path = "needle_tests.rs"]
mod tests;
