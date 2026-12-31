// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the host and the SDK's test fake agree on about the clipboard: the
//! formats of a copy, how a list of files is written and which copies wait
//! for whom.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::path::Path;

use crate::images::ImageFormat;
use crate::limits::{MAX_CHANGE_BYTES, MAX_FILE_LIST_BYTES};

const MIB: u64 = 1024 * 1024;

/// The longest name of a picture's type. X11 cannot name a type past 65,535
/// bytes, and no real name comes near this.
const MAX_TYPE_NAME_BYTES: usize = 255;

/// One format the clipboard holds.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ClipFormat {
    Text,
    Files,
    Html,
    Rtf,
    Image(ImageFormat),
}

/// The content of a copy of files: the paths in UTF-8, separated by a NUL
/// byte, which no path holds.
pub fn encode_paths(paths: &[&str]) -> Vec<u8> {
    paths.join("\0").into_bytes()
}

/// The paths of a copy of files, from the content [`encode_paths`] writes.
pub fn decode_paths(bytes: &[u8]) -> Result<Vec<&str>, ContentError> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let paths = std::str::from_utf8(bytes).map_err(|_| ContentError::NotUtf8(ClipFormat::Files))?;
    Ok(paths.split('\0').collect())
}

/// Whether `bytes` are what `format` holds: UTF-8 for the texts, absolute
/// paths for files, any content for a picture, which only must not be empty.
pub fn check(format: &ClipFormat, bytes: &[u8]) -> Result<(), ContentError> {
    match format {
        ClipFormat::Text | ClipFormat::Html | ClipFormat::Rtf => std::str::from_utf8(bytes)
            .map(drop)
            .map_err(|_| ContentError::NotUtf8(format.clone())),
        ClipFormat::Files => decode_paths(bytes)?.into_iter().try_for_each(check_path),
        ClipFormat::Image(ImageFormat::Other(name)) if name.len() > MAX_TYPE_NAME_BYTES => {
            Err(ContentError::TypeNameTooLong)
        }
        ClipFormat::Image(_) if bytes.is_empty() => Err(ContentError::EmptyImage),
        ClipFormat::Image(_) => Ok(()),
    }
}

/// Other apps receive a copied path as a file URL, which takes an absolute
/// one only.
pub fn check_path(path: &str) -> Result<(), ContentError> {
    if Path::new(path).is_absolute() {
        Ok(())
    } else {
        Err(ContentError::RelativePath(path.to_owned()))
    }
}

/// Whether the formats and sizes in bytes of a copy can go on the clipboard: at
/// least one format, each once, all together within [`MAX_CHANGE_BYTES`] and a
/// list of files within [`MAX_FILE_LIST_BYTES`].
pub fn check_list(items: &[(ClipFormat, u64)]) -> Result<(), ContentError> {
    if items.is_empty() {
        return Err(ContentError::NoContent);
    }
    let mut total = 0_u64;
    for (index, (format, bytes)) in items.iter().enumerate() {
        // One content of each kind, so one picture, whatever its format.
        let same_kind = |(earlier, _): &(ClipFormat, u64)| {
            std::mem::discriminant(earlier) == std::mem::discriminant(format)
        };
        if items[..index].iter().any(same_kind) {
            return Err(ContentError::ListedTwice(format.clone()));
        }
        if *format == ClipFormat::Files && *bytes > MAX_FILE_LIST_BYTES {
            return Err(ContentError::FileListTooLarge);
        }
        total = total.saturating_add(*bytes);
    }
    if total > MAX_CHANGE_BYTES {
        return Err(ContentError::TooLarge);
    }
    Ok(())
}

/// Why content cannot go on the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentError {
    /// The content of a text format or of a list of files is not UTF-8.
    NotUtf8(ClipFormat),
    RelativePath(String),
    EmptyImage,
    TypeNameTooLong,
    ListedTwice(ClipFormat),
    TooLarge,
    FileListTooLarge,
    NoContent,
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUtf8(format) => write!(f, "the {} is not UTF-8", format.name()),
            Self::RelativePath(path) => write!(f, "the path {path:?} is not absolute"),
            Self::TypeNameTooLong => write!(
                f,
                "the name of the picture's type is longer than {MAX_TYPE_NAME_BYTES} bytes"
            ),
            Self::EmptyImage => f.write_str("the picture is empty"),
            Self::ListedTwice(format) => {
                write!(f, "the format {} is listed twice", format.name())
            }
            Self::FileListTooLarge => write!(
                f,
                "the list of files is larger than {} MiB",
                MAX_FILE_LIST_BYTES / MIB
            ),
            Self::NoContent => f.write_str("the copy has no content"),
            Self::TooLarge => write!(
                f,
                "the content is larger than {} MiB together",
                MAX_CHANGE_BYTES / MIB
            ),
        }
    }
}

