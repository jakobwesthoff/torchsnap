// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::{Arc, Mutex};

use super::*;
use crate::limits::MAX_SECTIONS;
use torchsnap_ui_kit::components::{Code, List, LongText, code, list, long_text};
use torchsnap_ui_kit::primitives::{ActionableProps, DivProps, ImageProps, Section, TextProps};
use torchsnap_ui_kit::text::{Block, Line};
use torchsnap_ui_kit::{Actions, Primitive};

type Tree = Primitive<String>;

fn line(text: &str) -> Line {
    Line::new(text).expect("a test's line fits")
}

fn text(content: &str) -> Tree {
    Primitive::from(TextProps {
        text: Block::sanitized(content),
        ..TextProps::default()
    })
}

/// A row keyed `key`: an actionable around one text, two nodes.
fn row(key: &str) -> Tree {
    Primitive::from(ActionableProps {
        key: key.to_owned(),
        label: line(key),
        actions: Actions::new().primary("Open", format!("open:{key}")),
        disabled: false,
        query_preview: None,
        child: text(key),
    })
}

/// A list keyed `key` of `count` rows keyed `r0`, `r1`, ….
fn rows(key: &str, count: u32) -> Tree {
    let rows: Vec<Tree> = (0..count).map(|index| row(&format!("r{index}"))).collect();
    list(List::new(key, line(key), rows))
}

fn div(key: Option<&str>, children: Vec<Tree>) -> Tree {
    Primitive::from(DivProps {
        key: key.map(str::to_owned),
        children,
        ..DivProps::default()
    })
}

fn ask(key_path: &str, start: u32, count: u32) -> ExcerptAsk {
    ExcerptAsk {
        start,
        count,
        ..ExcerptAsk::default_for(key_path)
    }
}

fn asking(excerpts: Vec<ExcerptAsk>) -> Asks {
    Asks {
        excerpts,
        ..Asks::default()
    }
}

/// The total, the offset and the keys of the rows of the list at the
/// root, or of the first child of a `div` at the root.
fn kept(tree: &Tree) -> (u32, u32, Vec<String>) {
    let list = match tree {
        Primitive::VirtualList(list) => list,
        Primitive::Div(div) => match &div.children[0] {
            Primitive::VirtualList(list) => list,
            other => panic!("a list, got {other:?}"),
        },
        other => panic!("a list, got {other:?}"),
    };
    let keys = list
        .rows
        .built()
        .iter()
        .map(|row| path::key_of(row).unwrap_or_default().to_owned())
        .collect();
    (list.total, list.offset, keys)
}

fn keys(range: std::ops::Range<u32>) -> Vec<String> {
    range.map(|index| format!("r{index}")).collect()
}

// ---- every collection is an excerpt ---------------------------------------------------

#[test]
fn a_list_smaller_than_the_budget_is_sent_whole_as_an_excerpt_from_0() {
    let mut tree = rows("rows", 300);
    let cut = cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
    assert_eq!(kept(&tree), (300, 0, keys(0..300)));
    let collection = &cut.collections[0];
    assert_eq!(
        (collection.total, collection.offset, collection.sent),
        (300, 0, 300)
    );
}

#[test]
fn an_empty_list_sends_a_total_of_0() {
    let mut tree = rows("rows", 0);
    cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
    assert_eq!(kept(&tree), (0, 0, Vec::new()));
}

/// How many items of `nodes` nodes the first excerpt of a collection the
/// host has not asked about holds: as many as the node budget takes, up to
/// the host's cap of a collection.
fn first_page(nodes: usize) -> u32 {
    (MAX_EXCERPT_NODES / nodes as u32).min(MAX_EXCERPT_ITEMS)
}

/// A list row of the kit's list entry has seven nodes, an emoji cell
/// three: the first excerpt takes what the budget holds, not a fixed 50.
#[test]
fn a_first_excerpt_fills_the_node_budget() {
    for nodes in [2, 3, 7, 10] {
        let mut tree = list(List::new(
            "rows",
            line("Rows"),
            (0..2_000)
                .map(|index| numbered_row(index, nodes))
                .collect::<Vec<Tree>>(),
        ));
        let cut = cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
        let sent = first_page(nodes);
        assert_eq!(kept(&tree), (2_000, 0, keys(0..sent)), "{nodes} nodes");
        assert_eq!(cut.collections[0].row_nodes, sent as usize * nodes);
    }
}

