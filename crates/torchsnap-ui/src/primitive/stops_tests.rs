// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Bounds, point, px, size};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::*;
use torchsnap_ui_kit::stops::{Collection, Stop, Stops};
use torchsnap_ui_kit::text::{Block as TextBlock, Line};
use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

use super::*;
use crate::primitive::keyboard::Keyboard;

type Tree = Primitive<String>;

fn line(text: &str) -> Line {
    Line::new(text).expect("a test's line fits")
}

fn text(text: &str) -> Tree {
    Tree::from(TextProps {
        text: TextBlock::new(text).expect("a test's block fits"),
        ..TextProps::default()
    })
}

fn entry(key: &str) -> Tree {
    Tree::from(ActionableProps {
        key: key.into(),
        label: line(key),
        actions: torchsnap_ui_kit::Actions::new(),
        disabled: false,
        query_preview: None,
        child: text(key),
    })
}

fn div(key: Option<&str>, children: Vec<Tree>) -> Tree {
    Tree::from(DivProps {
        key: key.map(Into::into),
        children,
        ..DivProps::default()
    })
}

fn tabgroup(key: &str, active: bool, children: Vec<Tree>) -> Tree {
    Tree::from(TabgroupProps {
        key: key.into(),
        active,
        initial: None,
        child: div(None, children),
    })
}

fn list(key: &str) -> Tree {
    Tree::from(VirtualListProps {
        key: key.into(),
        label: line("Rows"),
        row_height: 24.0,
        section_height: None,
        total: 1,
        offset: 0,
        rows: vec![entry("row")].into(),
        sections: Vec::new(),
        placeholder: text(""),
        scroll_x: false,
        reading: false,
        active: false,
    })
}

fn scrolling(key: &str, children: Vec<Tree>) -> Tree {
    Tree::from(DivProps {
        key: Some(key.into()),
        overflow: Overflow {
            x: OverflowMode::Visible,
            y: OverflowMode::Auto,
        },
        children,
        ..DivProps::default()
    })
}

fn markdown(source: &str) -> Tree {
    Tree::from(MarkdownProps {
        source: TextBlock::new(source).expect("a test's block fits"),
    })
}

/// The stops of `tree` drawn under the root segment "view", with each
/// markdown's links counted from its source, as the keyboard holds them.
fn stops(tree: &Tree) -> Vec<Stop> {
    Stops::counting_links(tree, "view", &|_, source| {
        count_links(&torchsnap_markdown::parse(source).blocks)
    })
    .reachable()
    .to_vec()
}

/// A stop of the Tab order, which has a stop for each markdown link.
#[derive(Debug, PartialEq)]
enum Seen {
    Group {
        path: String,
        members: Vec<String>,
        tabgroup: bool,
        active: bool,
    },
    Collection {
        path: String,
        grid: bool,
        reading: bool,
        active: bool,
    },
    Scroller {
        path: String,
    },
    Link {
        path: String,
        index: usize,
    },
}

/// The Tab order of `stops`: a markdown is one stop for each of its links.
fn tab_order(stops: &[Stop]) -> Vec<Seen> {
    let mut order = Vec::new();
    for stop in stops {
        match stop {
            Stop::Group(group) => order.push(group_seen(
                &group.path,
                &group
                    .members
                    .iter()
                    .map(|member| member.path.as_str())
                    .collect::<Vec<_>>(),
                group.tabgroup,
                group.active,
            )),
            Stop::Collection(collection) => order.push(Seen::Collection {
                path: collection.path.clone(),
                grid: collection.grid,
                reading: collection.reading,
                active: collection.active,
            }),
            Stop::Scroller { path, .. } => order.push(Seen::Scroller { path: path.clone() }),
            Stop::Markdown { path, links } => {
                order.extend((0..*links).map(|index| Seen::Link {
                    path: path.clone(),
                    index,
                }));
            }
        }
    }
    order
}

fn group_seen(path: &str, members: &[&str], tabgroup: bool, active: bool) -> Seen {
    Seen::Group {
        path: path.to_owned(),
        members: members.iter().map(|&member| member.to_owned()).collect(),
        tabgroup,
        active,
    }
}

// =========================================================
// The walk
// =========================================================

#[test]
fn a_lone_actionable_is_a_stop_of_its_own_and_a_tabgroup_one_stop_for_all() {
    let tree = div(
        Some("root"),
        vec![
            entry("settings"),
            tabgroup("rows", false, vec![entry("a"), entry("b")]),
        ],
    );
    assert_eq!(
        tab_order(&stops(&tree)),
        [
            group_seen("view/root/settings", &["view/root/settings"], false, false),
            group_seen(
                "view/root/rows",
                &["view/root/rows/#0/a", "view/root/rows/#0/b"],
                true,
                false
            ),
        ]
    );
}

