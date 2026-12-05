// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::tokens::{Color, IconSize, Scale, Step};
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
                scale: Scale::Accent,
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
    assert_eq!(row.look.base.border.left, Some(Color::Clear));
    let selected = row.look.selected.expect("a selected look");
    assert_eq!(selected.fill, Some(Color::Selection));
    assert_eq!(selected.border.left, Some(Color::Accent(Step::of(9))));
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
        .filter(|node| matches!(node, Primitive::Icon(icon) if icon.size == IconSize::Lg))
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
fn a_badge_is_its_label_on_step_3_of_its_scale() {
    let tree: Tree = badge(&line("Beta"), Scale::Warning);
    let Primitive::Div(frame) = &tree else {
        panic!("a badge is a div");
    };
    assert_eq!(frame.look.base.fill, Some(Color::Warning(Step::of(3))));
    assert_eq!(frame.sizing.size.height, Size::Points(BADGE_HEIGHT));
    assert_eq!(texts(&tree), ["Beta"]);
    assert!(checks_clean(&tree));
}

#[test]
fn a_neutral_badge_writes_its_label_in_the_secondary_text() {
    let tree: Tree = badge(&line("Draft"), Scale::Neutral);
    let color = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Text(text) => Some(text.color),
        _ => None,
    });
    assert_eq!(color, Some(Color::TextSecondary));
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
        Some(Color::Selection)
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
            |node| matches!(node, Primitive::Div(div) if div.look.base.fill == Some(Color::Border)),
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
    assert_eq!(body.look.base.fill, Some(Color::Surface));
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
    let color = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Text(text) => Some((text.color, text.max_lines)),
        _ => None,
    });
    assert_eq!(color, Some((Color::TextSecondary, Some(1))));
}

// =========================================================
// Controls
// =========================================================

fn delete_button() -> Button<String> {
    Button {
        kind: ButtonKind::Destructive,
        ..Button::new(
            "delete",
            line("Delete"),
            crate::Actions::new().primary("Delete", "delete".to_owned()),
        )
    }
}

fn frame_of(tree: &Tree) -> &crate::primitives::DivProps<Tree> {
    let Primitive::Actionable(actionable) = tree else {
        panic!("a button is an actionable: {tree:?}");
    };
    let Primitive::Div(frame) = &actionable.child else {
        panic!("a button's child is its frame");
    };
    frame
}

#[test]
fn a_button_is_an_actionable_whose_frame_follows_its_kind() {
    let primary: Tree = button(Button {
        kind: ButtonKind::Primary,
        ..Button::new("save", line("Save"), crate::Actions::new())
    });
    let frame = frame_of(&primary);
    assert_eq!(frame.look.base.fill, Some(Color::Accent(Step::of(9))));
    assert_eq!(
        frame.look.hover.and_then(|s| s.fill),
        Some(Color::Accent(Step::of(10)))
    );
    assert_eq!(frame.sizing.size.height, Size::Points(BUTTON_HEIGHT));
    let color = nodes(&primary).into_iter().find_map(|node| match node {
        Primitive::Text(text) => Some(text.color),
        _ => None,
    });
    assert_eq!(color, Some(Color::Contrast(Scale::Accent)));
    assert!(checks_clean(&primary));

    let outline: Tree = button(Button::new("cancel", line("Cancel"), crate::Actions::new()));
    let frame = frame_of(&outline);
    assert_eq!(frame.look.base.fill, None);
    assert_eq!(frame.look.base.border.top, Some(Color::Border));
    assert_eq!(
        frame.look.focused.and_then(|s| s.border.top),
        Some(Color::Accent(Step::of(9)))
    );
}

#[test]
fn a_disabled_button_keeps_its_base_look() {
    let tree: Tree = button(Button {
        disabled: true,
        ..delete_button()
    });
    let frame = frame_of(&tree);
    assert_eq!(frame.look.hover, None);
    assert_eq!(frame.look.pressed, None);
    let Primitive::Actionable(actionable) = &tree else {
        unreachable!("checked in frame_of");
    };
    assert!(actionable.disabled);
}

