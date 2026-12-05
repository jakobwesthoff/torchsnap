// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Bounds, point, px, size};
use torchsnap_ui_kit::primitives::*;
use torchsnap_ui_kit::text::{Block as TextBlock, Line};
use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

use super::*;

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
        total: None,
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
/// markdown parsed from its source.
fn stops(tree: &Tree) -> Vec<TabStop> {
    tab_stops(tree, "view", &|_, source| {
        Some(std::sync::Arc::new(torchsnap_markdown::parse(source)))
    })
}

fn group(path: &str, members: &[&str], tabgroup: bool, active: bool) -> TabStop {
    TabStop::Group {
        path: path.to_owned().into(),
        members: members
            .iter()
            .map(|&member| member.to_owned().into())
            .collect(),
        tabgroup,
        active,
        initial: None,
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
        stops(&tree),
        [
            group("view/root/settings", &["view/root/settings"], false, false),
            group(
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
        stops(&tree),
        [group("view/#0/#1/go", &["view/#0/#1/go"], false, false)]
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
        stops(&tree),
        [
            TabStop::Collection {
                path: "view/root/history".into(),
                grid: false,
                reading: false,
                active: false,
            },
            TabStop::Scroller {
                path: "view/root/detail".into(),
            },
            TabStop::Link {
                path: "view/root/detail/#0".into(),
                index: 0,
            },
            TabStop::Link {
                path: "view/root/detail/#0".into(),
                index: 1,
            },
            group("view/root/done", &["view/root/done"], false, false),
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
    let found = stops(&tree);
    assert!(matches!(found[0], TabStop::Group { tabgroup: true, .. }));
    assert!(matches!(found[1], TabStop::Link { index: 0, .. }));
}

#[test]
fn an_open_overlay_keeps_the_stops_to_itself() {
    let dialog = Tree::from(OverlayProps {
        label: line("Delete entry"),
        dismiss: Some("cancel".into()),
        child: tabgroup("buttons", false, vec![entry("cancel"), entry("delete")]),
    });
    let tree = div(Some("root"), vec![list("history"), dialog]);
    let found = stops(&tree);
    assert_eq!(found.len(), 1);
    assert!(matches!(&found[0], TabStop::Group { members, .. } if members.len() == 2));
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
fn case_name(stop: &TabStop, root: &str) -> String {
    let host = |path: &str| path.strip_prefix(root).unwrap_or(path).to_owned();
    match stop {
        TabStop::Group { path, .. }
        | TabStop::Collection { path, .. }
        | TabStop::Scroller { path } => host(path),
        TabStop::Link { path, index } => format!("{} link {index}", host(path)),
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
        let found: Vec<String> = stops(&tree)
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
    assert_eq!(active_stop(&stops(&entry("settings"))), None);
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
                section_height: None,
                total: None,
                offset: 0,
                cells: props.rows,
                sections: Vec::new(),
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
            [TabStop::Collection { reading: true, .. }]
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
    let none = tab_stops(&tree, "view", &|_, _| None);
    assert_eq!(none, [], "a markdown without a document has no link");

    // A document whose rule left one link counts one, whatever the source.
    let kept = tab_stops(&tree, "view", &|_, _| {
        Some(std::sync::Arc::new(torchsnap_markdown::parse(
            "[a](https://a.example)",
        )))
    });
    assert_eq!(
        kept,
        [TabStop::Link {
            path: "view/root/#0".into(),
            index: 0
        }]
    );
}

#[test]
fn the_field_scrolls_the_div_marked_for_it() {
    let mut detail = scrolling("detail", vec![text("a long text")]);
    if let Primitive::Div(props) = &mut detail {
        props.scroll_from_field = true;
    }
    let tree = div(
        Some("root"),
        vec![
            scrolling("other", vec![text("x")]),
            div(Some("pane"), vec![detail]),
        ],
    );
    assert_eq!(
        scroll_from_field(&tree, "view").as_deref(),
        Some("view/root/pane/detail")
    );
    assert_eq!(scroll_from_field(&div(None, vec![text("x")]), "view"), None);
}

#[test]
fn without_a_marked_div_the_field_scrolls_the_first_list_of_lines_to_read() {
    let tree = div(
        Some("root"),
        vec![list("history"), reading("code"), reading("more")],
    );
    assert_eq!(
        scroll_from_field(&tree, "view").as_deref(),
        Some("view/root/code")
    );

    let mut detail = scrolling("detail", vec![reading("inner")]);
    if let Primitive::Div(props) = &mut detail {
        props.scroll_from_field = true;
    }
    let marked = div(Some("root"), vec![reading("code"), detail]);
    assert_eq!(
        scroll_from_field(&marked, "view").as_deref(),
        Some("view/root/detail"),
        "the marked div wins over a list of lines before it"
    );
}

#[test]
fn a_key_path_leaves_out_the_root_and_unkeyed_positions() {
    assert_eq!(key_path_of("view:3/#0/notes", "view:3"), "notes");
    assert_eq!(key_path_of("view:3/left/#1/rows", "view:3"), "left/rows");
    assert_eq!(key_path_of("view:3/a%2Fb/list", "view:3"), "a%2Fb/list");
    assert_eq!(key_path_of("view:3/#0", "view:3"), "");
}