#[test]
fn paths_name_unkeyed_nodes_by_position_as_the_renderer_does() {
    let tree = div(None, vec![text("title"), div(None, vec![entry("go")])]);
    assert_eq!(
        tab_order(&stops(&tree)),
        [group_seen(
            "view/#0/#1/go",
            &["view/#0/#1/go"],
            false,
            false
        )]
    );
}

#[test]
fn lists_scrolling_divs_and_markdown_links_are_stops_in_tree_order() {
    let tree = div(
        Some("root"),
        vec![
            list("history"),
            scrolling(
                "detail",
                vec![markdown(
                    "See [one](https://a.example) and [two](https://b.example).",
                )],
            ),
            entry("done"),
        ],
    );
    assert_eq!(
        tab_order(&stops(&tree)),
        [
            Seen::Collection {
                path: "view/root/history".into(),
                grid: false,
                reading: false,
                active: false,
            },
            Seen::Scroller {
                path: "view/root/detail".into(),
            },
            Seen::Link {
                path: "view/root/detail/#0".into(),
                index: 0,
            },
            Seen::Link {
                path: "view/root/detail/#0".into(),
                index: 1,
            },
            group_seen("view/root/done", &["view/root/done"], false, false),
        ]
    );
}

#[test]
fn the_rows_of_a_list_are_its_members_not_stops() {
    assert_eq!(stops(&list("history")).len(), 1);
}

#[test]
fn a_link_inside_a_tabgroup_follows_the_group_stop() {
    let tree = tabgroup(
        "rows",
        false,
        vec![entry("a"), markdown("[docs](https://a.example)")],
    );
    let found = tab_order(&stops(&tree));
    assert!(matches!(found[0], Seen::Group { tabgroup: true, .. }));
    assert!(matches!(found[1], Seen::Link { index: 0, .. }));
}

#[test]
fn an_open_overlay_keeps_the_stops_to_itself() {
    let dialog = Tree::from(OverlayProps {
        label: line("Delete entry"),
        dismiss: Some("cancel".into()),
        child: tabgroup("buttons", false, vec![entry("cancel"), entry("delete")]),
    });
    let tree = div(Some("root"), vec![list("history"), dialog]);
    let found = tab_order(&stops(&tree));
    assert_eq!(found.len(), 1);
    assert!(matches!(&found[0], Seen::Group { members, .. } if members.len() == 2));
}

/// The cases of the kit's `stops_cases.json`, which the host's check
/// accepts or refuses against the same verdicts.
fn shared_cases() -> Vec<serde_json::Value> {
    let file: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../gadgets/ui-kit/src/stops_cases.json"
    ))
    .expect("the stop cases are JSON");
    file["cases"]
        .as_array()
        .expect("the file holds a list of cases")
        .clone()
}

/// A stop as the case file names it: by its path under `root` without the
/// root, and a link by its markdown's path, " link " and its index.
fn case_name(stop: &Seen, root: &str) -> String {
    let host = |path: &str| path.strip_prefix(root).unwrap_or(path).to_owned();
    match stop {
        Seen::Group { path, .. } | Seen::Collection { path, .. } | Seen::Scroller { path } => {
            host(path)
        }
        Seen::Link { path, index } => format!("{} link {index}", host(path)),
    }
}

#[test]
fn every_accepted_shared_case_has_the_stops_its_file_names() {
    for case in shared_cases() {
        let Some(expected) = case.get("stops") else {
            continue;
        };
        let name = case["name"].as_str().expect("a named case");
        let tree: Tree = serde_json::from_value(case["tree"].clone())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let found: Vec<String> = tab_order(&stops(&tree))
            .iter()
            .map(|stop| case_name(stop, "view"))
            .collect();
        assert_eq!(&serde_json::json!(found), expected, "{name}");
    }
}

// =========================================================
// The active stop
// =========================================================

#[test]
fn the_marked_tabgroup_is_active_and_else_the_first_group_or_list() {
    let marked = stops(&div(
        None,
        vec![list("history"), tabgroup("buttons", true, vec![entry("a")])],
    ));
    assert_eq!(active_stop(&marked), Some(1));
    let unmarked = stops(&div(
        None,
        vec![
            entry("settings"),
            list("history"),
            tabgroup("buttons", false, vec![entry("a")]),
        ],
    ));
    assert_eq!(
        active_stop(&unmarked),
        Some(1),
        "a lone button does not take the field's keys"
    );
}