#[test]
fn a_first_excerpt_holds_at_most_the_hosts_cap_of_items() {
    // Rows of one node: the budget would take 1 000, the cap is 512.
    let one_node = |index: usize| div(Some(&format!("r{index}")), Vec::new());
    let mut tree = list(List::new(
        "rows",
        line("Rows"),
        (0..2_000).map(one_node).collect::<Vec<Tree>>(),
    ));
    cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
    assert_eq!(kept(&tree), (2_000, 0, keys(0..MAX_EXCERPT_ITEMS)));
}

#[test]
fn a_list_of_301_rows_is_cut_to_the_excerpt_asked_for() {
    let mut tree = rows("rows", 301);
    let cut = cut(
        &mut tree,
        &asking(vec![ask("rows", 100, 50)]),
        MAX_EXCERPT_NODES,
    );
    assert_eq!(kept(&tree), (301, 100, keys(100..150)));
    let collection = &cut.collections[0];
    assert_eq!(
        (collection.total, collection.offset, collection.sent),
        (301, 100, 50)
    );
}

#[test]
fn an_excerpt_past_the_end_is_moved_back_to_end_there() {
    let mut tree = rows("rows", 400);
    cut(
        &mut tree,
        &asking(vec![ask("rows", 390, 50)]),
        MAX_EXCERPT_NODES,
    );
    assert_eq!(kept(&tree), (400, 350, keys(350..400)));
}

#[test]
fn a_list_without_an_ask_sends_its_first_items() {
    let mut tree = rows("rows", 400);
    cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
    assert_eq!(kept(&tree), (400, 0, keys(0..400)));
}

// ---- where an excerpt starts ----------------------------------------------------------

#[test]
fn a_select_centres_the_excerpt_in_the_list_that_holds_the_key() {
    let mut tree = div(None, vec![rows("rows", 400), rows("other", 400)]);
    let asks = Asks {
        excerpts: vec![ask("rows", 0, 50), ask("other", 0, 50)],
        select: Some("r200".into()),
        ..Asks::default()
    };
    let cut = cut(&mut tree, &asks, MAX_EXCERPT_NODES);
    assert_eq!(kept(&tree), (400, 175, keys(175..225)));
    assert_eq!(
        cut.collections[1].offset, 0,
        "only the first list holding the key centres on it"
    );
}

/// A `select` that names a stop's key path centres that list only, past
/// an earlier one holding the key (F19).
#[test]
fn a_select_in_a_named_list_centres_that_list() {
    let mut tree = div(None, vec![rows("rows", 400), rows("other", 400)]);
    let asks = Asks {
        excerpts: vec![ask("rows", 0, 50), ask("other", 0, 50)],
        select: Some(crate::SelectTarget::in_stop("other", "r200")),
        ..Asks::default()
    };
    let cut = cut(&mut tree, &asks, MAX_EXCERPT_NODES);
    assert_eq!(
        (cut.collections[0].offset, cut.collections[1].offset),
        (0, 175)
    );
}

#[test]
fn a_changed_query_starts_every_excerpt_at_the_top() {
    let mut tree = rows("rows", 400);
    let asks = Asks {
        excerpts: vec![ask("rows", 100, 50)],
        query_changed: true,
        ..Asks::default()
    };
    cut(&mut tree, &asks, MAX_EXCERPT_NODES);
    assert_eq!(kept(&tree), (400, 0, keys(0..50)));
}

#[test]
fn opening_centres_on_the_remembered_key_or_starts_where_asked() {
    let opening = |selected: Option<&str>| Asks {
        excerpts: vec![ExcerptAsk {
            selected: selected.map(str::to_owned),
            ..ask("rows", 10, 50)
        }],
        opening: true,
        ..Asks::default()
    };
    let mut remembered = rows("rows", 400);
    cut(&mut remembered, &opening(Some("r250")), MAX_EXCERPT_NODES);
    assert_eq!(kept(&remembered).1, 225);

    let mut gone = rows("rows", 400);
    cut(&mut gone, &opening(Some("missing")), MAX_EXCERPT_NODES);
    assert_eq!(kept(&gone).1, 10, "a key the list lacks starts where asked");
}

