// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The items of a list or grid: rows built already, or a source that
//! builds the rows of the range it is asked for.
//!
//! A view hands a long collection over as a source, so one call of `view`
//! builds no row: the excerpt cut asks the source for the rows it sends
//! and nothing else. A source builds rows only where a caller asks for
//! them by name ([`RowSource::into_range`], [`RowSource::into_rows`],
//! [`RowSource::find`], [`RowSource::build_all`]); reading the rows that
//! are built ([`RowSource::built`]) never builds any. On the wire a
//! collection is the list of its rows, and the host only ever holds built
//! rows, which it decodes.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use serde::de::{Deserialize, Deserializer};
use serde::ser::{Serialize, Serializer};

/// How many rows a source builds at a time while [`RowSource::find`]
/// looks for one: a find costs about as many rows as stand before the
/// match, rounded up to this.
const FIND_CHUNK: usize = 256;

/// What builds the rows of a range.
type Build<N> = dyn Fn(Range<usize>) -> Vec<N> + Send + Sync;

/// The rows of a list or the cells of a grid.
///
/// `RowSource::new(total, |range| rows)` builds rows only for the ranges
/// asked of it; a `Vec` of rows converts into one with `From`. The excerpt
/// cut reads a source through [`RowSource::into_range`] and
/// [`RowSource::find`], so a view call builds only the rows it sends.
pub struct RowSource<N> {
    rows: Rows<N>,
}

enum Rows<N> {
    Built(Vec<N>),
    Source { total: usize, build: Arc<Build<N>> },
}

impl<N> RowSource<N> {
    /// `total` rows, of which `build` makes the ones of the range it is
    /// given, one row per index in order. Ranges lie within `0..total`; a
    /// longer answer is cut to the range.
    ///
    /// ```
    /// # use std::sync::Arc;
    /// # use torchsnap_ui_kit::{Primitive, RowSource};
    /// # use torchsnap_ui_kit::primitives::TextProps;
    /// # fn history_row(entry: &String) -> Primitive<String> {
    /// #     Primitive::from(TextProps::default())
    /// # }
    /// let entries: Arc<Vec<String>> = Arc::new(vec!["2 + 2".into(), "sqrt(144)".into()]);
    /// let shared = Arc::clone(&entries);
    /// let rows = RowSource::new(entries.len(), move |range| {
    ///     shared[range].iter().map(history_row).collect()
    /// });
    /// assert_eq!(rows.len(), 2);
    /// ```
    pub fn new(
        total: usize,
        build: impl Fn(Range<usize>) -> Vec<N> + Send + Sync + 'static,
    ) -> Self {
        RowSource {
            rows: Rows::Source {
                total,
                build: Arc::new(build),
            },
        }
    }

    /// The rows of the whole collection. A source builds none for it.
    pub fn len(&self) -> usize {
        match &self.rows {
            Rows::Built(rows) => rows.len(),
            Rows::Source { total, .. } => *total,
        }
    }

    /// The rows of the whole collection as the wire counts them, which
    /// holds a `u32`: more than that saturate, far over what any host takes.
    pub fn len_u32(&self) -> u32 {
        u32::try_from(self.len()).unwrap_or(u32::MAX)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the rows come from a source rather than being built
    /// already.
    pub fn is_source(&self) -> bool {
        matches!(self.rows, Rows::Source { .. })
    }

    /// The rows that are built: every row of built rows, none of a source.
    /// Nothing is built for it. The host's trees and every tree after the
    /// excerpt cut hold built rows only.
    pub fn built(&self) -> &[N] {
        match &self.rows {
            Rows::Built(rows) => rows,
            Rows::Source { .. } => &[],
        }
    }

    /// Every row in a new `Vec`: built rows copied, or every row a source
    /// builds.
    pub fn build_all(&self) -> Vec<N>
    where
        N: Clone,
    {
        match &self.rows {
            Rows::Built(rows) => rows.clone(),
            Rows::Source { total, build } => build_range(&**build, 0..*total),
        }
    }

    /// The rows of `range`, clamped to the collection: moved out of built
    /// rows, or built by the source. An empty range asks the source
    /// nothing.
    pub fn into_range(self, range: Range<usize>) -> Vec<N> {
        let end = range.end.min(self.len());
        let start = range.start.min(end);
        match self.rows {
            Rows::Built(mut rows) => {
                rows.truncate(end);
                rows.split_off(start)
            }
            Rows::Source { build, .. } => build_range(&*build, start..end),
        }
    }

    /// The collection as a window over its rows that grows by the rows a
    /// reader asks for, so a reader that does not know how many rows it
    /// needs builds them a few at a time. Built rows are all in the window
    /// from the start.
    pub fn into_window(self) -> RowWindow<N> {
        match self.rows {
            Rows::Built(rows) => RowWindow {
                total: rows.len(),
                build: None,
                start: 0,
                rows,
            },
            Rows::Source { total, build } => RowWindow {
                total,
                build: Some(build),
                start: 0,
                rows: Vec::new(),
            },
        }
    }

    /// Every row: the built ones, or all a source builds.
    pub fn into_rows(self) -> Vec<N> {
        let len = self.len();
        self.into_range(0..len)
    }

    /// The index of the first row `matches` holds for. A source builds
    /// its rows 256 at a time for it and keeps none, so a find
    /// costs as many rows as stand before the match, and all of them when
    /// none matches.
    pub fn find(&self, mut matches: impl FnMut(&N) -> bool) -> Option<usize> {
        let (total, build) = match &self.rows {
            Rows::Built(rows) => return rows.iter().position(matches),
            Rows::Source { total, build } => (*total, build),
        };
        (0..total).step_by(FIND_CHUNK).find_map(|start| {
            let end = (start + FIND_CHUNK).min(total);
            build_range(&**build, start..end)
                .iter()
                .position(&mut matches)
                .map(|place| start + place)
        })
    }

    /// Calls `read` with every row: built rows as they are, a source's
    /// built for the call and dropped after it. For what turns a whole
    /// tree into another, writing it or converting its commands, which
    /// needs every row; after the cut a tree holds no source.
    pub(crate) fn read_all<R>(&self, read: impl FnOnce(&[N]) -> R) -> R {
        match &self.rows {
            Rows::Built(rows) => read(rows),
            Rows::Source { total, build } => read(&build_range(&**build, 0..*total)),
        }
    }
}

/// The rows of a collection built so far, one run of neighbours, and what
/// builds the others.
///
/// The excerpt cut needs the nodes of a row before it knows whether the row
/// fits its budget, and a source tells them only by building the row. The
/// cut therefore reaches for the rows it expects to need
/// ([`RowWindow::reach`]), reads them ([`RowWindow::get`]) and takes the
/// ones it keeps ([`RowWindow::into_range`]). A row built is held, so
/// reaching for it again builds nothing.
pub struct RowWindow<N> {
    total: usize,
    /// The source's builder; none for built rows, which are all held.
    build: Option<Arc<Build<N>>>,
    /// The index of the first held row.
    start: usize,
    rows: Vec<N>,
}

impl<N> RowWindow<N> {
    /// The rows of the whole collection.
    pub fn total(&self) -> usize {
        self.total
    }

