// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::tokens::{Border, Fill, IconSize};
use crate::{Icon, Report};

type Tree = Primitive<String>;

fn line(text: &str) -> Line {
    Line::new(text).expect("a test's line fits")
}

/// Every node of `tree`, depth first.
fn nodes(tree: &Tree) -> Vec<&Tree> {
    let mut found = vec![tree];
    let children: Vec<&Tree> = match tree {
        Primitive::Div(div) => div.children.iter().collect(),
        Primitive::VirtualList(list) => list.rows.iter().chain([&list.placeholder]).collect(),
        Primitive::VirtualGrid(grid) => grid.cells.iter().chain([&grid.placeholder]).collect(),
        Primitive::Actionable(actionable) => vec![&actionable.child],
        Primitive::Tabgroup(group) => vec![&group.child],
        Primitive::Overlay(overlay) => vec![&overlay.child],
        Primitive::Animate(animate) => vec![&animate.child],
        Primitive::Text(_)
        | Primitive::Time(_)
        | Primitive::Icon(_)
        | Primitive::Image(_)
        | Primitive::Markdown(_) => Vec::new(),
    };
    found.extend(children.into_iter().flat_map(nodes));
    found
}

/// Whether every node of `tree` passes its own `check`.
fn checks_clean(tree: &Tree) -> bool {
    nodes(tree).into_iter().all(|node| {
        let mut report = Report::new();
        node.check(&mut report);
        report.is_empty()
    })
}

fn texts(tree: &Tree) -> Vec<String> {
    nodes(tree)
        .into_iter()
        .filter_map(|node| match node {
            Primitive::Text(text) => Some(text.text.to_string()),
            _ => None,
        })
        .collect()
}

// =========================================================
// List entry
// =========================================================

fn full_entry() -> ListEntry<String> {
    ListEntry {
        icon: Some(Icon::HeroIcon("clipboard".into())),
        subtitle: Some(line("Copied from the terminal")),
        size: EntrySize::Double,
        accessories: vec![
            Accessory::Text(line("2 KB")),
            Accessory::Time {
                unix_seconds: 1_764_201_600,
            },
            Accessory::Badge {
                label: line("Pinned"),
                tone: Tone::Accent,
            },
            Accessory::Icon(Icon::HeroIcon("star".into())),
        ],
        highlights: vec![0, 1],
        ..ListEntry::new("clip-1", line("cargo test"))
    }
}

#[test]
fn a_list_entry_is_an_actionable_named_by_its_title() {
    let tree: Tree = list_entry(full_entry());
    let Primitive::Actionable(actionable) = &tree else {
        panic!("an entry is an actionable: {tree:?}");
    };
    assert_eq!(actionable.key, "clip-1");
    assert_eq!(actionable.label, "cargo test");
    assert!(checks_clean(&tree));
}

#[test]
fn a_list_entry_is_as_tall_as_its_size_and_marks_its_selection() {
    let tree: Tree = list_entry(full_entry());
    let Primitive::Actionable(actionable) = &tree else {
        panic!("an entry is an actionable");
    };
    let Primitive::Div(row) = &actionable.child else {
        panic!("the entry's child is its row");
    };
    assert_eq!(row.sizing.size.height, Size::Points(76.0));
    assert_eq!(row.look.base.border.left, Some(Border::Clear));
    let selected = row.look.selected.expect("a selected look");
    assert_eq!(selected.fill, Some(Fill::Selection));
    assert_eq!(selected.border.left, Some(Border::Accent));
}

#[test]
fn a_list_entry_shows_its_icon_texts_and_accessories_in_order() {
    let tree: Tree = list_entry(full_entry());
    assert_eq!(
        texts(&tree),
        ["cargo test", "Copied from the terminal", "2 KB", "Pinned"]
    );
    assert!(
        nodes(&tree)
            .iter()
            .any(|node| matches!(node, Primitive::Time(_)))
    );
    let large_icons = nodes(&tree)
        .into_iter()
        .filter(|node| matches!(node, Primitive::Icon(icon) if icon.size == IconSize::Large))
        .count();
    assert_eq!(large_icons, 1, "the entry's own icon is large");
}

#[test]
fn a_bare_list_entry_holds_only_its_title() {
    let tree: Tree = list_entry(ListEntry::new("plain", line("Plain")));
    assert_eq!(texts(&tree), ["Plain"]);
    assert!(checks_clean(&tree));
}

#[test]
fn entry_sizes_grow_by_a_line_of_twenty_points() {
    assert_eq!(EntrySize::Single.height(), 56.0);
    assert_eq!(EntrySize::Double.height(), 76.0);
    assert_eq!(EntrySize::Triple.height(), 96.0);
}

// =========================================================
// Badge
// =========================================================