#[test]
fn two_lists_are_cut_by_their_own_asks() {
    let mut tree = div(
        None,
        vec![
            div(Some("left"), vec![rows("rows", 400)]),
            div(Some("right"), vec![rows("rows", 400)]),
        ],
    );
    let cut = cut(
        &mut tree,
        &asking(vec![ask("left/rows", 100, 20), ask("right/rows", 300, 30)]),
        MAX_EXCERPT_NODES,
    );
    let excerpts: Vec<(&str, u32, u32)> = cut
        .collections
        .iter()
        .map(|collection| {
            (
                collection.key_path.as_str(),
                collection.offset,
                collection.sent,
            )
        })
        .collect();
    assert_eq!(excerpts, [("left/rows", 100, 20), ("right/rows", 300, 30)]);
}

#[test]
fn a_list_inside_a_kept_row_is_cut_by_its_own_key_path() {
    let inner = div(Some("r0"), vec![rows("inner", 400)]);
    let mut tree = list(List::new("outer", line("Outer"), vec![inner]));
    let cut = cut(
        &mut tree,
        &asking(vec![ask("outer/r0/inner", 40, 10)]),
        MAX_EXCERPT_NODES,
    );
    let inner = cut
        .collections
        .iter()
        .find(|collection| collection.key_path == "outer/r0/inner")
        .expect("the inner list is cut too");
    assert_eq!((inner.offset, inner.sent), (40, 10));
}

// ---- the node budget ------------------------------------------------------------------

#[test]
fn the_node_budget_ends_an_excerpt_early() {
    // Each row is a div of nine texts: ten nodes.
    let heavy: Vec<Tree> = (0..400)
        .map(|index| {
            div(
                Some(&format!("r{index}")),
                (0..9).map(|_| text("x")).collect(),
            )
        })
        .collect();
    let mut tree = list(List::new("rows", line("Rows"), heavy));
    let cut = cut(&mut tree, &asking(vec![ask("rows", 0, 200)]), 1_000);
    assert_eq!(cut.collections[0].sent, 100);
    assert_eq!(cut.collections[0].row_nodes, 1_000);
}

/// A list keyed `rows` of 400 rows of ten nodes each, so a budget of
/// 1 000 nodes holds 100 of them.
fn heavy_rows() -> Tree {
    let heavy: Vec<Tree> = (0..400)
        .map(|index| {
            div(
                Some(&format!("r{index}")),
                (0..9).map(|_| text("x")).collect(),
            )
        })
        .collect();
    list(List::new("rows", line("Rows"), heavy))
}

#[test]
fn an_ask_near_the_end_gets_the_last_items_the_node_budget_holds() {
    let mut tree = heavy_rows();
    // 200 asked from 390 run past the end; the budget holds 100, so the
    // excerpt moves back by those 100, not by the 200 asked.
    let cut = cut(&mut tree, &asking(vec![ask("rows", 390, 200)]), 1_000);
    assert_eq!(kept(&tree), (400, 300, keys(300..400)));
    assert_eq!(cut.collections[0].offset, 300);
}

#[test]
fn an_ask_that_starts_before_the_last_budget_of_items_starts_where_asked() {
    let mut tree = heavy_rows();
    // From 250 the budget's 100 items end before the last item, so the
    // excerpt keeps the start the host asked for.
    cut(&mut tree, &asking(vec![ask("rows", 250, 200)]), 1_000);
    assert_eq!(kept(&tree), (400, 250, keys(250..350)));
}