impl std::error::Error for ContentError {}

impl ClipFormat {
    /// The name in the WIT interface.
    fn name(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Html => "html",
            Self::Rtf => "rtf",
            Self::Files => "files",
            Self::Image(_) => "image",
        }
    }
}

/// The copies that wait until a subscriber has had its chance at them. One
/// queue holds them for all subscribers, so a copy several need is held
/// once, and it goes when the last of them is done with it.
///
/// `S` names a subscriber, `T` is the copy.
pub struct CopyQueue<S, T> {
    /// Oldest first.
    waiting: VecDeque<Waiting<S, T>>,
    last_number: u64,
    /// The bytes all waiting copies may have together.
    bound: u64,
}

struct Waiting<S, T> {
    number: u64,
    copy: T,
    bytes: u64,
    needed_by: BTreeSet<S>,
}

/// What [`CopyQueue::push`] did.
pub struct Pushed<S> {
    /// The number of the new copy. Numbers only grow.
    pub number: u64,
    /// For each copy that made room, who had not taken it.
    pub missed_by: Vec<BTreeSet<S>>,
}

impl<S, T> Default for CopyQueue<S, T> {
    fn default() -> Self {
        Self::with_bound(MAX_CHANGE_BYTES)
    }
}

impl<S, T> CopyQueue<S, T> {
    /// A queue whose waiting copies take `bound` bytes together, for a test
    /// that fills one. [`CopyQueue::default`] takes [`MAX_CHANGE_BYTES`].
    pub fn with_bound(bound: u64) -> Self {
        Self {
            waiting: VecDeque::new(),
            last_number: 0,
            bound,
        }
    }
}

impl<S: Ord, T: Clone> CopyQueue<S, T> {
    /// Adds a copy of `bytes` bytes. While all waiting copies together are
    /// over the queue's bound, the oldest goes, never the new one. A copy
    /// that nobody needs is not kept.
    pub fn push(&mut self, copy: T, bytes: u64, needed_by: BTreeSet<S>) -> Pushed<S> {
        self.last_number += 1;
        let number = self.last_number;
        let mut missed_by = Vec::new();
        if !needed_by.is_empty() {
            let mut total = bytes + self.waiting.iter().map(|one| one.bytes).sum::<u64>();
            while total > self.bound
                && let Some(oldest) = self.waiting.pop_front()
            {
                total -= oldest.bytes;
                missed_by.push(oldest.needed_by);
            }
            self.waiting.push_back(Waiting {
                number,
                copy,
                bytes,
                needed_by,
            });
        }
        Pushed { number, missed_by }
    }

    /// How many copies wait.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.waiting.len()
    }

    /// The oldest copy `subscriber` still needs.
    pub fn take(&mut self, subscriber: &S) -> Option<T> {
        let index = self
            .waiting
            .iter()
            .position(|one| one.needed_by.contains(subscriber))?;
        let waiting = &mut self.waiting[index];
        waiting.needed_by.remove(subscriber);
        if waiting.needed_by.is_empty() {
            self.waiting.remove(index).map(|one| one.copy)
        } else {
            Some(waiting.copy.clone())
        }
    }

    /// `subscriber` has had its chance at every copy up to number
    /// `through`.
    pub fn settle(&mut self, subscriber: &S, through: u64) {
        self.waiting.retain_mut(|one| {
            if one.number <= through {
                one.needed_by.remove(subscriber);
            }
            !one.needed_by.is_empty()
        });
    }

    /// `subscriber` left and needs no copy any more.
    pub fn leave(&mut self, subscriber: &S) {
        self.settle(subscriber, u64::MAX);
    }
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