#[test]
fn a_badge_is_its_label_on_the_tint_of_its_tone() {
    let tree: Tree = badge(&line("Beta"), Tone::Warning);
    let Primitive::Div(frame) = &tree else {
        panic!("a badge is a div");
    };
    assert_eq!(frame.look.base.fill, Some(Fill::Tint(Tone::Warning)));
    assert_eq!(frame.sizing.size.height, Size::Points(BADGE_HEIGHT));
    assert_eq!(texts(&tree), ["Beta"]);
    assert!(checks_clean(&tree));
}

#[test]
fn a_neutral_badge_writes_its_label_muted() {
    let tree: Tree = badge(&line("Draft"), Tone::Normal);
    let tone = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Text(text) => Some(text.tone),
        _ => None,
    });
    assert_eq!(tone, Some(Tone::Muted));
}

// =========================================================
// Frames
// =========================================================

fn text_node(text: &str) -> Tree {
    Primitive::from(crate::primitives::TextProps {
        text: crate::text::Block::new(text).expect("a test's block fits"),
        ..Default::default()
    })
}

#[test]
fn a_card_holds_its_child_between_its_heights_and_marks_its_selection() {
    let tree: Tree = card(text_node("2 + 2 = 4"));
    let Primitive::Div(frame) = &tree else {
        panic!("a card is a div");
    };
    assert_eq!(frame.sizing.min.height, Size::Points(CARD_MIN_HEIGHT));
    assert_eq!(frame.sizing.max.height, Size::Points(CARD_MAX_HEIGHT));
    assert_eq!(
        frame.look.selected.and_then(|style| style.fill),
        Some(Fill::Selection)
    );
    assert_eq!(texts(&tree), ["2 + 2 = 4"]);
    assert!(checks_clean(&tree));
}

#[test]
fn a_group_puts_a_hairline_between_its_children_under_its_title() {
    let rows = vec![text_node("one"), text_node("two"), text_node("three")];
    let tree: Tree = group(Some(&line("Recent")), rows);
    assert_eq!(texts(&tree), ["Recent", "one", "two", "three"]);
    let hairlines = nodes(&tree)
        .into_iter()
        .filter(
            |node| matches!(node, Primitive::Div(div) if div.look.base.fill == Some(Fill::Line)),
        )
        .count();
    assert_eq!(hairlines, 2);
    assert!(checks_clean(&tree));
}

#[test]
fn a_group_without_a_title_is_its_body() {
    let tree: Tree = group(None, vec![text_node("only")]);
    let Primitive::Div(body) = &tree else {
        panic!("a group is a div");
    };
    assert_eq!(body.look.base.fill, Some(Fill::Surface));
}

#[test]
fn a_divider_runs_across_its_parents_axis() {
    let in_column: Tree = divider(crate::tokens::Axis::Vertical);
    let in_row: Tree = divider(crate::tokens::Axis::Horizontal);
    let size = |tree: &Tree| match tree {
        Primitive::Div(div) => div.sizing.size,
        _ => panic!("a divider is a div"),
    };
    assert_eq!(size(&in_column).height, Size::Points(1.0));
    assert_eq!(size(&in_row).width, Size::Points(1.0));
}

#[test]
fn a_spacer_takes_the_free_room() {
    let tree: Tree = spacer();
    let Primitive::Div(div) = &tree else {
        panic!("a spacer is a div");
    };
    assert_eq!(div.sizing.grow, 1.0);
}

// =========================================================
// Facts and the status line
// =========================================================

fn sample_facts() -> Vec<Fact> {
    vec![
        Fact {
            label: line("Size"),
            value: FactValue::Text(line("2 KB")),
        },
        Fact {
            label: line("Copied"),
            value: FactValue::Time {
                unix_seconds: 1_764_201_600,
            },
        },
    ]
}

#[test]
fn facts_as_rows_put_each_label_before_its_value() {
    let tree: Tree = facts(sample_facts(), FactsLayout::Rows);
    assert_eq!(texts(&tree), ["Size", "2 KB", "Copied"]);
    assert!(
        nodes(&tree)
            .iter()
            .any(|node| matches!(node, Primitive::Time(_)))
    );
    assert!(checks_clean(&tree));
}

#[test]
fn facts_as_cells_wrap_at_their_width() {
    let tree: Tree = facts(sample_facts(), FactsLayout::Cells);
    let Primitive::Div(grid) = &tree else {
        panic!("facts are a div");
    };
    assert!(grid.layout.wrap);
    assert_eq!(
        grid.layout.row_gap,
        Some(crate::Space::Points(FACT_ROW_GAP))
    );
    let Primitive::Div(cell) = &grid.children[0] else {
        panic!("a cell is a div");
    };
    assert_eq!(cell.sizing.size.width, Size::Points(FACT_CELL_WIDTH));
    assert!(checks_clean(&tree));
}

#[test]
fn a_status_line_is_one_muted_line() {
    let tree: Tree = status_line(&line("3 items"));
    assert_eq!(texts(&tree), ["3 items"]);
    let tone = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Text(text) => Some((text.tone, text.max_lines)),
        _ => None,
    });
    assert_eq!(tone, Some((Tone::Muted, Some(1))));
}