/// A tree over the host's node cap is built once and goes out as it is,
/// for the host to refuse; what it reports names its node count (F22).
#[test]
fn render_builds_once_and_reports_a_tree_over_the_node_cap() {
    let mut children: Vec<Tree> = (0..1_500).map(|_| text("x")).collect();
    children.push(rows("rows", 600));
    let rendered = render(
        div(None, children),
        &asking(vec![ask("rows", 0, 500)]),
        |m: &String| Ok(m.clone()),
    )
    .expect("renders");
    assert!(rendered.cut.nodes > MAX_TREE_NODES, "{:?}", rendered.cut);
    assert_eq!(
        rendered.cut.collections[0].sent, 500,
        "the excerpt kept its budget"
    );
    let warnings = rendered.warnings("shelf");
    assert!(
        warnings.iter().any(|warning| warning.contains(&format!(
            "has {} nodes, over the {MAX_TREE_NODES} the host takes",
            rendered.cut.nodes
        ))),
        "{warnings:?}"
    );
}

#[test]
fn render_keeps_an_excerpt_that_fits_and_reports_nothing() {
    let rendered = render(
        rows("rows", 400),
        &asking(vec![ask("rows", 0, 100)]),
        |m: &String| Ok(m.clone()),
    )
    .expect("renders");
    assert_eq!(rendered.cut.collections[0].sent, 100);
    assert_eq!(rendered.warnings("shelf"), Vec::<String>::new());
}

/// The first row the excerpt wants is over the node budget alone: no row
/// goes, none is forced, and the cut says so with the row's nodes and the
/// budget (F23).
#[test]
fn an_excerpt_whose_first_row_is_over_the_budget_is_starved() {
    let mut tree = heavy_rows();
    let cut = cut(&mut tree, &asking(vec![ask("rows", 40, 50)]), 5);
    let collection = &cut.collections[0];
    assert_eq!(collection.sent, 0);
    assert_eq!(
        collection.starved,
        Some(Starved {
            row_nodes: 10,
            budget: 5
        })
    );
    let rendered = Rendered {
        tree: TreeJson::from_json("{}"),
        cut,
    };
    let warnings = rendered.warnings("shelf");
    assert!(
        warnings.iter().any(|warning| warning.contains("rows")
            && warning.contains("10 nodes")
            && warning.contains("budget of 5")),
        "{warnings:?}"
    );
    let mut fed = heavy_rows();
    let fed = super::cut(&mut fed, &asking(vec![ask("rows", 40, 50)]), 1_000);
    assert_eq!(fed.collections[0].starved, None);
}

/// The host refuses a list or grid higher than its scroll offset reaches;
/// the cut reckons the height as the host does, so the author hears it
/// from the SDK too (F2).
#[test]
fn a_collection_taller_than_the_host_scrolls_is_reported() {
    let source = RowSource::new(500_000, |range: Range<usize>| {
        range.map(|index| row(&format!("r{index}"))).collect()
    });
    let mut tree = list(List::new("rows", line("Rows"), source));
    let Primitive::VirtualList(props) = &tree else {
        unreachable!("built as a list");
    };
    let height = 500_000 * u64::from(props.row_height as u32);
    let cut = cut(
        &mut tree,
        &asking(vec![ask("rows", 0, 50)]),
        MAX_EXCERPT_NODES,
    );
    assert_eq!(cut.collections[0].points, height);
    assert!(height > u64::from(MAX_COLLECTION_POINTS));
    let rendered = Rendered {
        tree: TreeJson::from_json("{}"),
        cut,
    };
    let warnings = rendered.warnings("shelf");
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains(&format!("{height} points high"))),
        "{warnings:?}"
    );
}

// ---- what a cut reports ---------------------------------------------------------------

#[test]
fn images_report_the_collection_and_item_they_stand_in() {
    let image = |key: &str| {
        Primitive::from(ImageProps {
            source: ImageSource::Key(key.to_owned()),
            alt: torchsnap_ui_kit::primitives::Alt::Decorative,
            fit: torchsnap_ui_kit::tokens::ImageFit::default(),
        })
    };
    let pictured: Vec<Tree> = (0..400)
        .map(|index| {
            div(
                Some(&format!("r{index}")),
                vec![image(&format!("i{index}"))],
            )
        })
        .collect();
    let mut tree = div(
        None,
        vec![
            image("header"),
            list(List::new("rows", line("Rows"), pictured)),
        ],
    );
    let cut = cut(
        &mut tree,
        &asking(vec![ask("rows", 100, 2)]),
        MAX_EXCERPT_NODES,
    );
    assert_eq!(
        cut.images,
        [
            ImageUse {
                key: "header".into(),
                row: None
            },
            ImageUse {
                key: "i100".into(),
                row: Some((0, 100))
            },
            ImageUse {
                key: "i101".into(),
                row: Some((0, 101))
            },
        ]
    );
}