#[test]
fn a_lone_actionable_is_the_active_stop_only_when_nothing_else_is_chosen_in() {
    assert_eq!(
        active_stop(&stops(&entry("settings"))),
        Some(0),
        "the only stop"
    );
    let above_code = stops(&div(None, vec![entry("settings"), reading("code")]));
    assert_eq!(
        active_stop(&above_code),
        Some(0),
        "nobody chooses a line of the code"
    );
    let second_button = stops(&div(None, vec![entry("a"), entry("b")]));
    assert_eq!(active_stop(&second_button), Some(0), "the first one");
    let below_a_list = stops(&div(None, vec![entry("settings"), list("history")]));
    assert_eq!(active_stop(&below_a_list), Some(1), "the list wins");
    assert_eq!(active_stop(&[]), None, "no stop, no active one");
}

#[test]
fn a_list_or_grid_marked_active_is_the_active_stop() {
    let marked = |grid: bool| {
        let second = if grid {
            let Primitive::VirtualList(props) = list("two") else {
                unreachable!("`list` builds a list");
            };
            Tree::from(VirtualGridProps {
                key: props.key,
                label: props.label,
                min_cell_width: 40.0,
                aspect: 1.0,
                total: props.rows.len_u32(),
                offset: 0,
                cells: props.rows,
                placeholder: props.placeholder,
                active: true,
            })
        } else {
            let Primitive::VirtualList(mut props) = list("two") else {
                unreachable!("`list` builds a list");
            };
            props.active = true;
            Primitive::VirtualList(props)
        };
        stops(&div(
            None,
            vec![
                tabgroup("buttons", false, vec![entry("a")]),
                list("one"),
                second,
            ],
        ))
    };
    assert_eq!(active_stop(&marked(false)), Some(2), "the marked list");
    assert_eq!(active_stop(&marked(true)), Some(2), "the marked grid");
}

/// A list keyed `key` of lines to read, such as unwrapped code.
fn reading(key: &str) -> Tree {
    let Primitive::VirtualList(mut props) = list(key) else {
        unreachable!("`list` builds a list");
    };
    props.rows = vec![text("fn main() {}")].into();
    props.reading = true;
    Primitive::VirtualList(props)
}

#[test]
fn a_list_of_lines_to_read_is_a_stop_that_never_takes_the_fields_keys() {
    let alone = stops(&reading("code"));
    assert!(
        matches!(
            alone.as_slice(),
            [Stop::Collection(Collection { reading: true, .. })]
        ),
        "Tab still reaches it"
    );
    assert_eq!(active_stop(&alone), None, "nobody chooses a line of it");
    let above_a_list = stops(&div(None, vec![reading("code"), list("history")]));
    assert_eq!(active_stop(&above_a_list), Some(1));
    let above_a_group = stops(&div(
        None,
        vec![
            reading("code"),
            tabgroup("buttons", false, vec![entry("a")]),
        ],
    ));
    assert_eq!(active_stop(&above_a_group), Some(1));
}

// =========================================================
// Neighbours
// =========================================================

fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

/// Three buttons of 40 by 20 in a row, 10 apart.
fn row() -> Vec<Bounds<Pixels>> {
    vec![
        rect(0.0, 0.0, 40.0, 20.0),
        rect(50.0, 0.0, 40.0, 20.0),
        rect(100.0, 0.0, 40.0, 20.0),
    ]
}

/// Three rows of 100 by 20 in a column, 4 apart.
fn column() -> Vec<Bounds<Pixels>> {
    vec![
        rect(0.0, 0.0, 100.0, 20.0),
        rect(0.0, 24.0, 100.0, 20.0),
        rect(0.0, 48.0, 100.0, 20.0),
    ]
}

/// Two rows of three cells of 30 by 30, without gaps.
fn grid() -> Vec<Bounds<Pixels>> {
    (0..6)
        .map(|index| {
            rect(
                (index % 3) as f32 * 30.0,
                (index / 3) as f32 * 30.0,
                30.0,
                30.0,
            )
        })
        .collect()
}

#[test]
fn in_a_row_left_and_right_move_and_the_ends_stay() {
    let members = row();
    assert_eq!(neighbour(&members, 0, Arrow::Right), Some(1));
    assert_eq!(neighbour(&members, 1, Arrow::Left), Some(0));
    assert_eq!(neighbour(&members, 2, Arrow::Right), None);
    assert_eq!(neighbour(&members, 1, Arrow::Down), None);
}

