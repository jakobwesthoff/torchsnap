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

use torchsnap_gadget_ui::limits::TREE_NODES;
use torchsnap_gadget_ui::model::{Node, TreeJson};
use torchsnap_gadget_ui_host::model::{
    Caps, RefusalKind, ValidNode, validate_catalog, validate_inline, validate_results,
    validate_stats, validate_view,
};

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

fn view_kind(tree: &TreeJson) -> Option<RefusalKind> {
    validate_view(tree, &Caps::HOST)
        .err()
        .map(|refusal| refusal.kind)
}
fn inline_kind(tree: &TreeJson) -> Option<RefusalKind> {
    validate_inline(tree, &Caps::HOST)
        .err()
        .map(|refusal| refusal.kind)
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
fn stats_kind(tree: &TreeJson) -> Option<RefusalKind> {
    validate_stats(tree, &Caps::HOST)
        .err()
        .map(|refusal| refusal.kind)
}

/// What a refusal by the pre-scan may take: the scan keeps nothing, so a
/// few buffers and the refusal's text are all there is.
const SCAN_BOUND: usize = 64 * 1024;

const DIVIDER: &str = r#"{"kind":{"ts.divider":{}}}"#;

fn stack_of_dividers(count: usize) -> String {
    format!(
        r#"{{"kind":{{"ts.stack":{{"children":[{}]}}}}}}"#,
        vec![DIVIDER; count].join(",")
    )
}

/// Half a million dividers is 13 MB of text, under the byte cap, and
/// 250 times the node limit.
const MANY: usize = 500_000;

#[test]
fn a_view_of_500_000_objects_is_refused_before_it_is_built() {
    refused_within(
        RefusalKind::TooManyNodes,
        SCAN_BOUND,
        stack_of_dividers(MANY),
        view_kind,
    );
}

#[test]
fn an_inline_of_500_000_objects_is_refused_before_it_is_built() {
    let text = format!(
        r#"{{"inline":{{"key":"k","title":"T","content":{}}}}}"#,
        stack_of_dividers(MANY)
    );
    refused_within(RefusalKind::TooManyNodes, SCAN_BOUND, text, inline_kind);
}

#[test]
fn a_stats_tree_of_500_000_objects_is_refused_before_it_is_built() {
    refused_within(
        RefusalKind::TooManyNodes,
        SCAN_BOUND,
        stack_of_dividers(MANY),
        stats_kind,
    );
}

fn many_rows() -> String {
    let row = r#"{"item":{"key":"a","title":"A"}}"#;
    format!(r#"{{"items":[{}]}}"#, vec![row; 300_000].join(","))
}

#[test]
fn results_of_300_000_rows_are_refused_before_they_are_built() {
    refused_within(
        RefusalKind::TooManyNodes,
        SCAN_BOUND,
        many_rows(),
        results_kind,
    );
}

#[test]
fn a_catalog_of_300_000_rows_is_refused_before_it_is_built() {
    refused_within(
        RefusalKind::TooManyNodes,
        SCAN_BOUND,
        many_rows(),
        catalog_kind,
    );
}

/// One row whose list `field` holds three million elements.
fn one_row_with_a_long_list(field: &str, element: &str) -> String {
    format!(
        r#"{{"kind":{{"ts.collection":{{"label":"l","total":1,"layout":{{"rows":{{}}}},"items":[{{"key":"a","title":"A","{field}":[{}]}}]}}}}}}"#,
        vec![element; 3_000_000].join(",")
    )
}

#[test]
fn a_list_of_integers_is_refused_before_it_is_built() {
    refused_within(
        RefusalKind::TooManyListElements,
        SCAN_BOUND,
        one_row_with_a_long_list("title-highlights", "0"),
        view_kind,
    );
}

#[test]
fn a_list_of_empty_strings_is_refused_before_it_is_built() {
    refused_within(
        RefusalKind::TooManyListElements,
        SCAN_BOUND,
        one_row_with_a_long_list("keywords", r#""""#),
        view_kind,
    );
}

#[test]
fn a_list_in_a_field_the_types_do_not_know_is_counted_too() {
    refused_within(
        RefusalKind::TooManyListElements,
        SCAN_BOUND,
        one_row_with_a_long_list("junk", "0"),
        view_kind,
    );
}

#[test]
fn a_long_text_in_a_field_the_types_do_not_know_costs_no_copy() {
    let junk = "x".repeat(10 * 1024 * 1024);
    let text = format!(r#"{{"kind":{{"ts.text":{{"text":"hi","junk":"{junk}"}}}}}}"#);
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let tree = TreeJson::from(text);
                let (result, peak) = peak_of(|| validate_view(&tree, &Caps::HOST).map(|_| ()));
                result.expect("a field the types do not know is ignored");
                assert!(peak <= SCAN_BOUND, "peak {peak} bytes");
            })
            .join()
            .expect("the case thread does not panic");
    });
}