#[test]
fn long_code_is_cut_like_any_list() {
    let source: String = (0..5_000).map(|n| format!("{n}\n")).collect();
    let mut tree: Tree = code(Code::new("src", Block::sanitized(&source)));
    let cut = cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
    let collection = &cut.collections[0];
    assert_eq!(
        (collection.total, collection.sent),
        (
            5_001,
            first_page(collection.row_nodes / collection.sent as usize)
        )
    );
}

#[test]
fn a_long_text_of_lines_is_cut_to_the_excerpt_and_builds_only_that() {
    // 200 000 lines of 100 characters are 20 MB, far over what one tree
    // may hold; only the excerpt's lines are ever built.
    let built = Arc::new(Mutex::new(0_usize));
    let counter = Arc::clone(&built);
    let lines = RowSource::new(200_000, move |range: Range<usize>| {
        *counter.lock().expect("no test panics holding it") += range.len();
        range.map(|n| format!("{n:0>100}")).collect()
    });
    let mut tree: Tree = long_text(LongText::from_lines("log", lines));
    let cut = cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
    let collection = &cut.collections[0];
    assert_eq!(
        (collection.total, collection.sent),
        (
            200_000,
            first_page(collection.row_nodes / collection.sent as usize)
        )
    );
    let built = *built.lock().expect("no test panics holding it");
    assert!(
        built <= collection.sent as usize + 1,
        "a source builds the lines it sends and the one that overflows: {built}"
    );
}

/// The cut leaves the sections alone, so the host refuses a list with
/// more than it takes, naming the list's path.
#[test]
fn sections_past_the_host_cap_stay_for_the_host_to_refuse() {
    let sections: Vec<Section> = (0..=MAX_SECTIONS as u32)
        .map(|first| Section {
            title: line("Section"),
            first,
        })
        .collect();
    let rows: Vec<Tree> = (0..5_000).map(|index| row(&format!("r{index}"))).collect();
    let mut tree = list(List {
        sections,
        ..List::new("rows", line("Rows"), rows)
    });
    cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
    let Primitive::VirtualList(props) = &tree else {
        unreachable!("built as a list");
    };
    assert_eq!(props.sections.len(), MAX_SECTIONS + 1);
}

// ---- a row source ---------------------------------------------------------------------

/// The ranges a source was asked for, in order.
type Asked = Arc<Mutex<Vec<Range<usize>>>>;

fn asked(log: &Asked) -> Vec<Range<usize>> {
    log.lock().expect("no test panics holding it").clone()
}

/// Row `index` of a test collection: [`row`] for one node per row, else a
/// `div` keyed like it around `nodes - 1` texts.
fn numbered_row(index: usize, nodes: usize) -> Tree {
    let key = format!("r{index}");
    match nodes {
        2 => row(&key),
        _ => div(Some(&key), (1..nodes).map(|_| text("x")).collect()),
    }
}

/// A list keyed `rows` of `total` rows of `nodes` nodes each as a source,
/// and the log of the ranges it is asked for.
fn source_list(total: usize, nodes: usize) -> (Tree, Asked) {
    let log = Asked::default();
    let asks = Arc::clone(&log);
    let source = RowSource::new(total, move |range: Range<usize>| {
        asks.lock()
            .expect("no test panics holding it")
            .push(range.clone());
        range.map(|index| numbered_row(index, nodes)).collect()
    });
    let tree = list(List::new("rows", line("Rows"), source));
    (tree, log)
}

/// The same list with every row built.
fn built_list(total: usize, nodes: usize) -> Tree {
    let rows: Vec<Tree> = (0..total).map(|index| numbered_row(index, nodes)).collect();
    list(List::new("rows", line("Rows"), rows))
}