#[test]
fn in_a_column_up_and_down_move() {
    let members = column();
    assert_eq!(neighbour(&members, 0, Arrow::Down), Some(1));
    assert_eq!(neighbour(&members, 2, Arrow::Up), Some(1));
    assert_eq!(neighbour(&members, 1, Arrow::Right), None);
}

#[test]
fn in_a_grid_down_takes_the_cell_below_by_its_centre() {
    let members = grid();
    assert_eq!(neighbour(&members, 1, Arrow::Down), Some(4));
    assert_eq!(neighbour(&members, 5, Arrow::Up), Some(2));
    assert_eq!(neighbour(&members, 3, Arrow::Right), Some(4));
    assert_eq!(
        neighbour(&members, 2, Arrow::Right),
        None,
        "the row ends, no wrap"
    );
}

#[test]
fn right_needs_a_vertical_overlap_and_takes_the_nearest_left_edge() {
    // A tall button on the left, a short one beside its top half and one
    // far to the right below them.
    let members = vec![
        rect(0.0, 0.0, 40.0, 40.0),
        rect(60.0, 0.0, 20.0, 20.0),
        rect(200.0, 50.0, 20.0, 20.0),
    ];
    assert_eq!(neighbour(&members, 0, Arrow::Right), Some(1));
    assert_eq!(
        neighbour(&members, 1, Arrow::Right),
        None,
        "the far one does not overlap"
    );
}

#[test]
fn a_list_or_grid_moves_by_index() {
    assert_eq!(index_neighbour(0, 6, 3, Arrow::Down), Some(3));
    assert_eq!(index_neighbour(4, 6, 3, Arrow::Down), None);
    assert_eq!(index_neighbour(2, 6, 3, Arrow::Right), Some(3));
    assert_eq!(index_neighbour(0, 6, 3, Arrow::Left), None);
    assert_eq!(index_neighbour(1, 3, 1, Arrow::Up), Some(0));
}

// =========================================================
// The search field
// =========================================================

#[test]
fn a_group_takes_the_arrows_its_geometry_allows() {
    assert_eq!(
        group_arrows(&row()),
        Arrows {
            up_down: false,
            left_right: true
        }
    );
    assert_eq!(
        group_arrows(&column()),
        Arrows {
            up_down: true,
            left_right: false
        }
    );
    assert_eq!(
        group_arrows(&grid()),
        Arrows {
            up_down: true,
            left_right: true
        }
    );
    assert_eq!(
        group_arrows(&row()[..1]),
        Arrows::default(),
        "one member has no neighbour"
    );
}

#[test]
fn a_list_takes_up_and_down_and_a_grid_all_four() {
    let vertical = Arrows {
        up_down: true,
        left_right: false,
    };
    assert_eq!(collection_arrows(false, 1), vertical);
    assert_eq!(collection_arrows(true, 4), Arrows::ALL);
    assert_eq!(collection_arrows(true, 1), vertical);
}

#[test]
fn the_field_gives_up_the_groups_arrows_paging_and_return_and_keeps_the_rest() {
    let row = group_arrows(&row());
    assert!(group_takes(row, FieldKey::Arrow(Arrow::Right)));
    assert!(
        !group_takes(row, FieldKey::Arrow(Arrow::Down)),
        "the field keeps it"
    );
    assert!(group_takes(row, FieldKey::PageDown));
    assert!(group_takes(row, FieldKey::Return));
}

// ---- the owner's documents, the field's scroller, key paths ---------------

#[test]
fn the_links_counted_are_those_of_the_owner_s_document() {
    let tree = div(
        Some("root"),
        vec![markdown("[a](https://a.example) [b](https://b.example)")],
    );
    let walked = |documents: Documents<'_>| {
        let mut keyboard = Keyboard::new("view");
        keyboard.settle(&tree, documents, false);
        tab_order(keyboard.stops())
    };
    assert_eq!(
        walked(&|_, _| None),
        [],
        "a markdown without a document has no link"
    );

    // A document whose rule left one link counts one, whatever the source.
    let kept = walked(&|_, _| {
        Some(std::sync::Arc::new(torchsnap_markdown::parse(
            "[a](https://a.example)",
        )))
    });
    assert_eq!(
        kept,
        [Seen::Link {
            path: "view/root/#0".into(),
            index: 0
        }]
    );
}
