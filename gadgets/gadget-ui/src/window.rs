// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window of a collection: which part of a long list one tree
//! carries.
//!
//! A view returns its whole list from `view`. The caller of `view` (the
//! SDK for a WASM gadget, core for a native one) installs the host's
//! request with [`scope`] around the call, and the collection builds only
//! the items of that window when it turns into a node. A list short
//! enough to send whole goes whole.

use std::cell::RefCell;

use crate::node::{Kind, Node};
use torchsnap_ui_kit::Key;

/// The most items a list sends whole: one of at most this many items
/// whose nodes stay under [`WHOLE_NODES`] crosses as it is.
pub const WHOLE_ITEMS: u32 = 300;

/// A list sent whole has fewer nodes than this.
pub const WHOLE_NODES: u32 = 1_000;

/// The most nodes the items of one window take, unless the caller sets a
/// lower budget.
pub const WINDOW_NODES: u32 = 1_000;

/// The most items one window holds: the validator's cap of a list.
pub const WINDOW_ITEMS: u32 = crate::limits::LIST_ITEMS as u32;

/// How many items a window holds when no host asked for one.
pub const DEFAULT_COUNT: u32 = 50;

/// What the host asks of the collection in one call of `view`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowRequest {
    /// The first item the host wants, counted over the whole list.
    pub start: u32,
    /// How many items from there; at most [`WINDOW_ITEMS`] are built.
    pub count: u32,
    /// The key the host has selected. The tree answers its index; it never
    /// moves the window.
    pub selected: Option<Key>,
    /// The key of a `select` effect of this call. The window centres on
    /// it when the list holds it.
    pub select: Option<Key>,
    /// The query changed in this call: the window starts at the top and
    /// the host's selected key no longer counts.
    pub query_changed: bool,
    /// The view opens: the window centres on `selected`, the key the
    /// host remembered for this view, or starts at `start` without it.
    pub opening: bool,
    /// The most nodes the window's items may take.
    pub node_budget: u32,
    /// The query the view shows. A matcher list too long to go whole is
    /// filtered by it before the window is cut.
    pub query: String,
}

impl Default for WindowRequest {
    /// The request of a call without a host, as in an author's test: the
    /// first items from the top.
    fn default() -> Self {
        Self {
            start: 0,
            count: DEFAULT_COUNT,
            selected: None,
            select: None,
            query_changed: false,
            opening: false,
            node_budget: WINDOW_NODES,
            query: String::new(),
        }
    }
}

thread_local! {
    static REQUEST: RefCell<Option<WindowRequest>> = const { RefCell::new(None) };
    static MEMO: RefCell<Option<FilterMemo>> = const { RefCell::new(None) };
}

/// Run `view` with `request` as the window every collection it builds
/// answers. A nested scope replaces the outer one for its duration.
pub fn scope<R>(request: WindowRequest, view: impl FnOnce() -> R) -> R {
    let outer = REQUEST.with(|current| current.replace(Some(request)));
    // Put the outer request back even when `view` panics, so a test that
    // catches the panic does not leak its window into the next one.
    struct Restore(Option<Option<WindowRequest>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some(outer) = self.0.take() {
                REQUEST.with(|current| *current.borrow_mut() = outer);
            }
        }
    }
    let _restore = Restore(Some(outer));
    view()
}

/// [`scope`] with a session's memo of what its long matcher list's filter
/// found. A call under the query and over the list the memo holds builds
/// only the items of its window; another query or a list with other keys
/// runs the matcher again and replaces the memo.
pub fn scope_with_memo<R>(
    request: WindowRequest,
    memo: &mut FilterMemo,
    view: impl FnOnce() -> R,
) -> R {
    let outer = MEMO.with(|current| current.replace(Some(std::mem::take(memo))));
    // Give the memo back even when `view` panics, as `scope` does with
    // the request.
    struct Restore<'m> {
        memo: &'m mut FilterMemo,
        outer: Option<Option<FilterMemo>>,
    }
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            if let Some(outer) = self.outer.take() {
                *self.memo = MEMO
                    .with(|current| current.replace(outer))
                    .unwrap_or_default();
            }
        }
    }
    let _restore = Restore {
        memo,
        outer: Some(outer),
    };
    scope(request, view)
}

/// What a long matcher list's filter found under one query over one list,
/// which a session keeps between its calls (see [`scope_with_memo`]). It
/// answers while the query, the list's keys and the texts the matcher
/// reads stay the same. A pure window move then costs a scan of the keys;
/// any other call a build of every item and a hash of its texts, not a run
/// of the matcher.
#[derive(Debug, Default)]
pub struct FilterMemo {
    kept: Option<Filtered>,
    view_unchanged: bool,
}