/// How many rows the log's ranges build together, and whether one row was
/// asked for twice.
fn built_rows(log: &Asked) -> (usize, bool) {
    let ranges = asked(log);
    let mut seen = std::collections::HashSet::new();
    let twice = ranges
        .iter()
        .flat_map(|range| range.clone())
        .any(|index| !seen.insert(index));
    (ranges.iter().map(ExactSizeIterator::len).sum(), twice)
}

#[test]
fn a_source_is_asked_only_for_the_rows_an_excerpt_sends() {
    let (mut tree, log) = source_list(100_000, 2);
    let cut = cut(
        &mut tree,
        &asking(vec![ask("rows", 900, 5)]),
        MAX_EXCERPT_NODES,
    );
    assert_eq!(built_rows(&log), (5, false));
    assert_eq!(kept(&tree), (100_000, 900, keys(900..905)));
    assert_eq!(
        (cut.collections[0].total, cut.collections[0].sent),
        (100_000, 5)
    );
}

#[test]
fn a_source_without_an_ask_builds_only_the_first_page() {
    let (mut tree, log) = source_list(100_000, 2);
    let cut = cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
    let sent = first_page(2);
    assert_eq!(cut.collections[0].sent, sent);
    // The row that does not fit is built too: its nodes are known only
    // once it exists.
    assert_eq!(built_rows(&log), (sent as usize + 1, false));
    assert!(asked(&log).len() <= 4, "{:?}", asked(&log));
}

#[test]
fn a_source_smaller_than_the_budget_is_built_whole_as_an_excerpt_from_0() {
    let (mut tree, log) = source_list(300, 2);
    let cut = cut(&mut tree, &Asks::default(), MAX_EXCERPT_NODES);
    assert_eq!(kept(&tree), (300, 0, keys(0..300)));
    assert_eq!(cut.collections[0].sent, 300);
    assert_eq!(built_rows(&log), (300, false));
}

#[test]
fn the_node_budget_bounds_an_excerpt_of_a_source() {
    // Ten nodes a row: the budget of 1 000 holds 100 of the 200 asked.
    let (mut tree, log) = source_list(100_000, 10);
    let cut = cut(&mut tree, &asking(vec![ask("rows", 5_000, 200)]), 1_000);
    assert_eq!(kept(&tree), (100_000, 5_000, keys(5_000..5_100)));
    assert_eq!(
        (cut.collections[0].sent, cut.collections[0].row_nodes),
        (100, 1_000)
    );
    // The rows sent and the one that overflowed the budget, no more.
    assert_eq!(built_rows(&log), (101, false));
}

#[test]
fn an_excerpt_of_a_source_near_the_end_sends_its_last_rows() {
    // 200 asked from 99 990 run past the end; the budget holds 100, so the
    // excerpt moves back by those 100, as it does over built rows.
    let (mut tree, log) = source_list(100_000, 10);
    cut(&mut tree, &asking(vec![ask("rows", 99_990, 200)]), 1_000);
    assert_eq!(kept(&tree), (100_000, 99_900, keys(99_900..100_000)));
    // The end rule measures from the back and the excerpt reuses those
    // rows: 100 sent and the one that overflowed.
    assert_eq!(built_rows(&log), (101, false));
}

#[test]
fn an_ask_that_runs_past_the_end_but_starts_before_the_last_budget_builds_no_row_twice() {
    // 200 asked from 99 850 run past the end, and the budget holds 100:
    // the end rule measures the last 100 rows, the excerpt starts where
    // asked and its 100 rows overlap them by 50.
    let (mut tree, log) = source_list(100_000, 10);
    cut(&mut tree, &asking(vec![ask("rows", 99_850, 200)]), 1_000);
    assert_eq!(kept(&tree), (100_000, 99_850, keys(99_850..99_950)));
    assert!(!built_rows(&log).1, "{:?}", asked(&log));
}

#[test]
fn a_select_and_a_remembered_key_are_found_in_a_source() {
    let (mut selected, _) = source_list(100_000, 2);
    let asks = Asks {
        excerpts: vec![ask("rows", 0, 50)],
        select: Some("r70000".into()),
        ..Asks::default()
    };
    cut(&mut selected, &asks, MAX_EXCERPT_NODES);
    assert_eq!(kept(&selected).1, 69_975);

    let (mut remembered, _) = source_list(100_000, 2);
    let opening = Asks {
        excerpts: vec![ExcerptAsk {
            selected: Some("r1000".into()),
            ..ask("rows", 10, 50)
        }],
        opening: true,
        ..Asks::default()
    };
    cut(&mut remembered, &opening, MAX_EXCERPT_NODES);
    assert_eq!(kept(&remembered).1, 975);
}

