// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::RowSource;
use crate::tokens::{BorderSides, Color, Family, IconSize, Scale, Step, TextSize};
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
        Primitive::VirtualList(list) => list
            .rows
            .built()
            .iter()
            .chain([&list.placeholder])
            .collect(),
        Primitive::VirtualGrid(grid) => grid
            .cells
            .built()
            .iter()
            .chain([&grid.placeholder])
            .collect(),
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
        icon: Some(Icon::Hero("clipboard".into())),
        subtitle: Some(Subtitle::Text(line("Copied from the terminal"))),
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
            Accessory::Icon(Icon::Hero("star".into())),
        ],
        title_highlights: vec![0, 1],
        ..ListEntry::new("clip-1", line("cargo test"))
    }
}

/// The host builds the result rows with `list_entry` from offsets its
/// matcher and the gadgets gave, and no check sees those trees, so the
/// entry sorts and dedups them into the ascending offsets a text takes.
#[test]
fn a_list_entry_sorts_and_dedups_its_highlights() {
    let tree: Tree = list_entry(ListEntry {
        subtitle: Some(Subtitle::Text(line("from the terminal"))),
        title_highlights: vec![4, 1, 1, 0],
        subtitle_highlights: vec![2, 2],
        ..ListEntry::new("clip-1", line("cargo test"))
    });
    let highlights: Vec<Vec<u32>> = nodes(&tree)
        .into_iter()
        .filter_map(|node| match node {
            Primitive::Text(text) => Some(text.highlights.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(highlights, [vec![0, 1, 4], vec![2]]);
    assert!(checks_clean(&tree));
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
fn a_list_entry_hands_its_query_preview_to_its_actionable() {
    let tree: Tree = list_entry(ListEntry {
        query_preview: Some(line("12*7")),
        ..ListEntry::new("history-3", line("84"))
    });
    let Primitive::Actionable(actionable) = &tree else {
        panic!("an entry is an actionable: {tree:?}");
    };
    assert_eq!(actionable.query_preview, Some(line("12*7")));
    assert!(checks_clean(&tree));

    let plain: Tree = list_entry(full_entry());
    let Primitive::Actionable(actionable) = &plain else {
        panic!("an entry is an actionable");
    };
    assert_eq!(actionable.query_preview, None);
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
    assert_eq!(row.look.base.border, Some(Color::Clear));
    assert_eq!(row.look.base.border_sides, Some(BorderSides::LEFT));
    let selected = row.look.selected.expect("a selected look");
    assert_eq!(selected.fill, Some(Color::Selection));
    assert_eq!(selected.border, Some(Color::Accent(Step::of(9))));
    assert_eq!(selected.border_sides, None);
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
    let entry_icons = nodes(&tree)
        .into_iter()
        .filter(|node| matches!(node, Primitive::Icon(icon) if icon.size == ENTRY_ICON_SIZE))
        .count();
    assert_eq!(entry_icons, 1, "only the entry's own icon fills the box");
}

/// The icon of an entry that shows `icon`.
fn entry_icon(icon: Icon) -> crate::primitives::IconProps {
    let tree: Tree = list_entry(ListEntry {
        icon: Some(icon),
        ..ListEntry::new("one", line("One"))
    });
    nodes(&tree)
        .into_iter()
        .find_map(|node| match node {
            Primitive::Icon(icon) => Some(icon.clone()),
            _ => None,
        })
        .expect("the entry shows its icon")
}

fn every_kind_of_icon() -> [Icon; 5] {
    [
        Icon::Hero("clipboard".into()),
        Icon::Emoji("📋".into()),
        Icon::Data("data:image/png;base64,AA==".into()),
        Icon::Asset("icon.png".into()),
        Icon::App("com.apple.Safari".into()),
    ]
}

#[test]
fn every_list_entry_icon_is_drawn_in_the_secondary_text() {
    for icon in every_kind_of_icon() {
        assert_eq!(
            entry_icon(icon.clone()).color,
            Color::TextSecondary,
            "{icon:?}"
        );
    }
}

#[test]
fn every_kind_of_list_entry_icon_fills_its_36_point_box() {
    assert_eq!(ENTRY_ICON_BOX, 36.0);
    assert_eq!(ENTRY_ICON_SIZE, IconSize::Xl);
    for icon in every_kind_of_icon() {
        assert_eq!(entry_icon(icon.clone()).size, IconSize::Xl, "{icon:?}");
    }
}

/// The row of an entry: the div inside its actionable.
fn entry_row(tree: &Tree) -> &crate::primitives::DivProps<Tree> {
    let Primitive::Actionable(actionable) = tree else {
        panic!("an entry is an actionable: {tree:?}");
    };
    let Primitive::Div(row) = &actionable.child else {
        panic!("the entry's child is its row");
    };
    row
}

#[test]
fn a_compact_list_entry_is_44_points_high_around_its_36_point_icon_box() {
    let tree: Tree = list_entry(ListEntry {
        icon: Some(Icon::Hero("clipboard".into())),
        subtitle: Some(Subtitle::Text(line("Copied from the terminal"))),
        size: EntrySize::Compact,
        ..ListEntry::new("one", line("One"))
    });
    let row = entry_row(&tree);
    assert_eq!(row.sizing.size.height, Size::Points(44.0));
    let Primitive::Div(icon_box) = &row.children[0] else {
        panic!("the row starts with the icon box");
    };
    assert_eq!(
        (icon_box.sizing.size.width, icon_box.sizing.size.height),
        (Size::Points(36.0), Size::Points(36.0))
    );
    let subtitle_lines = nodes(&tree)
        .into_iter()
        .filter_map(|node| match node {
            Primitive::Text(text) if text.text.as_str() == "Copied from the terminal" => {
                text.max_lines
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(subtitle_lines, [1]);
}

#[test]
fn a_time_subtitle_stands_under_the_title_in_the_subtitle_text() {
    use crate::tokens::{TextSize, TimeStyle};
    let tree: Tree = list_entry(ListEntry {
        subtitle: Some(Subtitle::Time {
            unix_seconds: 1_764_201_600,
        }),
        subtitle_highlights: vec![0, 1],
        text: EntryText::Small,
        ..ListEntry::new("clip", line("cargo test"))
    });
    let row = entry_row(&tree);
    let [Primitive::Div(column)] = &row.children[..] else {
        panic!(
            "a bare entry's row holds its texts alone: {:?}",
            row.children
        );
    };
    let [Primitive::Text(title), Primitive::Time(time)] = &column.children[..] else {
        panic!("the time stands under the title: {:?}", column.children);
    };
    assert_eq!(
        (title.text.as_str(), title.size),
        ("cargo test", TextSize::Sm)
    );
    assert_eq!(time.unix_seconds, 1_764_201_600);
    assert_eq!(time.style, TimeStyle::Relative);
    assert_eq!(time.size, TextSize::Xs);
    assert_eq!(time.color, Color::TextSecondary);
    assert!(checks_clean(&tree));
}

#[test]
fn a_list_entry_marks_the_matches_in_its_title_and_its_subtitle() {
    let tree: Tree = list_entry(ListEntry {
        subtitle: Some(Subtitle::Text(line("Copied from the terminal"))),
        title_highlights: vec![0, 1],
        subtitle_highlights: vec![7, 8],
        ..ListEntry::new("clip", line("cargo test"))
    });
    let highlights: Vec<Vec<u32>> = nodes(&tree)
        .into_iter()
        .filter_map(|node| match node {
            Primitive::Text(props) => Some(props.highlights.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(highlights, [vec![0, 1], vec![7, 8]]);
}

#[test]
fn a_small_list_entry_sets_its_title_in_sm_and_its_subtitle_in_xs() {
    let sizes = |text: EntryText| -> Vec<crate::tokens::TextSize> {
        let tree: Tree = list_entry(ListEntry {
            subtitle: Some(Subtitle::Text(line("A subtitle"))),
            text,
            ..ListEntry::new("one", line("One"))
        });
        nodes(&tree)
            .into_iter()
            .filter_map(|node| match node {
                Primitive::Text(props) => Some(props.size),
                _ => None,
            })
            .collect()
    };
    use crate::tokens::TextSize;
    assert_eq!(sizes(EntryText::Regular), [TextSize::Base, TextSize::Sm]);
    assert_eq!(sizes(EntryText::Small), [TextSize::Sm, TextSize::Xs]);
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
    let tree: Tree = badge(line("Beta"), Scale::Warning);
    let Primitive::Div(frame) = &tree else {
        panic!("a badge is a div");
    };
    assert_eq!(frame.look.base.fill, Some(Color::Warning(Step::of(3))));
    assert_eq!(frame.sizing.size.height, Size::Points(BADGE_HEIGHT));
    assert_eq!(texts(&tree), ["Beta"]);
    assert!(checks_clean(&tree));
}

/// The light selection fill is step 3 of the accent too, so a badge on
/// step 3 would vanish in a selected row. Only that state moves up a step.
#[test]
fn a_badge_in_a_selected_row_takes_step_4_of_its_scale() {
    for (scale, step_3, step_4) in [
        (
            Scale::Accent,
            Color::Accent(Step::of(3)),
            Color::Accent(Step::of(4)),
        ),
        (
            Scale::Warning,
            Color::Warning(Step::of(3)),
            Color::Warning(Step::of(4)),
        ),
    ] {
        let tree: Tree = badge(line("Team"), scale);
        let Primitive::Div(frame) = &tree else {
            panic!("a badge is a div");
        };
        assert_eq!(frame.look.base.fill, Some(step_3));
        let selected = frame
            .look
            .selected
            .as_ref()
            .expect("a badge styles its selected state");
        assert_eq!(selected.fill, Some(step_4));
        assert_eq!(frame.look.hover, None);
        assert_eq!(frame.look.pressed, None);
    }
}

#[test]
fn a_neutral_badge_writes_its_label_in_the_secondary_text() {
    let tree: Tree = badge(line("Draft"), Scale::Neutral);
    let color = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Text(text) => Some(text.color),
        _ => None,
    });
    assert_eq!(color, Some(Color::TextSecondary));
}

/// The label of a danger badge is error text and that of an accent badge
/// accent text, so each takes its scale's text step, as the host's error
/// and accent text do.
#[test]
fn a_danger_and_an_accent_badge_write_their_label_on_the_text_step() {
    let label_colour = |scale| {
        let tree: Tree = badge(line("Failed"), scale);
        nodes(&tree).into_iter().find_map(|node| match node {
            Primitive::Text(text) => Some(text.color),
            _ => None,
        })
    };
    assert_eq!(
        label_colour(Scale::Danger),
        Some(Color::Danger(Step::of(11)))
    );
    assert_eq!(
        label_colour(Scale::Accent),
        Some(Color::Accent(Step::of(11)))
    );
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
    assert_eq!(frame.sizing.min.height, Size::Points(MIN_CARD_HEIGHT));
    assert_eq!(frame.sizing.max.height, Size::Points(MAX_CARD_HEIGHT));
    assert_eq!(
        frame.look.selected.and_then(|style| style.fill),
        Some(Color::Selection)
    );
    assert_eq!(texts(&tree), ["2 + 2 = 4"]);
    assert!(checks_clean(&tree));
}

/// The card centres a short child with room that grows on both sides of
/// it, not by centring the column: a centred column cuts a tall child at
/// both ends and lets it shrink. The child stands in a box that does not
/// shrink, so a tall child keeps its start and the card's clip takes its
/// end.
#[test]
fn a_card_keeps_a_tall_childs_start_and_clips_its_end() {
    let tree: Tree = card(text_node("2 + 2 = 4"));
    let Primitive::Div(frame) = &tree else {
        panic!("a card is a div");
    };
    assert_eq!(frame.layout.justify, crate::tokens::Justify::Start);
    assert_eq!(frame.overflow.y, crate::tokens::OverflowMode::Hidden);
    let [
        Primitive::Div(before),
        Primitive::Div(holder),
        Primitive::Div(after),
    ] = &frame.children[..]
    else {
        panic!("room, the child's box, room: {:?}", frame.children);
    };
    assert_eq!((before.sizing.grow, after.sizing.grow), (1.0, 1.0));
    assert!(before.children.is_empty() && after.children.is_empty());
    assert_eq!(holder.sizing.shrink, 0.0);
    assert_eq!(holder.layout.axis, Axis::Vertical);
    assert_eq!(holder.layout.align, Align::Stretch);
    assert_eq!(texts(&tree), ["2 + 2 = 4"]);
}

/// The path of the first text in `tree`, whose own path is `here`, as the
/// renderer and the host name it.
fn text_path(tree: &Tree, here: String) -> Option<String> {
    let children: Vec<&Tree> = match tree {
        Primitive::Text(_) => return Some(here),
        Primitive::Div(div) => div.children.iter().collect(),
        Primitive::Actionable(actionable) => vec![&actionable.child],
        _ => Vec::new(),
    };
    children
        .into_iter()
        .enumerate()
        .find_map(|(position, child)| {
            text_path(
                child,
                crate::path::child(&here, crate::path::key_of(child), position),
            )
        })
}

/// A host that indexed a tree alone names its root `/#0`; drawn inside a
/// card, the same root stands one step below `card_child_parent`.
#[test]
fn the_cards_child_is_the_first_child_of_its_parent_path() {
    let content = text_node("4");
    let alone = text_path(&content, crate::path::child("", None, 0));
    assert_eq!(alone.as_deref(), Some("/#0"));

    let tree: Tree = card(content);
    let card_path = crate::path::child("inline:calculator", None, 0);
    let drawn = text_path(&tree, card_path.clone()).expect("the card holds the text");
    assert_eq!(drawn, format!("{}/#0", card_child_parent(&card_path)));
}

#[test]
fn a_group_puts_a_hairline_between_its_children_under_its_title() {
    let rows = vec![text_node("one"), text_node("two"), text_node("three")];
    let tree: Tree = group(Some(line("Recent")), rows);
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
fn a_divider_draws_the_line_its_name_says() {
    let in_column: Tree = horizontal_divider();
    let in_row: Tree = vertical_divider();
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

#[test]
fn a_column_stacks_its_children_across_its_width_inside_its_padding() {
    let tree: Tree = column(Column {
        gap: 12.0,
        padding: Edges {
            top: 16.0,
            right: 14.0,
            bottom: 12.0,
            left: 10.0,
        },
        ..Column::new(vec![text_node("one"), text_node("two")])
    });
    let Primitive::Div(column) = &tree else {
        panic!("a column is a div");
    };
    assert_eq!(column.layout.axis, crate::tokens::Axis::Vertical);
    assert_eq!(column.layout.align, crate::tokens::Align::Stretch);
    assert_eq!(column.layout.gap, Space::Points(12.0));
    assert_eq!(
        column.layout.padding,
        Edges {
            top: Space::Points(16.0),
            right: Space::Points(14.0),
            bottom: Space::Points(12.0),
            left: Space::Points(10.0),
        },
        "each side in points where it was given"
    );
    assert_eq!(column.sizing, crate::primitives::Sizing::default());
    assert_eq!(texts(&tree), ["one", "two"]);
    assert!(checks_clean(&tree));
}

#[test]
fn the_whole_view_area_is_the_plain_div_an_author_can_write() {
    let content: Tree = text_node("Notes");
    let by_hand = Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            align: Align::Stretch,
            ..Layout::default()
        },
        sizing: Sizing {
            min: Dimensions {
                width: Size::Auto,
                height: Size::Fraction(1.0),
            },
            ..Sizing::default()
        },
        children: vec![content.clone()],
        ..DivProps::default()
    });

    assert_eq!(whole_view_area(content), by_hand);
}

#[test]
fn a_filling_column_takes_the_free_height_and_may_get_shorter_than_its_content() {
    let tree: Tree = column(Column {
        fill: true,
        ..Column::new(vec![text_node("one"), text_node("two")])
    });
    let Primitive::Div(column) = &tree else {
        panic!("a column is a div");
    };
    assert_eq!(
        column.sizing,
        crate::primitives::Sizing {
            grow: 1.0,
            min: Dimensions {
                width: Size::Auto,
                height: Size::Points(0.0),
            },
            ..crate::primitives::Sizing::default()
        }
    );
    assert!(checks_clean(&tree));
}

#[test]
fn a_scroll_area_takes_the_free_height_and_scrolls_it_without_taking_the_field() {
    let tree: Tree = scroll_area("clip-1", vec![text_node("one"), text_node("two")]);
    let Primitive::Div(area) = &tree else {
        panic!("a scroll area is a div");
    };
    assert_eq!(area.key.as_deref(), Some("clip-1"));
    assert_eq!(area.layout.axis, crate::tokens::Axis::Vertical);
    assert_eq!(area.layout.align, crate::tokens::Align::Stretch);
    assert_eq!(
        area.layout.padding,
        Edges::default(),
        "no padding of its own"
    );
    assert_eq!(area.sizing.grow, 1.0);
    assert_eq!(area.sizing.min.height, Size::Points(0.0));
    assert_eq!(
        area.overflow,
        crate::tokens::Overflow {
            x: crate::tokens::OverflowMode::Hidden,
            y: crate::tokens::OverflowMode::Auto,
        }
    );
    assert!(
        !area.scrolled_by_search_field,
        "an area is marked on purpose, so a view may hold several"
    );
    assert_eq!(texts(&tree), ["one", "two"]);
    assert!(checks_clean(&tree));
}

#[test]
fn an_area_marked_by_its_builder_method_is_scrolled_by_the_search_field() {
    let marked: Tree = scroll_area("clip-1", vec![text_node("one")]).scrolled_by_search_field();
    let Primitive::Div(area) = &marked else {
        panic!("a scroll area is a div");
    };
    assert!(area.scrolled_by_search_field);
    assert!(checks_clean(&marked));

    let text: Tree = text_node("one");
    assert_eq!(
        text.clone().scrolled_by_search_field(),
        text,
        "only a div takes the mark"
    );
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

/// The size of every text and time of `tree`, in document order.
fn text_sizes(tree: &Tree) -> Vec<TextSize> {
    nodes(tree)
        .into_iter()
        .filter_map(|node| match node {
            Primitive::Text(text) => Some(text.size),
            Primitive::Time(time) => Some(time.size),
            _ => None,
        })
        .collect()
}

#[test]
fn facts_start_as_rows_in_the_base_size() {
    let by_default: Tree = facts(Facts::new(sample_facts()));
    let spelled_out: Tree = facts(Facts {
        facts: sample_facts(),
        layout: FactsLayout::Rows,
        size: TextSize::Base,
    });
    assert_eq!(by_default, spelled_out);
    assert_eq!(text_sizes(&by_default), [TextSize::Base; 4]);
}

#[test]
fn facts_as_rows_set_label_and_value_in_the_size_given() {
    for size in [TextSize::Base, TextSize::Sm] {
        let tree: Tree = facts(Facts {
            size,
            ..Facts::new(sample_facts())
        });
        assert_eq!(
            text_sizes(&tree),
            [size; 4],
            "label and value of both facts"
        );
    }
}

#[test]
fn facts_as_cells_set_the_value_in_the_size_given_and_the_label_one_step_below() {
    let sizes_of = |size| {
        text_sizes(&facts::<String>(Facts {
            layout: FactsLayout::Cells,
            size,
            ..Facts::new(sample_facts())
        }))
    };
    let (label, value) = (TextSize::Sm, TextSize::Base);
    assert_eq!(sizes_of(TextSize::Base), [label, value, label, value]);
    let (label, value) = (TextSize::Xs, TextSize::Sm);
    assert_eq!(sizes_of(TextSize::Sm), [label, value, label, value]);
}

#[test]
fn the_statistics_of_settings_pages_are_set_in_the_size_of_a_rows_secondary_line() {
    assert_eq!(STATS_TEXT_SIZE, TextSize::Sm);
}

#[test]
fn facts_as_rows_are_a_column_of_labels_beside_a_column_of_values() {
    let tree: Tree = facts(Facts::new(sample_facts()));
    assert_eq!(texts(&tree), ["Size", "Copied", "2 KB"]);
    assert!(
        nodes(&tree)
            .iter()
            .any(|node| matches!(node, Primitive::Time(_)))
    );
    assert!(checks_clean(&tree));

    let Primitive::Div(columns) = &tree else {
        panic!("facts are a div");
    };
    assert_eq!(columns.layout.axis, Axis::Horizontal);
    assert_eq!(columns.children.len(), 2, "labels, then values");
    let (Primitive::Div(labels), Primitive::Div(values)) =
        (&columns.children[0], &columns.children[1])
    else {
        panic!("both columns are divs");
    };
    for column in [labels, values] {
        assert_eq!(column.layout.axis, Axis::Vertical);
        assert_eq!(column.children.len(), 2, "one cell per fact");
        for cell in &column.children {
            let Primitive::Div(cell) = cell else {
                panic!("a cell is a div");
            };
            assert_eq!(cell.sizing.size.height, Size::Points(FACT_ROW_HEIGHT));
        }
    }
    assert_eq!(
        labels.sizing.shrink, 0.0,
        "the label column is as wide as its widest label"
    );
    assert_eq!(values.sizing.grow, 1.0, "the values take the rest");
    assert_eq!(
        values.sizing.min.width,
        Size::Points(0.0),
        "a value that does not fit ends in an ellipsis"
    );
}

#[test]
fn facts_as_cells_wrap_at_their_width() {
    let tree: Tree = facts(Facts {
        layout: FactsLayout::Cells,
        ..Facts::new(sample_facts())
    });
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
    let tree: Tree = status_line(line("3 items"));
    assert_eq!(texts(&tree), ["3 items"]);
    let color = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Text(text) => Some((text.color, text.max_lines)),
        _ => None,
    });
    assert_eq!(color, Some((Color::TextSecondary, Some(1))));
    let Primitive::Div(line) = &tree else {
        panic!("a status line is a flex div");
    };
    assert_eq!(
        line.layout.padding,
        Edges::default(),
        "the container places the line"
    );
}

// =========================================================
// Controls
// =========================================================

fn delete_button() -> Button<String> {
    Button {
        kind: ButtonKind::Filled(Scale::Danger),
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
        kind: ButtonKind::Filled(Scale::Accent),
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
    assert_eq!(frame.look.base.border, Some(Color::Border));
    assert_eq!(frame.look.base.border_sides, None);
}

#[test]
fn a_tinted_button_sits_on_the_pale_steps_of_its_scale() {
    let tree: Tree = button(Button {
        kind: ButtonKind::Tinted(Scale::Accent),
        ..Button::new("download", line("Download"), crate::Actions::new())
    });
    let frame = frame_of(&tree);
    assert_eq!(frame.look.base.fill, Some(Color::Accent(Step::of(3))));
    assert_eq!(frame.look.base.border, Some(Color::Accent(Step::of(7))));
    assert_eq!(
        frame.look.hover.and_then(|s| s.fill),
        Some(Color::Accent(Step::of(4)))
    );
    assert_eq!(
        frame.look.pressed.and_then(|s| s.fill),
        Some(Color::Accent(Step::of(5)))
    );
    let color = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Text(text) => Some(text.color),
        _ => None,
    });
    assert_eq!(color, Some(Color::Accent(Step::of(11))));
    assert!(checks_clean(&tree));
}

#[test]
fn a_focused_button_of_every_kind_takes_the_hosts_ring_and_keeps_its_own_look() {
    let kinds = [
        ButtonKind::Filled(Scale::Accent),
        ButtonKind::Filled(Scale::Danger),
        ButtonKind::Quiet,
        ButtonKind::Outline,
        ButtonKind::Filled(Scale::Success),
        ButtonKind::Tinted(Scale::Accent),
    ];
    for kind in kinds {
        let tree: Tree = button(Button {
            kind,
            ..Button::new("save", line("Save"), crate::Actions::new())
        });
        let frame = frame_of(&tree);
        assert!(frame.look.focus_ring, "{kind:?} rings when focused");
        assert_eq!(frame.look.focused, None, "{kind:?} changes nothing else");
        assert!(checks_clean(&tree));
    }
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
    assert!(!frame.look.focus_ring);
    let Primitive::Actionable(actionable) = &tree else {
        unreachable!("checked in frame_of");
    };
    assert!(actionable.disabled);
}

#[test]
fn an_empty_state_with_actions_is_an_actionable_under_their_key() {
    let actions = crate::Actions::new().primary("Open settings", "settings".to_owned());
    let with_action: Tree = empty_state(EmptyState {
        icon: Some(Icon::Hero("inbox".into())),
        description: Some(line("Copy something to see it here.")),
        actions: Some(("empty".into(), actions.clone())),
        ..EmptyState::new(line("No clips yet"))
    });
    let Primitive::Actionable(actionable) = &with_action else {
        panic!("an empty state with actions is an actionable, got {with_action:?}");
    };
    assert_eq!(actionable.key, "empty");
    assert_eq!(actionable.label, line("No clips yet"));
    assert_eq!(actionable.actions, actions);
    assert!(!actionable.disabled);
    assert_eq!(
        texts(&with_action),
        ["No clips yet", "Copy something to see it here."]
    );
    assert!(checks_clean(&with_action));
}

#[test]
fn an_empty_state_without_actions_is_a_plain_div() {
    let bare: Tree = empty_state(EmptyState::new(line("No matches")));
    assert!(matches!(bare, Primitive::Div(_)), "got {bare:?}");
    assert_eq!(texts(&bare), ["No matches"]);
    assert!(checks_clean(&bare));
}

#[test]
fn an_empty_state_with_a_key_and_no_actions_is_still_an_actionable() {
    // The key asks for the actionable; one without actions shows the
    // selection and runs nothing.
    let tree: Tree = empty_state(EmptyState {
        actions: Some(("empty".into(), crate::Actions::new())),
        ..EmptyState::new(line("No matches"))
    });
    let Primitive::Actionable(actionable) = &tree else {
        panic!("an empty state with a key is an actionable, got {tree:?}");
    };
    assert_eq!(actionable.key, "empty");
    assert!(actionable.actions.is_empty());
    assert!(checks_clean(&tree));
}

#[test]
fn a_filled_button_is_on_step_9_of_its_scale_with_the_scales_contrast() {
    let tree: Tree = button(Button {
        kind: ButtonKind::Filled(Scale::Warning),
        ..Button::new("replace", line("Replace"), crate::Actions::new())
    });
    let frame = frame_of(&tree);
    assert_eq!(frame.look.base.fill, Some(Color::Warning(Step::of(9))));
    assert_eq!(
        frame.look.hover.and_then(|s| s.fill),
        Some(Color::Warning(Step::of(10)))
    );
    let color = nodes(&tree).into_iter().find_map(|node| match node {
        Primitive::Text(text) => Some(text.color),
        _ => None,
    });
    assert_eq!(color, Some(Color::Contrast(Scale::Warning)));

    // Danger keeps its fill under the pointer, as a destructive button.
    let danger: Tree = button(Button {
        kind: ButtonKind::Filled(Scale::Danger),
        ..Button::new("delete", line("Delete"), crate::Actions::new())
    });
    let destructive: Tree = button(delete_button());
    assert_eq!(frame_of(&danger).look, frame_of(&destructive).look);
}

/// The dialog that asks before a clip is deleted, in `tone`, with `icon`
/// and with Cancel when `cancel` is set.
fn delete_dialog(tone: Scale, icon: Option<Icon>, cancel: bool) -> Tree {
    dialog(Dialog {
        key: "delete-clip".into(),
        tone,
        icon,
        title: line("Delete this clip?"),
        message: Some(Block::sanitized("It cannot be undone.")),
        confirm: DialogAction {
            label: line("Delete"),
            message: "delete".to_owned(),
        },
        cancel: cancel.then(|| DialogAction {
            label: line("Cancel"),
            message: "keep".to_owned(),
        }),
    })
}

/// The buttons of a dialog, from the left, and whether their group takes
/// the search field's arrows.
fn dialog_buttons(tree: &Tree) -> (Vec<&Tree>, bool) {
    let group = nodes(tree)
        .into_iter()
        .find_map(|node| match node {
            Primitive::Tabgroup(group) => Some(group),
            _ => None,
        })
        .expect("a dialog's buttons are a tabgroup");
    let buttons = nodes(&group.child)
        .into_iter()
        .filter(|node| matches!(node, Primitive::Actionable(_)))
        .collect();
    (buttons, group.active)
}

#[test]
fn a_dialog_is_an_overlay_named_by_its_title_with_its_buttons_as_the_active_group() {
    let tree = delete_dialog(Scale::Danger, None, true);
    let Primitive::Overlay(overlay) = &tree else {
        panic!("a dialog is an overlay");
    };
    assert_eq!(overlay.label, "Delete this clip?");
    let (buttons, active) = dialog_buttons(&tree);
    assert!(active);
    assert_eq!(buttons.len(), 2);
    assert_eq!(
        texts(&tree),
        [
            "Delete this clip?",
            "It cannot be undone.",
            "Cancel",
            "Delete"
        ]
    );
    assert!(checks_clean(&tree));
}

#[test]
fn a_dialogs_title_is_semibold_over_its_message_in_the_secondary_text() {
    let tree = delete_dialog(Scale::Danger, None, true);
    let styles: Vec<(Weight, Color)> = nodes(&tree)
        .into_iter()
        .filter_map(|node| match node {
            Primitive::Text(text) => Some((text.weight, text.color)),
            _ => None,
        })
        .take(2)
        .collect();
    assert_eq!(
        styles,
        [
            (Weight::Semibold, Color::Text),
            (Weight::Regular, Color::TextSecondary)
        ]
    );
}

#[test]
fn a_dialogs_icon_is_large_in_step_9_of_its_tone() {
    let tree = delete_dialog(Scale::Danger, Some(Icon::Hero("trash".into())), true);
    let icons: Vec<(IconSize, Color)> = nodes(&tree)
        .into_iter()
        .filter_map(|node| match node {
            Primitive::Icon(icon) => Some((icon.size, icon.color)),
            _ => None,
        })
        .collect();
    assert_eq!(icons, [(IconSize::Lg, Color::Danger(Step::of(9)))]);
    assert!(checks_clean(&tree));

    let without = delete_dialog(Scale::Danger, None, true);
    assert!(
        !nodes(&without)
            .into_iter()
            .any(|node| matches!(node, Primitive::Icon(_)))
    );
}

/// How the head of `tree`, the row of the icon and the texts, aligns
/// them across.
fn head_align(tree: &Tree) -> Align {
    nodes(tree)
        .into_iter()
        .find_map(|node| match node {
            Primitive::Div(div)
                if div
                    .children
                    .iter()
                    .any(|child| matches!(child, Primitive::Icon(_))) =>
            {
                Some(div.layout.align)
            }
            _ => None,
        })
        .expect("a dialog with an icon has a head")
}

#[test]
fn a_dialogs_head_centres_a_lone_title_beside_the_icon_and_tops_one_with_a_message() {
    let warning = Some(Icon::Hero("exclamation-triangle".into()));
    let with_message = delete_dialog(Scale::Danger, warning.clone(), true);
    assert_eq!(head_align(&with_message), Align::Start);

    let title_only = dialog(Dialog {
        key: "delete-clip".into(),
        tone: Scale::Danger,
        icon: warning,
        title: line("Delete this clip?"),
        message: None,
        confirm: DialogAction {
            label: line("Delete"),
            message: "delete".to_owned(),
        },
        cancel: None,
    });
    assert_eq!(head_align(&title_only), Align::Center);
    assert_eq!(texts(&title_only), ["Delete this clip?", "Delete"]);
    assert!(checks_clean(&title_only));
}

#[test]
fn a_dialogs_confirm_button_is_filled_in_its_tone_and_its_cancel_is_outlined() {
    let expected = |kind, key: &str, label: &str, message: &str| -> Tree {
        button(Button {
            kind,
            ..Button::new(
                key,
                line(label),
                crate::Actions::new().primary(label, message.to_owned()),
            )
        })
    };
    for tone in [Scale::Danger, Scale::Accent, Scale::Success] {
        let tree = delete_dialog(tone, None, true);
        let (buttons, _) = dialog_buttons(&tree);
        let [cancel, confirm] = buttons[..] else {
            panic!("Cancel and the confirm button, got {buttons:?}");
        };
        assert_eq!(
            *cancel,
            expected(ButtonKind::Outline, "cancel", "Cancel", "keep")
        );
        assert_eq!(
            *confirm,
            expected(ButtonKind::Filled(tone), "confirm", "Delete", "delete")
        );
    }
}

#[test]
fn escape_sends_the_cancel_message_or_without_cancel_the_confirm_message() {
    let dismiss = |tree: &Tree| match tree {
        Primitive::Overlay(overlay) => overlay.dismiss.clone(),
        _ => panic!("a dialog is an overlay"),
    };

    let asking = delete_dialog(Scale::Danger, None, true);
    assert_eq!(dismiss(&asking).as_deref(), Some("keep"));

    let informing = delete_dialog(Scale::Info, None, false);
    assert_eq!(dismiss(&informing).as_deref(), Some("delete"));
    let (buttons, _) = dialog_buttons(&informing);
    assert_eq!(buttons.len(), 1, "a dialog without cancel has no Cancel");
    assert_eq!(texts(&informing).last().map(String::as_str), Some("Delete"));
}

#[test]
fn a_dialogs_buttons_start_on_confirm_so_return_runs_it() {
    for cancel in [true, false] {
        let tree = delete_dialog(Scale::Danger, None, cancel);
        let initial = nodes(&tree).into_iter().find_map(|node| match node {
            Primitive::Tabgroup(group) => Some(group.initial.clone()),
            _ => None,
        });
        assert_eq!(
            initial,
            Some(Some("confirm".to_owned())),
            "cancel: {cancel}"
        );
    }
}

// =========================================================
// List with detail
// =========================================================

/// A list with detail of two entries under the section "Today", with
/// `detail`, at a third of the width.
fn list_with_detail_of(detail: Option<Tree>) -> Tree {
    list_with_detail(ListWithDetail {
        share: Share::Third,
        ..ListWithDetail::new(history_list(), detail)
    })
}

/// The list of [`list_with_detail_of`].
fn history_list() -> List<String> {
    List {
        size: EntrySize::Compact,
        sections: vec![crate::primitives::Section {
            title: line("Today"),
            first: 0,
        }],
        ..List::new(
            "history",
            line("History"),
            vec![
                list_entry(ListEntry::new("one", line("One"))),
                list_entry(ListEntry::new("two", line("Two"))),
            ],
        )
    }
}

/// The list pane and the detail pane of a list with detail.
fn panes(
    tree: &Tree,
) -> (
    &crate::primitives::DivProps<Tree>,
    &crate::primitives::DivProps<Tree>,
) {
    let Primitive::Div(row) = tree else {
        panic!("a list with detail is a div");
    };
    let [Primitive::Div(list_pane), Primitive::Div(detail_pane)] = &row.children[..] else {
        panic!("a list with detail is two panes, got {:?}", row.children);
    };
    (list_pane, detail_pane)
}

#[test]
fn a_list_with_detail_puts_its_list_at_its_share_of_the_width() {
    let tree = list_with_detail_of(None);
    let (list_pane, _) = panes(&tree);
    assert_eq!(list_pane.sizing.size.width, Size::Fraction(1.0 / 3.0));
    assert_eq!(list_pane.sizing.shrink, 0.0, "the share holds");
    let expected: Tree = list(history_list());
    assert_eq!(list_pane.children, [expected]);
    assert!(checks_clean(&tree));
}

/// The detail as the pane holds it.
fn shown_detail(tree: &Tree) -> &crate::primitives::DivProps<Tree> {
    let (_, pane) = panes(tree);
    let [Primitive::Div(shown)] = &pane.children[..] else {
        panic!("the detail pane holds the detail");
    };
    shown
}

#[test]
fn a_list_with_detail_leaves_a_scrolling_detail_unmarked_for_the_search_field() {
    let detail = scroll_area("clip-1", vec![text_node("The whole clip")]);
    let tree = list_with_detail_of(Some(detail));
    assert!(
        !shown_detail(&tree).scrolled_by_search_field,
        "only the gadget's author marks the area the search field scrolls"
    );
    assert!(checks_clean(&tree));
}

#[test]
fn a_list_with_detail_keeps_the_mark_the_author_set_on_the_detail() {
    let detail =
        scroll_area("clip-1", vec![text_node("The whole clip")]).scrolled_by_search_field();
    let tree = list_with_detail_of(Some(detail));
    assert!(shown_detail(&tree).scrolled_by_search_field);
    assert!(checks_clean(&tree));
}

#[test]
fn the_detail_pane_takes_the_rest_behind_the_divider_without_padding_and_clips() {
    let detail = column(Column::new(vec![text_node("The whole clip")]));
    let tree = list_with_detail_of(Some(detail));
    let (_, pane) = panes(&tree);
    assert_eq!(pane.sizing.grow, 1.0);
    assert_eq!(pane.sizing.min.width, Size::Points(0.0));
    assert_eq!(pane.look.base.border, Some(Color::Divider));
    assert_eq!(pane.look.base.border_sides, Some(BorderSides::LEFT));
    assert_eq!(pane.layout.padding, Edges::default());
    assert_eq!(
        pane.overflow,
        crate::tokens::Overflow {
            x: crate::tokens::OverflowMode::Hidden,
            y: crate::tokens::OverflowMode::Hidden,
        }
    );
    assert!(checks_clean(&tree));
}

#[test]
fn the_detail_pane_stretches_its_detail_across_its_width() {
    let detail = column(Column {
        gap: 12.0,
        ..Column::new(vec![text_node("The whole clip")])
    });
    let tree = list_with_detail_of(Some(detail.clone()));
    let (_, pane) = panes(&tree);
    assert_eq!(pane.layout.axis, crate::tokens::Axis::Vertical);
    assert_eq!(
        pane.layout.align,
        crate::tokens::Align::Stretch,
        "full width"
    );
    assert_eq!(pane.children, [detail], "the pane holds the detail alone");
}

#[test]
fn a_detail_root_keeps_its_own_grow_and_min_height() {
    // A detail at its content's height, and one that grows at another
    // rate with a least height of its own: the gadget's layout either way.
    let at_content_height = column(Column::new(vec![text_node("The whole clip")]));
    let mut own_sizing = column(Column::new(vec![text_node("The whole clip")]));
    let Primitive::Div(div) = &mut own_sizing else {
        unreachable!("a column is a div");
    };
    div.sizing.grow = 0.5;
    div.sizing.min.height = Size::Points(120.0);
    for detail in [at_content_height, own_sizing] {
        let tree = list_with_detail_of(Some(detail.clone()));
        let (_, pane) = panes(&tree);
        assert_eq!(pane.children, [detail]);
    }
}

#[test]
fn a_detail_that_is_no_div_stands_in_the_pane_as_it_is() {
    let tree = list_with_detail_of(Some(text_node("The whole clip")));
    let (_, pane) = panes(&tree);
    assert_eq!(pane.children, [text_node("The whole clip")]);
}

#[test]
fn a_list_with_detail_without_a_detail_shows_the_detail_placeholder() {
    let tree = list_with_detail_of(None);
    let (_, pane) = panes(&tree);
    assert_eq!(pane.children, [placeholder_detail()]);
    assert_eq!(pane.look.base.border, Some(Color::Divider));
    assert_eq!(pane.look.base.border_sides, Some(BorderSides::LEFT));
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
    let tree: Tree = code(Code::new("source", block("fn main() {\n\tprintln!();\n}")));
    let Primitive::VirtualList(list) = &tree else {
        panic!("unwrapped code is a virtual list");
    };
    assert_eq!(list.row_height, CODE_LINE_HEIGHT);
    assert_eq!(list.rows.len(), 3);
    assert_eq!(list.total, 3, "the total is the lines given");
    assert_eq!(
        texts(&tree),
        ["fn main() {", "\tprintln!();", "}", ""],
        "the lines, then the placeholder"
    );
    assert!(checks_clean(&tree));
}

#[test]
fn unwrapped_code_is_read_and_wrapped_code_holds_no_list() {
    let unwrapped: Tree = code(Code::new("source", block("a\nb")));
    let Primitive::VirtualList(list) = &unwrapped else {
        panic!("unwrapped code is a virtual list");
    };
    assert!(list.reading, "its lines are read, not chosen");
    let wrapped: Tree = code(Code {
        wrap: true,
        ..Code::new("source", block("a\nb"))
    });
    assert!(
        !nodes(&wrapped)
            .into_iter()
            .any(|node| matches!(node, Primitive::VirtualList(_)))
    );
}

#[test]
fn a_list_of_entries_is_chosen_from_not_read() {
    let tree: Tree = list(List::new("notes", line("Notes"), Vec::new()));
    let Primitive::VirtualList(props) = &tree else {
        panic!("a list is a virtual list");
    };
    assert!(!props.reading);
}

#[test]
fn unwrapped_code_scrolls_sideways_to_whole_lines() {
    let tree: Tree = code(Code::new("source", block("a long line")));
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
fn long_code_holds_every_line_for_the_sdk_to_cut() {
    let long = (0..2_000)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let tree: Tree = code(Code::new("source", block(&long)));
    let Primitive::VirtualList(list) = &tree else {
        panic!("unwrapped code is a virtual list");
    };
    assert_eq!(list.rows.len(), 2_000);
    assert_eq!(list.total, 2_000, "the total is the lines given");
}

#[test]
fn wrapped_code_is_one_text_as_tall_as_its_lines() {
    let tree: Tree = code(Code {
        wrap: true,
        ..Code::new("source", block("a\nb"))
    });
    let Primitive::Div(area) = &tree else {
        panic!("wrapped code is a div");
    };
    assert!(!area.overflow.y.scrolls(), "it scrolls with what holds it");
    assert_eq!(
        area.sizing.shrink, 0.0,
        "a scrolling parent does not squeeze it"
    );
    assert_eq!(area.key.as_deref(), Some("source"));
    assert_eq!(texts(&tree), ["a\nb"]);
    assert!(checks_clean(&tree));
}

// =========================================================
// Long text
// =========================================================

/// The list `long_text` makes of `text`.
fn long_text_list(text: LongText) -> Box<crate::primitives::VirtualListProps<Tree>> {
    let Primitive::VirtualList(list) = long_text::<String>(text) else {
        panic!("a long text is a virtual list");
    };
    list
}

/// The family and size of every text of `tree`.
fn fonts(tree: &Tree) -> Vec<(Family, TextSize)> {
    nodes(tree)
        .into_iter()
        .filter_map(|node| match node {
            Primitive::Text(text) => Some((text.family, text.size)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_long_text_is_a_read_list_of_whole_lines_that_scrolls_sideways() {
    let tree: Tree = long_text(LongText::new("log", block("one\ntwo\nthree")));
    let Primitive::VirtualList(list) = &tree else {
        panic!("a long text is a virtual list");
    };
    assert_eq!(list.key.as_str(), "log");
    assert_eq!(list.row_height, CODE_LINE_HEIGHT);
    assert_eq!(list.rows.len(), 3);
    assert_eq!(list.total, 3, "the total is the lines given");
    assert!(list.reading, "its lines are read, not chosen");
    assert!(list.scroll_x);
    assert_eq!(
        texts(&tree),
        ["one", "two", "three", ""],
        "then the placeholder"
    );
    for node in nodes(&tree) {
        if let Primitive::Text(text) = node {
            assert!(!text.wrap, "a line keeps whole");
            assert_eq!(text.max_lines, None, "and ends in no ellipsis");
        }
    }
    assert!(checks_clean(&tree));
}

#[test]
fn a_long_text_is_in_the_normal_font_unless_the_family_is_set() {
    let sans: Tree = long_text(LongText::new("log", block("a\nb")));
    assert_eq!(
        fonts(&sans),
        [(Family::Sans, TextSize::Base); 3],
        "two lines and the placeholder"
    );
    let mono: Tree = long_text(LongText {
        family: Family::Mono,
        ..LongText::new("log", block("a\nb"))
    });
    assert_eq!(fonts(&mono), [(Family::Mono, TextSize::Sm); 3]);
    assert!(checks_clean(&sans) && checks_clean(&mono));
}

#[test]
fn a_long_text_in_the_monospaced_font_is_the_same_tree_as_code() {
    let text = block("fn main() {\n\tprintln!();\n}");
    let as_code: Tree = code(Code::new("source", text.clone()));
    let as_long_text: Tree = long_text(LongText {
        family: Family::Mono,
        ..LongText::new("source", text)
    });
    assert_eq!(as_code, as_long_text);
}

#[test]
fn the_text_sizes_of_both_fonts_fit_a_row() {
    // The host's line heights of the two sizes (`Metrics::standard`); the
    // renderer's test of the same numbers keeps them true.
    let line_height = |size| match size {
        TextSize::Sm => 16.0,
        TextSize::Base => 20.0,
        other => panic!("{other:?} is no step of a long text"),
    };
    for family in [Family::Sans, Family::Mono] {
        assert!(line_height(super::long_text::size_of(family)) <= CODE_LINE_HEIGHT);
    }
}

#[test]
fn an_empty_long_text_is_one_empty_line() {
    let list = long_text_list(LongText::new("log", block("")));
    assert_eq!(list.rows.len(), 1);
}

#[test]
fn a_long_texts_lines_are_cleaned_and_one_line_each() {
    let lines = vec!["a\nb".to_owned(), "c\r\nd".to_owned(), "e\u{7}f".to_owned()];
    let tree: Tree = long_text(LongText::from_lines("log", lines));
    assert_eq!(texts(&tree), ["a b", "c  d", "ef", ""]);
    assert!(checks_clean(&tree));
}

#[test]
fn a_long_text_of_built_lines_builds_every_row() {
    let list = long_text_list(LongText::from_lines("log", vec!["x".to_owned(); 2_000]));
    assert!(!list.rows.is_source());
    assert_eq!(list.rows.built().len(), 2_000);
}

#[test]
fn a_long_text_from_a_source_builds_only_the_lines_asked_for() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let built = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&built);
    // Ten million lines would take over 100 MB as a `String`, far over
    // a block, and are never held.
    let source = RowSource::new(10_000_000, move |range: std::ops::Range<usize>| {
        counter.fetch_add(range.len(), Ordering::SeqCst);
        range.map(|n| format!("line {n}")).collect()
    });
    let list = long_text_list(LongText::from_lines("log", source));

    assert!(list.rows.is_source(), "the rows stay a source");
    assert_eq!(list.rows.len(), 10_000_000);
    assert_eq!(built.load(Ordering::SeqCst), 0, "no line is built yet");

    let rows = list.rows.clone().into_range(5_000_000..5_000_003);
    assert_eq!(built.load(Ordering::SeqCst), 3, "only the range is built");
    let shown: Vec<String> = rows.iter().flat_map(texts).collect();
    assert_eq!(shown, ["line 5000000", "line 5000001", "line 5000002"]);
    assert!(rows.iter().all(checks_clean));
    assert_eq!(
        fonts(&rows[0]),
        [(Family::Sans, TextSize::Base)],
        "a source's rows take the family too"
    );
}

#[test]
fn a_long_text_holds_no_bound_on_its_whole_text() {
    // 20 000 lines of 100 characters are 2 MB, four times the 512 KiB the
    // texts of one tree may hold together, and still a list the SDK cuts.
    let lines = (0..20_000)
        .map(|n| format!("{n:0>100}"))
        .collect::<Vec<_>>();
    let list = long_text_list(LongText::from_lines("log", lines));
    assert_eq!(list.rows.len(), 20_000);
}

// =========================================================
// Progress, spinner, placeholders
// =========================================================

#[test]
fn progress_fills_its_track_to_the_fraction_or_slides_without_one() {
    let known: Tree = progress(Some(line("Copying")), Some(0.25));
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

/// A fraction of 0/0 or a division by zero, as a copy of no bytes gives,
/// draws an empty track instead of a tree the host refuses.
#[test]
fn progress_draws_a_fraction_that_is_no_number_as_none_done() {
    for fraction in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let tree: Tree = progress(None, Some(fraction));
        assert!(checks_clean(&tree), "{fraction}");
        assert!(
            nodes(&tree).into_iter().any(|node| matches!(
                node,
                Primitive::Div(div) if div.sizing.size.width == Size::Fraction(0.0)
            )),
            "{fraction} fills nothing"
        );
    }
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

fn is_pulse(tree: &Tree) -> bool {
    matches!(tree, Primitive::Animate(animate) if animate.animation == crate::tokens::Animation::Pulse)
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
        assert!(nodes(tree).into_iter().any(is_pulse), "{tree:?}");
        assert!(nodes(tree).into_iter().any(|node| matches!(
            node,
            Primitive::Div(div) if div.look.base.fill == Some(Color::Placeholder)
        )));
        assert!(checks_clean(tree));
    }
}

#[test]
fn a_placeholder_entry_marks_its_selection_around_its_pulse() {
    let tree: Tree = placeholder_entry(EntrySize::Double);
    let Primitive::Div(row) = &tree else {
        panic!("a placeholder entry is its row");
    };
    assert_eq!(
        row.sizing.size.height,
        Size::Points(EntrySize::Double.height())
    );
    // The selection stands still and shows at once; only the shapes pulse.
    assert_eq!(row.look.base.border, Some(Color::Clear));
    assert_eq!(row.look.base.border_sides, Some(BorderSides::LEFT));
    let selected = row.look.selected.expect("a selected look");
    assert_eq!(selected.fill, Some(Color::Selection));
    assert_eq!(selected.border, Some(Color::Accent(Step::of(9))));
    assert_eq!(selected.border_sides, None);
    assert!(matches!(row.children.as_slice(), [pulse] if is_pulse(pulse)));
}

#[test]
fn placeholder_rows_stack_entry_placeholders_across_their_width() {
    let tree: Tree = placeholder_rows(EntrySize::Single, 3);
    let Primitive::Div(column) = &tree else {
        panic!("placeholder rows are a div");
    };
    assert_eq!(column.key.as_deref(), Some(PLACEHOLDER_ROWS_KEY));
    assert_eq!(column.layout.axis, Axis::Vertical);
    assert_eq!(column.layout.align, Align::Stretch);
    assert_eq!(
        column.children,
        vec![placeholder_entry(EntrySize::Single); 3],
        "the rows a list shows for the entries it has not been sent"
    );
    assert!(checks_clean(&tree));
}

// =========================================================
// Collections
// =========================================================

#[test]
fn a_list_holds_its_rows_with_their_height_and_the_entry_placeholder() {
    let rows = vec![
        list_entry::<String>(ListEntry::new("a", line("A"))),
        list_entry(ListEntry::new("b", line("B"))),
    ];
    let tree: Tree = list(List {
        size: EntrySize::Double,
        ..List::new("notes", line("Notes"), rows)
    });
    let Primitive::VirtualList(props) = &tree else {
        panic!("a list is a virtual list");
    };
    assert_eq!(props.key, "notes");
    assert_eq!(props.row_height, EntrySize::Double.height());
    assert_eq!((props.total, props.offset, props.rows.len()), (2, 0, 2));
    assert_eq!(props.section_height, None, "no sections, no header height");
    assert_eq!(props.placeholder, placeholder_entry(EntrySize::Double));
    assert!(checks_clean(&tree));
}

#[test]
fn a_list_with_sections_gives_their_headers_room() {
    let rows = vec![list_entry::<String>(ListEntry::new("a", line("A")))];
    let sections = vec![crate::primitives::Section {
        title: line("Today"),
        first: 0,
    }];
    let tree: Tree = list(List {
        sections,
        ..List::new("notes", line("Notes"), rows)
    });
    let Primitive::VirtualList(props) = &tree else {
        panic!("a list is a virtual list");
    };
    assert_eq!(props.section_height, Some(SECTION_HEIGHT));
    assert!(checks_clean(&tree));
}

#[test]
fn a_grid_holds_its_cells_and_the_cell_placeholder() {
    let cells = vec![placeholder_cell::<String>(), placeholder_cell()];
    let tree: Tree = grid(Grid::new("emoji", line("Emoji"), 64.0, 1.0, cells));
    let Primitive::VirtualGrid(props) = &tree else {
        panic!("a grid is a virtual grid");
    };
    assert_eq!((props.min_cell_width, props.aspect), (64.0, 1.0));
    assert_eq!(props.cells.len(), 2);
    assert_eq!(props.placeholder, placeholder_cell());
    assert!(checks_clean(&tree));
}

// =========================================================
// The active stop
// =========================================================

#[test]
fn a_list_or_a_grid_marked_active_carries_the_mark() {
    let rows: Vec<Tree> = Vec::new();
    let mark = |tree: Tree| match tree {
        Primitive::VirtualList(props) => props.active,
        Primitive::VirtualGrid(props) => props.active,
        other => panic!("not a collection: {other:?}"),
    };
    let list_of = |active| {
        list(List {
            active,
            ..List::new("rows", line("Rows"), rows.clone())
        })
    };
    let grid_of = |active| {
        grid(Grid {
            active,
            ..Grid::new("cells", line("Cells"), 40.0, 1.0, rows.clone())
        })
    };
    assert!(mark(list_of(true)));
    assert!(!mark(list_of(false)));
    assert!(mark(grid_of(true)));
    assert!(!mark(grid_of(false)));
}

// =========================================================
// Boxes that stay put in every state
// =========================================================

/// A state that adds a border shifts the content of a row when the
/// selection moves, so no `div` the kit builds may do it.
#[test]
fn no_div_of_a_kit_component_changes_its_box_in_a_state() {
    let buttons = [
        ButtonKind::Quiet,
        ButtonKind::Outline,
        ButtonKind::Filled(Scale::Accent),
        ButtonKind::Filled(Scale::Danger),
        ButtonKind::Tinted(Scale::Accent),
    ]
    .map(|kind| {
        button(Button {
            kind,
            ..Button::new("b", line("Label"), crate::Actions::new())
        })
    });
    let trees: Vec<Tree> = [
        card(text_node("2 + 2 = 4")),
        group(Some(line("Title")), vec![text_node("a"), text_node("b")]),
        list_entry(full_entry()),
        badge(line("Beta"), Scale::Accent),
    ]
    .into_iter()
    .chain(buttons)
    .collect();
    for tree in &trees {
        for node in nodes(tree) {
            if let Primitive::Div(div) = node {
                assert!(
                    crate::tokens_tests::keeps_its_box(&div.look),
                    "{:?}",
                    div.look
                );
            }
        }
    }
}