impl FilterMemo {
    /// Whether no event reached the view since the memo's last call, as
    /// for a call that only moves the window. The view's model is then the
    /// same, so its list's texts are too and only its keys are checked.
    /// The caller sets it before every call.
    pub fn set_view_unchanged(&mut self, unchanged: bool) {
        self.view_unchanged = unchanged;
    }
}

/// One filter's result: the matches in the order shown, by their index in
/// the unfiltered list, with their highlights as the wire counts them.
#[derive(Debug, Clone)]
pub(crate) struct Filtered {
    pub(crate) query: String,
    /// A hash over the list's keys and section table.
    pub(crate) identity: u64,
    /// A hash over the title, subtitle and keywords of every item, as the
    /// gadget gave them.
    pub(crate) texts: u64,
    pub(crate) hits: std::sync::Arc<[Hit]>,
    pub(crate) sections: Vec<crate::node::SectionStart>,
    pub(crate) no_matches: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Hit {
    pub(crate) source: u32,
    pub(crate) title: Vec<u32>,
    pub(crate) subtitle: Vec<u32>,
}

/// The memo's result for `query` over the list of `identity`, if it holds
/// one, and whether the view is unchanged since. Outside
/// [`scope_with_memo`] there is none.
pub(crate) fn memo_for(query: &str, identity: u64) -> Option<(Filtered, bool)> {
    MEMO.with(|current| {
        let current = current.borrow();
        let memo = current.as_ref()?;
        let kept = memo.kept.as_ref()?;
        (kept.query == query && kept.identity == identity)
            .then(|| (kept.clone(), memo.view_unchanged))
    })
}

/// Keep `filtered` in the memo of the scope in force, if any.
pub(crate) fn remember(filtered: Filtered) {
    MEMO.with(|current| {
        if let Some(memo) = current.borrow_mut().as_mut() {
            memo.kept = Some(filtered);
        }
    });
}

/// The request in force, or `None` outside any scope.
pub(crate) fn current() -> Option<WindowRequest> {
    REQUEST.with(|current| current.borrow().clone())
}

/// Whether `node` holds a long list that turned into a node outside
/// [`scope`], such as one built in `update` and shown by `view`. Such a
/// list shows its first items whatever the host asks for. A collection
/// stands only in vertical stacks and a split's first pane, so the walk
/// looks there.
pub fn built_outside_scope<M>(node: &Node<M>) -> bool {
    match node.kind() {
        Kind::Collection(collection) => collection.unscoped,
        Kind::Stack(stack) => stack.children.iter().any(built_outside_scope),
        Kind::Split(split) => built_outside_scope(&split.first),
        _ => false,
    }
}

// =========================================================
// Key scans
// =========================================================

/// The longest key the host accepts, in bytes after cleaning.
const KEY_BYTES: usize = 128;

/// `raw` as the host compares it: the key after `clean`, or `None` for a
/// key the validator would refuse. A key of printable ASCII cleans to
/// itself, so it is compared as it is and `clean` never runs for the
/// usual list of plain ids.
fn comparable_key<'a>(
    raw: &'a str,
    clean: &impl Fn(&str) -> String,
) -> Option<std::borrow::Cow<'a, str>> {
    if raw.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
        // The only blank printable ASCII character is the space.
        let usable = raw.len() <= KEY_BYTES && raw.bytes().any(|byte| byte != b' ');
        return usable.then_some(std::borrow::Cow::Borrowed(raw));
    }
    let key = clean(raw);
    let usable =
        !key.is_empty() && key.len() <= KEY_BYTES && !torchsnap_ui_kit::text::is_blank(&key);
    usable.then_some(std::borrow::Cow::Owned(key))
}

/// The index of the first of `count` keys that equals `wanted` after
/// cleaning.
pub(crate) fn find_key<'k>(
    wanted: &str,
    count: u32,
    key_at: impl Fn(u32) -> std::borrow::Cow<'k, str>,
) -> Option<u32> {
    find_key_with(wanted, count, key_at, torchsnap_ui_kit::text::clean_text)
}

/// [`find_key`] with the cleaner given, so a test can count the keys that
/// reach it.
pub(crate) fn find_key_with<'k>(
    wanted: &str,
    count: u32,
    key_at: impl Fn(u32) -> std::borrow::Cow<'k, str>,
    clean: impl Fn(&str) -> String,
) -> Option<u32> {
    let wanted = comparable_key(wanted, &clean)?;
    (0..count)
        .find(|&index| comparable_key(&key_at(index), &clean).is_some_and(|key| key == wanted))
}
