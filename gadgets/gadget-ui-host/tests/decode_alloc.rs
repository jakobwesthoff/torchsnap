// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How much memory the decoder takes for a hostile tree. A gadget writes
//! the text, so a text under the byte cap that makes the host build
//! millions of objects would let one gadget exhaust the host. Each case
//! runs on its own thread with a counting allocator that tracks the peak
//! of that thread's live bytes above the text it was handed.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use torchsnap_gadget_ui::model::TreeJson;
use torchsnap_gadget_ui_host::model::{Caps, RefusalKind, validate_catalog, validate_results};
use torchsnap_gadget_ui_host::{FromWire, Root};
use torchsnap_ui_kit::{InlineTree, Primitive};

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

struct Counting;

fn grow(bytes: isize) {
    // A thread that is being torn down has no counters left to update.
    let _ = LIVE.try_with(|live| {
        live.set(live.get() + bytes);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(live.get())));
    });
}

// SAFETY: every call is forwarded to the system allocator unchanged; the
// counters are thread-local cells that never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grow(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        grow(-(layout.size() as isize));
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        grow(new_size as isize - layout.size() as isize);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The peak of live bytes `work` takes on this thread above what was live
/// before it.
fn peak_of<T>(work: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.with(Cell::get);
    PEAK.with(|peak| peak.set(before));
    let value = work();
    let peak = PEAK.with(Cell::get);
    (value, (peak - before).max(0) as usize)
}

/// A hostile text is refused for `kind`, and the refusal took at most
/// `bound` bytes.
fn refused_within(
    kind: RefusalKind,
    bound: usize,
    text: String,
    check: fn(&TreeJson) -> Option<RefusalKind>,
) {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let tree = TreeJson::from(text);
                let (got, peak) = peak_of(|| check(&tree));
                assert_eq!(got, Some(kind));
                assert!(peak <= bound, "peak {peak} bytes over the bound {bound}");
            })
            .join()
            .expect("the case thread does not panic");
    });
}

fn results_kind(tree: &TreeJson) -> Option<RefusalKind> {
    validate_results(tree, &Caps::HOST)
        .err()
        .map(|refusal| refusal.kind)
}
fn catalog_kind(tree: &TreeJson) -> Option<RefusalKind> {
    validate_catalog(tree, &Caps::HOST)
        .err()
        .map(|refusal| refusal.kind)
}
/// What a refusal by the pre-scan may take: the scan keeps nothing, so a
/// few buffers and the refusal's text are all there is.
const SCAN_BOUND: usize = 64 * 1024;

/// Half a million nodes is 250 times the node limit. As the children of
/// one node their array passes its element bound first.
const MANY: usize = 500_000;

fn many_rows() -> String {
    let row = r#"{"item":{"key":"a","title":"A"}}"#;
    format!(r#"{{"items":[{}]}}"#, vec![row; 300_000].join(","))
}

#[test]
fn results_of_300_000_rows_are_refused_before_they_are_built() {
    // The rows' array passes its element bound before their objects pass
    // theirs.
    refused_within(
        RefusalKind::TooManyListElements,
        SCAN_BOUND,
        many_rows(),
        results_kind,
    );
}

#[test]
fn a_catalog_of_300_000_rows_is_refused_before_it_is_built() {
    refused_within(
        RefusalKind::TooManyListElements,
        SCAN_BOUND,
        many_rows(),
        catalog_kind,
    );
}

#[test]
fn the_counter_sees_what_a_thread_allocates() {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let (_, peak) = peak_of(|| vec![0u8; 1 << 20]);
                assert!(peak >= 1 << 20, "peak {peak} bytes");
            })
            .join()
            .expect("the case thread does not panic");
    });
}

// =========================================================
// Trees of primitives
// =========================================================

fn view_kind(tree: &TreeJson) -> Option<RefusalKind> {
    Primitive::<String>::from_wire(tree, Root::View, &Caps::HOST)
        .err()
        .map(|refusal| refusal.kind)
}
fn stats_kind(tree: &TreeJson) -> Option<RefusalKind> {
    Primitive::<String>::from_wire(tree, Root::Stats, &Caps::HOST)
        .err()
        .map(|refusal| refusal.kind)
}
fn inline_kind(tree: &TreeJson) -> Option<RefusalKind> {
    InlineTree::<String>::from_wire(tree, Root::Inline, &Caps::HOST)
        .err()
        .map(|refusal| refusal.kind)
}

/// A `div` of `count` empty texts.
fn div_of_texts(count: usize) -> String {
    format!(
        r#"{{"div":{{"children":[{}]}}}}"#,
        vec![r#"{"text":{"text":""}}"#; count].join(",")
    )
}

#[test]
fn a_view_of_half_a_million_nodes_is_refused_before_it_is_built() {
    refused_within(
        RefusalKind::TooManyListElements,
        SCAN_BOUND,
        div_of_texts(MANY),
        view_kind,
    );
}

#[test]
fn a_stats_tree_of_half_a_million_nodes_is_refused_before_it_is_built() {
    refused_within(
        RefusalKind::TooManyListElements,
        SCAN_BOUND,
        div_of_texts(MANY),
        stats_kind,
    );
}

#[test]
fn an_inline_view_of_half_a_million_nodes_is_refused_before_it_is_built() {
    let text = format!(
        r#"{{"key":"k","title":"T","content":{}}}"#,
        div_of_texts(MANY)
    );
    refused_within(
        RefusalKind::TooManyListElements,
        SCAN_BOUND,
        text,
        inline_kind,
    );
}