#[test]
fn an_empty_state_with_an_action_is_selectable() {
    let with_action: Tree = empty_state(EmptyState {
        key: "empty".into(),
        icon: Some(Icon::HeroIcon("inbox".into())),
        title: line("No clips yet"),
        description: Some(line("Copy something to see it here.")),
        actions: crate::Actions::new().primary("Open settings", "settings".to_owned()),
    });
    assert!(matches!(with_action, Primitive::Actionable(_)));
    assert_eq!(
        texts(&with_action),
        ["No clips yet", "Copy something to see it here."]
    );
    assert!(checks_clean(&with_action));

    let bare: Tree = empty_state(EmptyState {
        key: "empty".into(),
        icon: None,
        title: line("No matches"),
        description: None,
        actions: crate::Actions::new(),
    });
    assert!(matches!(bare, Primitive::Div(_)));
}

#[test]
fn a_dialog_is_an_overlay_with_its_buttons_as_the_active_group() {
    let tree: Tree = dialog(Dialog {
        title: line("Delete this clip?"),
        body: None,
        buttons: vec![
            Button::new("cancel", line("Cancel"), crate::Actions::new()),
            delete_button(),
        ],
        dismiss: Some("cancel".to_owned()),
    });
    let Primitive::Overlay(overlay) = &tree else {
        panic!("a dialog is an overlay");
    };
    assert_eq!(overlay.label, "Delete this clip?");
    let group = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Tabgroup(group) => Some(group.active),
        _ => None,
    });
    assert_eq!(group, Some(true));
    assert_eq!(texts(&tree), ["Delete this clip?", "Cancel", "Delete"]);
    assert!(checks_clean(&tree));
}

// =========================================================
// Split with detail
// =========================================================

#[test]
fn a_split_puts_the_list_at_its_share_beside_the_scrolling_detail() {
    let list = list_entry(ListEntry::new("one", line("One")));
    let detail = Detail {
        key: "detail-one".into(),
        content: vec![text_node("The whole clip")],
        facts: sample_facts(),
    };
    let tree: Tree = split(list, detail, Share::Third);
    let Primitive::Div(row) = &tree else {
        panic!("a split is a div");
    };
    let Primitive::Div(list_pane) = &row.children[0] else {
        panic!("the list pane is a div");
    };
    assert_eq!(list_pane.sizing.size.width, Size::Fraction(1.0 / 3.0));
    let scrolled = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Div(div) if div.scroll_from_field => Some(div),
        _ => None,
    });
    let scrolled = scrolled.expect("the detail scrolls from the field");
    assert_eq!(scrolled.key.as_deref(), Some("detail-one"));
    assert_eq!(
        texts(&tree),
        ["One", "The whole clip", "Size", "2 KB", "Copied"]
    );
    assert!(checks_clean(&tree));
}

#[test]
fn a_detail_image_takes_a_third_of_its_row_in_a_four_by_three_box() {
    let image = crate::primitives::ImageProps {
        source: crate::primitives::ImageSource::Asset("preview.png".into()),
        alt: crate::primitives::Alt::Decorative,
        fit: Default::default(),
    };
    let tree: Tree = detail_image(image);
    let Primitive::Div(frame) = &tree else {
        panic!("the image stands in a div");
    };
    assert_eq!(frame.sizing.size.width, Size::Fraction(1.0 / 3.0));
    assert_eq!(frame.sizing.max.width, Size::Points(DETAIL_IMAGE_MAX_WIDTH));
    assert_eq!(frame.sizing.aspect, Some(4.0 / 3.0));
    assert!(checks_clean(&tree));
}

// =========================================================
// Code
// =========================================================

fn block(text: &str) -> crate::text::Block {
    crate::text::Block::new(text).expect("a test's block fits")
}