#[test]
fn a_tree_at_the_node_limit_takes_memory_in_proportion_to_its_nodes() {
    // The typed tree and the checked tree, each node once, and a copy of
    // the text for the parser's buffers.
    let per_node = std::mem::size_of::<Node<String>>()
        + std::mem::size_of::<ValidNode<torchsnap_gadget_ui::Icon>>();
    let text = stack_of_dividers(TREE_NODES - 1);
    let bound = 2 * TREE_NODES * per_node + 2 * text.len() + SCAN_BOUND;
    eprintln!(
        "size_of Node<String> {}, ValidNode {}, text {} bytes, bound {bound}",
        std::mem::size_of::<Node<String>>(),
        std::mem::size_of::<ValidNode<torchsnap_gadget_ui::Icon>>(),
        text.len()
    );
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let tree = TreeJson::from(text);
                let (result, peak) = peak_of(|| validate_view(&tree, &Caps::HOST).map(|_| ()));
                result.expect("a tree at the node limit is accepted");
                assert!(peak <= bound, "peak {peak} bytes over the bound {bound}");
            })
            .join()
            .expect("the case thread does not panic");
    });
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

/// A stack of 40 000 dividers, behind an unknown field the scan cannot read.
fn dividers_after(unknown: &str) -> String {
    format!(
        r#"{{"x":{unknown},"kind":{{"ts.stack":{{"children":[{}]}}}}}}"#,
        vec![DIVIDER; 40_000].join(",")
    )
}

#[test]
fn an_unknown_field_the_scan_cannot_read_does_not_open_the_decode() {
    for unknown in [
        "1e400".to_owned(),
        r#""\ud800""#.to_owned(),
        format!("{}{}", "[".repeat(129), "]".repeat(129)),
    ] {
        refused_within(
            RefusalKind::Decode,
            SCAN_BOUND,
            dividers_after(&unknown),
            view_kind,
        );
    }
}

/// Forty inlines, each the content of the one before, around one text of
/// 1.9 MiB, which is under the text cap. Each level is three JSON levels,
/// so the 40 and the frame around them stay under the parser's 128.
fn nested_inlines_around_a_long_text() -> String {
    let text = "a".repeat(1_900_000);
    let mut tree = format!(r#"{{"kind":{{"ts.text":{{"text":"{text}"}}}}}}"#);
    for _ in 0..40 {
        tree = format!(r#"{{"kind":{{"ts.inline":{{"key":"a","title":"t","content":{tree}}}}}}}"#);
    }
    format!(r#"{{"inline":{{"key":"k","title":"T","content":{tree}}}}}"#)
}

#[test]
fn nested_inlines_around_a_long_text_are_not_copied_once_each() {
    let text = nested_inlines_around_a_long_text();
    // The text is held once by the decoded tree and a few times more by
    // later passes, not once per level.
    let bound = 6 * text.len();
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let tree = TreeJson::from(text);
                let (_, peak) = peak_of(|| validate_inline(&tree, &Caps::HOST).map(|_| ()));
                assert!(peak <= bound, "peak {peak} bytes over the bound {bound}");
            })
            .join()
            .expect("the case thread does not panic");
    });
}

/// A chain of 30 scrolls, each with a key of 400 000 bytes, then 255
/// stacks of eight dividers: over the node limit, with the keys on the way
/// to the first node past it.
fn a_chain_of_long_keys_before_the_node_limit() -> String {
    let divider = r#"{"kind":{"ts.divider":{}}}"#;
    let stack = format!(
        r#"{{"kind":{{"ts.stack":{{"children":[{}]}}}}}}"#,
        [divider; 8].join(",")
    );
    let stacks = vec![stack; 255].join(",");
    let key = "a".repeat(400_000);
    let mut chain = format!(r#"{{"kind":{{"ts.stack":{{"children":[{stacks}]}}}}}}"#);
    for _ in 0..30 {
        chain = format!(r#"{{"key":"{key}","kind":{{"ts.scroll":{{"child":{chain}}}}}}}"#);
    }
    chain
}

#[test]
fn the_search_for_the_node_past_the_limit_does_not_clean_or_spell_long_keys() {
    let text = a_chain_of_long_keys_before_the_node_limit();
    // The decoded tree holds the keys once; the search holds none.
    let bound = 3 * text.len();
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let tree = TreeJson::from(text);
                let (result, peak) = peak_of(|| view_kind(&tree));
                assert_eq!(result, Some(RefusalKind::TooManyNodes));
                assert!(peak <= bound, "peak {peak} bytes over the bound {bound}");
            })
            .join()
            .expect("the case thread does not panic");
    });
}