#[test]
fn a_selected_key_outside_an_opening_asks_the_source_nothing_more() {
    // The host names its selected key in every ask; only an opening looks
    // for it.
    let (mut tree, log) = source_list(100_000, 2);
    let asks = asking(vec![ExcerptAsk {
        selected: Some("r70000".into()),
        ..ask("rows", 300, 50)
    }]);
    cut(&mut tree, &asks, MAX_EXCERPT_NODES);
    assert_eq!(built_rows(&log), (50, false));
    assert_eq!(kept(&tree).1, 300);
}

#[test]
fn a_source_renders_the_same_tree_as_its_rows_built() {
    let same = |total: usize, nodes: usize, asks: Asks, budget: u32| {
        let (mut from_source, _) = source_list(total, nodes);
        let mut from_rows = built_list(total, nodes);
        let source_cut = cut(&mut from_source, &asks, budget);
        let rows_cut = cut(&mut from_rows, &asks, budget);
        let json = |tree: &Tree| {
            encode_tree(tree, |m: &String| Ok(m.clone()))
                .expect("encodes")
                .into_string()
        };
        assert_eq!(json(&from_source), json(&from_rows), "{asks:?}");
        assert_eq!(source_cut, rows_cut, "{asks:?}");
    };
    let at = |start, count| asking(vec![ask("rows", start, count)]);
    same(5_000, 2, Asks::default(), MAX_EXCERPT_NODES);
    same(5_000, 2, at(2_500, 120), MAX_EXCERPT_NODES);
    same(5_000, 2, at(4_990, 50), MAX_EXCERPT_NODES);
    same(5_000, 2, at(9_000, 50), MAX_EXCERPT_NODES);
    same(5_000, 2, at(100, 0), MAX_EXCERPT_NODES);
    same(5_000, 10, at(4_950, 300), 1_000);
    same(5_000, 10, at(0, 512), 1_000);
    same(400, 600, at(10, 5), 1_000);
    same(40, 2, at(10, 5), MAX_EXCERPT_NODES);
    same(200, 10, at(10, 5), MAX_EXCERPT_NODES);
    same(
        5_000,
        2,
        Asks {
            query_changed: true,
            ..at(3_000, 50)
        },
        MAX_EXCERPT_NODES,
    );
    same(
        5_000,
        2,
        Asks {
            select: Some("r4999".into()),
            ..at(0, 50)
        },
        MAX_EXCERPT_NODES,
    );
    same(
        5_000,
        2,
        Asks {
            opening: true,
            excerpts: vec![ExcerptAsk {
                selected: Some("r12".into()),
                ..ask("rows", 3_000, 50)
            }],
            ..Asks::default()
        },
        MAX_EXCERPT_NODES,
    );
}

#[test]
fn render_builds_a_source_s_excerpt_once() {
    let log = Asked::default();
    let view = || {
        let asks = Arc::clone(&log);
        let source = RowSource::new(100_000, move |range: Range<usize>| {
            asks.lock()
                .expect("no test panics holding it")
                .push(range.clone());
            range.map(|index| row(&format!("r{index}"))).collect()
        });
        let mut children: Vec<Tree> = (0..1_500).map(|_| text("x")).collect();
        children.push(list(List::new("rows", line("Rows"), source)));
        div(None, children)
    };
    let rendered = render(view(), &asking(vec![ask("rows", 0, 500)]), |m: &String| {
        Ok(m.clone())
    })
    .expect("renders");
    assert!(rendered.cut.nodes > MAX_TREE_NODES, "{:?}", rendered.cut);
    // The excerpt's rows are built once; the ask's 500 are the limit, so
    // no row is built to find out it does not fit.
    let (built, twice) = built_rows(&log);
    assert!(!twice);
    assert_eq!(built, rendered.cut.collections[0].sent as usize);
}