#[test]
fn unwrapped_code_is_a_list_of_one_row_a_line() {
    let tree: Tree = code(
        "source",
        line("Source"),
        &block("fn main() {\n\tprintln!();\n}"),
        false,
    );
    let Primitive::VirtualList(list) = &tree else {
        panic!("unwrapped code is a virtual list");
    };
    assert_eq!(list.row_height, CODE_LINE_HEIGHT);
    assert_eq!(list.rows.len(), 3);
    assert_eq!(list.total, None, "a list sent whole has no total");
    assert_eq!(
        texts(&tree),
        ["fn main() {", "\tprintln!();", "}", ""],
        "the lines, then the placeholder"
    );
    assert!(checks_clean(&tree));
}

#[test]
fn unwrapped_code_scrolls_sideways_to_whole_lines() {
    let tree: Tree = code("source", line("Source"), &block("a long line"), false);
    let Primitive::VirtualList(list) = &tree else {
        panic!("unwrapped code is a virtual list");
    };
    assert!(list.scroll_x);
    for node in nodes(&tree) {
        if let Primitive::Text(text) = node {
            assert!(!text.wrap, "a line keeps whole");
            assert_eq!(text.max_lines, None, "and ends in no ellipsis");
        }
    }
}

#[test]
fn long_code_sends_its_first_rows_and_the_count_of_all() {
    let long = (0..2_000)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let tree: Tree = code("source", line("Source"), &block(&long), false);
    let Primitive::VirtualList(list) = &tree else {
        panic!("unwrapped code is a virtual list");
    };
    assert_eq!(list.rows.len(), crate::check::LIST_ROWS);
    assert_eq!(list.total, Some(2_000));
}

#[test]
fn wrapped_code_is_one_text_in_a_scrolling_div() {
    let tree: Tree = code("source", line("Source"), &block("a\nb"), true);
    let Primitive::Div(area) = &tree else {
        panic!("wrapped code is a div");
    };
    assert!(area.overflow.y.scrolls());
    assert_eq!(area.key.as_deref(), Some("source"));
    assert_eq!(texts(&tree), ["a\nb"]);
    assert!(checks_clean(&tree));
}

// =========================================================
// Progress, spinner, placeholders
// =========================================================

#[test]
fn progress_fills_its_track_to_the_fraction_or_slides_without_one() {
    let known: Tree = progress(Some(&line("Copying")), Some(0.25));
    assert_eq!(texts(&known), ["Copying"]);
    assert!(nodes(&known).into_iter().any(|node| matches!(
        node,
        Primitive::Div(div) if div.sizing.size.width == Size::Fraction(0.25)
    )));
    assert!(checks_clean(&known));

    let unknown: Tree = progress(None, None);
    assert!(nodes(&unknown).into_iter().any(|node| matches!(
        node,
        Primitive::Animate(animate) if animate.animation == crate::tokens::Animation::Slide
    )));
    let over: Tree = progress(None, Some(3.0));
    assert!(checks_clean(&over), "a fraction past 1 is held at 1");
}

#[test]
fn a_spinner_turns_an_icon() {
    let tree: Tree = spinner();
    let Primitive::Animate(animate) = &tree else {
        panic!("a spinner is an animate");
    };
    assert_eq!(animate.animation, crate::tokens::Animation::Spin);
    assert!(matches!(animate.child, Primitive::Icon(_)));
}

#[test]
fn every_placeholder_pulses_in_the_placeholder_fill() {
    let placeholders: [Tree; 4] = [
        placeholder_entry(EntrySize::Double),
        placeholder_cell(),
        placeholder_block(),
        placeholder_detail(),
    ];
    for tree in &placeholders {
        assert!(
            matches!(tree, Primitive::Animate(animate) if animate.animation == crate::tokens::Animation::Pulse),
            "{tree:?}"
        );
        assert!(nodes(tree).into_iter().any(|node| matches!(
            node,
            Primitive::Div(div) if div.look.base.fill == Some(Color::Placeholder)
        )));
        assert!(checks_clean(tree));
    }
}