    /// The row at `index` of the collection, when it is held.
    pub fn get(&self, index: usize) -> Option<&N> {
        self.rows.get(index.checked_sub(self.start)?)
    }

    /// Builds the rows of `range`, clamped to the collection, that are not
    /// held. A range that touches or overlaps the held rows grows the
    /// window; one that lies apart from them replaces it, as the window
    /// holds one run of neighbours. Built rows are all held already.
    pub fn reach(&mut self, range: Range<usize>) {
        let Some(build) = self.build.clone() else {
            return;
        };
        let end = range.end.min(self.total);
        let start = range.start.min(end);
        let held = self.start..self.start + self.rows.len();
        if start > held.end || end < held.start || self.rows.is_empty() {
            self.rows = build_range(&*build, start..end);
            self.start = start;
            return;
        }
        if start < held.start {
            let before = build_range(&*build, start..held.start);
            self.rows.splice(0..0, before);
            self.start = start;
        }
        if end > held.end {
            let after = build_range(&*build, held.end..end);
            self.rows.extend(after);
        }
    }

    /// The held rows of `range`, moved out.
    pub fn into_range(mut self, range: Range<usize>) -> Vec<N> {
        let held_end = self.start + self.rows.len();
        let end = range.end.clamp(self.start, held_end) - self.start;
        let start = range.start.clamp(self.start, held_end) - self.start;
        self.rows.truncate(end);
        self.rows.split_off(start)
    }
}

/// The rows `build` makes for `range`, no more than the range holds.
fn build_range<N>(build: &Build<N>, range: Range<usize>) -> Vec<N> {
    if range.is_empty() {
        return Vec::new();
    }
    let len = range.len();
    let mut rows = build(range);
    rows.truncate(len);
    rows
}

/// No rows.
impl<N> Default for RowSource<N> {
    fn default() -> Self {
        RowSource {
            rows: Rows::Built(Vec::new()),
        }
    }
}

impl<N> From<Vec<N>> for RowSource<N> {
    fn from(rows: Vec<N>) -> Self {
        RowSource {
            rows: Rows::Built(rows),
        }
    }
}

impl<N> FromIterator<N> for RowSource<N> {
    fn from_iter<I: IntoIterator<Item = N>>(rows: I) -> Self {
        RowSource::from(rows.into_iter().collect::<Vec<N>>())
    }
}

impl<N: Clone> Clone for RowSource<N> {
    fn clone(&self) -> Self {
        let rows = match &self.rows {
            Rows::Built(rows) => Rows::Built(rows.clone()),
            Rows::Source { total, build } => Rows::Source {
                total: *total,
                build: Arc::clone(build),
            },
        };
        RowSource { rows }
    }
}

/// The total and whether the rows are built; built rows print too, a
/// source builds nothing for it.
impl<N: fmt::Debug> fmt::Debug for RowSource<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = f.debug_struct("RowSource");
        out.field("total", &self.len());
        match &self.rows {
            Rows::Built(rows) => out.field("built", &true).field("rows", rows).finish(),
            Rows::Source { .. } => out.field("built", &false).finish_non_exhaustive(),
        }
    }
}

/// Built rows are equal when their rows are. A source equals only a copy
/// of itself (the same builder and total): comparing builds nothing, so a
/// test that compares a source's rows builds them first, with
/// [`RowSource::build_all`].
impl<N: PartialEq> PartialEq for RowSource<N> {
    fn eq(&self, other: &Self) -> bool {
        match (&self.rows, &other.rows) {
            (Rows::Built(rows), Rows::Built(other)) => rows == other,
            (
                Rows::Source { total, build },
                Rows::Source {
                    total: other_total,
                    build: other_build,
                },
            ) => total == other_total && Arc::ptr_eq(build, other_build),
            _ => false,
        }
    }
}

/// On the wire a collection is the list of its rows. Writing a source
/// builds every row; the trees the SDK writes hold built rows only.
impl<N: Serialize> Serialize for RowSource<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.read_all(|rows| rows.serialize(serializer))
    }
}

impl<'de, N: Deserialize<'de>> Deserialize<'de> for RowSource<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::<N>::deserialize(deserializer).map(RowSource::from)
    }
}

#[cfg(test)]
#[path = "row_source_tests.rs"]
mod tests;
