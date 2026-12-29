// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeSet;

use serde_json::json;

use crate::primitives::*;
use crate::text::{Block, Line};
use crate::tokens::*;
use crate::*;

type Wire = Primitive<String>;

fn line(text: &str) -> Line {
    Line::new(text).expect("a test's line fits")
}

fn block(text: &str) -> Block {
    Block::new(text).expect("a test's block fits")
}

fn text(text: &str) -> Wire {
    Wire::from(TextProps {
        text: block(text),
        ..TextProps::default()
    })
}

/// A tree with every primitive, built through the SDK backend the way a
/// shared component builds one.
fn every_primitive() -> Wire {
    let icon = Wire::from(IconProps {
        icon: Icon::Hero("clipboard".into()),
        size: IconSize::Sm,
        color: Color::TextSecondary,
        color_in: States::default(),
        label: None,
    });
    let title = Wire::from(TextProps {
        text: block("Hello world"),
        max_lines: Some(1),
        highlights: vec![0, 1],
        color_in: States {
            selected: Some(Color::Accent(Step::of(9))),
            ..States::default()
        },
        ..TextProps::default()
    });
    let copied = Wire::from(TimeProps {
        unix_seconds: 1_764_201_600,
        style: TimeStyle::Relative,
        ..TimeProps::default()
    });
    let row = Wire::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Center,
            gap: Space::Points(8.0),
            ..Layout::default()
        },
        look: Look {
            selected: Some(Style {
                fill: Some(Color::Selection),
                ..Style::default()
            }),
            ..Look::default()
        },
        children: vec![icon, title, copied],
        ..DivProps::default()
    });
    let entry = Wire::from(ActionableProps {
        key: "clip-42".into(),
        label: line("Hello world"),
        actions: Actions::new().primary("Paste", "paste:42".to_owned()),
        disabled: false,
        query_preview: None,
        child: row,
    });
    let bar = Wire::from(DivProps {
        look: Look {
            base: Style {
                fill: Some(Color::Neutral(Step::of(3))),
                radius: Some(Radius::Sm),
                ..Style::default()
            },
            ..Look::default()
        },
        ..DivProps::default()
    });
    let placeholder = Wire::from(AnimateProps {
        animation: Animation::Pulse,
        child: bar,
    });
    let list = Wire::from(VirtualListProps {
        key: "history".into(),
        label: line("History"),
        row_height: 44.0,
        section_height: Some(28.0),
        total: 120,
        offset: 0,
        rows: vec![entry].into(),
        sections: vec![Section {
            title: line("Today"),
            first: 0,
        }],
        placeholder: placeholder.clone(),
        scroll_x: false,
        reading: false,
        active: false,
    });
    let grid = Wire::from(VirtualGridProps {
        key: "emoji".into(),
        label: line("Emoji"),
        min_cell_width: 40.0,
        aspect: 1.0,
        total: 2,
        offset: 0,
        cells: vec![text("a"), text("b")].into(),
        placeholder,
        active: false,
    });
    let panes = Wire::from(DivProps {
        children: vec![list, grid],
        ..DivProps::default()
    });
    let group = Wire::from(TabgroupProps {
        key: "tabs".into(),
        active: true,
        initial: None,
        child: panes,
    });
    let preview = Wire::from(ImageProps {
        source: ImageSource::Asset("img/preview.png".into()),
        alt: Alt::Text(line("Preview")),
        fit: ImageFit::Cover,
    });
    let notes = Wire::from(MarkdownProps {
        source: block("See [the docs](https://example.org)."),
    });
    let detail = Wire::from(DivProps {
        key: Some("detail".into()),
        layout: Layout {
            display: Display::Grid(Grid {
                tracks: Tracks::Columns,
                count: 2,
                min: TrackMin::Content,
            }),
            padding: Edges::all(Space::Points(12.0)),
            ..Layout::default()
        },
        sizing: Sizing {
            grow: 1.0,
            basis: Size::Fraction(0.5),
            min: Dimensions {
                width: Size::Points(0.0),
                height: Size::Auto,
            },
            span: 2,
            start: Some(1),
            ..Sizing::default()
        },
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: OverflowMode::Scroll,
        },
        scrolled_by_search_field: true,
        children: vec![preview, notes],
        ..DivProps::default()
    });
    let dialog = Wire::from(OverlayProps {
        label: line("Delete entry"),
        dismiss: Some("cancel".into()),
        child: text("Delete it?"),
    });
    Wire::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            ..Layout::default()
        },
        children: vec![group, detail, dialog],
        ..DivProps::default()
    })
}

/// The kinds of every primitive of `tree`.
fn kinds(tree: &Wire) -> BTreeSet<&'static str> {
    fn walk(node: &Wire, seen: &mut BTreeSet<&'static str>) {
        seen.insert(node.kind().name());
        for child in children(node) {
            walk(child, seen);
        }
    }
    let mut seen = BTreeSet::new();
    walk(tree, &mut seen);
    seen
}

/// The primitives `node` holds, the placeholder of a collection among them.
fn children(node: &Wire) -> Vec<&Wire> {
    match node {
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
    }
}

#[test]
fn the_sample_tree_holds_every_primitive() {
    let all: BTreeSet<&str> = PrimitiveKind::ALL.iter().map(|kind| kind.name()).collect();
    assert_eq!(kinds(&every_primitive()), all);
}

#[test]
fn every_primitive_round_trips_through_json() {
    let tree = every_primitive();
    let text = serde_json::to_string(&tree).expect("a wire tree serializes");
    let back: Wire = serde_json::from_str(&text).expect("a written tree reads back");
    assert_eq!(back, tree);
}

#[test]
fn a_nodes_wire_name_is_its_kind_and_its_props_kind() {
    fn walk(node: &Wire, out: &mut Vec<(String, &'static str, &'static str)>) {
        let json = serde_json::to_value(node).expect("a wire node serializes");
        let name = json
            .as_object()
            .and_then(|object| object.keys().next())
            .expect("a node is an object with one key")
            .clone();
        out.push((name, node.kind().name(), node.props_kind()));
        let children: Vec<&Wire> = match node {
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
        for child in children {
            walk(child, out);
        }
    }
    let mut names = Vec::new();
    walk(&every_primitive(), &mut names);
    for (wire, kind, props) in names {
        assert_eq!((wire.as_str(), wire.as_str()), (kind, props));
    }
}

#[test]
fn a_node_is_an_object_with_the_primitives_name_as_its_only_key() {
    let row = json!({ "div": {
        "key": "clip-42",
        "layout": { "axis": "horizontal", "align": "center" },
        "look": { "selected": { "fill": "selection", "border": { "accent": 9 } } },
        "children": [
            { "icon": { "icon": { "hero": "clipboard" } } },
            { "text": { "text": "Hello world", "size": "base", "max_lines": 1 } }
        ]
    } });
    let node: Wire = serde_json::from_value(row.clone()).expect("the example reads");
    let Primitive::Div(div) = &node else {
        panic!("the example is a div: {node:?}");
    };
    assert_eq!(
        div.look.selected.and_then(|style| style.border),
        Some(Color::Accent(Step::of(9)))
    );
    assert_eq!(
        div.layout.gap,
        Space::Points(0.0),
        "a gap left out is no gap"
    );
    assert_eq!(div.sizing.shrink, 1.0, "an item shrinks by default");
    // Defaults are left out when written, so the example comes back as it
    // was but for its two defaults, the axis `horizontal` and the text size
    // `base`.
    let mut expected = row;
    expected["div"]["layout"]
        .as_object_mut()
        .expect("the layout is an object")
        .remove("axis");
    expected["div"]["children"][1]["text"]
        .as_object_mut()
        .expect("the text's props are an object")
        .remove("size");
    assert_eq!(
        serde_json::to_value(&node).expect("the node writes"),
        expected
    );
}

#[test]
fn a_tabgroups_initial_member_is_written_only_when_it_has_one() {
    let group = |initial: Option<&str>| {
        Wire::from(TabgroupProps {
            key: "buttons".into(),
            active: false,
            initial: initial.map(Into::into),
            child: text("a"),
        })
    };
    assert_eq!(
        serde_json::to_value(group(None)).expect("the group writes"),
        json!({ "tabgroup": { "key": "buttons", "child": { "text": { "text": "a" } } } })
    );
    let with = group(Some("confirm"));
    let written = serde_json::to_value(&with).expect("the group writes");
    assert_eq!(written["tabgroup"]["initial"], "confirm");
    let back: Wire = serde_json::from_value(written).expect("the group reads back");
    assert_eq!(back, with);
}

#[test]
fn an_actionables_query_preview_is_absent_unset_and_snake_case_when_set() {
    let entry = |query_preview: Option<&str>| {
        Wire::from(ActionableProps {
            key: "history-3".into(),
            label: line("12*7"),
            actions: Actions::new(),
            disabled: false,
            query_preview: query_preview.map(line),
            child: text("12*7"),
        })
    };
    let bare = serde_json::to_value(entry(None)).expect("the entry writes");
    assert!(bare["actionable"].get("query_preview").is_none());

    let with = entry(Some("12*7"));
    let written = serde_json::to_value(&with).expect("the entry writes");
    assert_eq!(written["actionable"]["query_preview"], "12*7");
    let back: Wire = serde_json::from_value(written).expect("the entry reads back");
    assert_eq!(back, with);
}

#[test]
fn a_query_preview_with_a_newline_is_refused_on_the_wire() {
    let error = serde_json::from_value::<Wire>(json!({
        "actionable": {
            "key": "a",
            "label": "a",
            "query_preview": "one\ntwo",
            "child": { "text": { "text": "a" } }
        }
    }))
    .expect_err("a preview is one line");
    assert!(!error.to_string().is_empty());
}

#[test]
fn check_reports_a_blank_query_preview_and_passes_a_set_one() {
    let entry = |preview: &str| -> Wire {
        Primitive::Actionable(Box::new(ActionableProps {
            key: "a".into(),
            label: line("a"),
            actions: Actions::new(),
            disabled: false,
            query_preview: Some(Line::sanitized(preview)),
            child: text("a"),
        }))
    };
    assert_eq!(fields(&entry(" ")), ["query_preview"]);
    assert!(fields(&entry("12*7")).is_empty());
}

#[test]
fn an_unknown_primitive_is_refused() {
    let error = serde_json::from_value::<Wire>(json!({ "stack": {} }))
        .expect_err("there is no primitive named stack");
    assert!(
        error.to_string().contains("unknown variant `stack`"),
        "{error}"
    );
}

#[test]
fn an_unknown_field_is_refused_at_any_depth() {
    for (tree, field) in [
        (json!({ "text": { "txt": "Hello" } }), "txt"),
        (
            json!({ "div": { "layout": { "direction": "vertical" } } }),
            "direction",
        ),
        (
            json!({ "div": { "look": { "base": { "shadow": "small" } } } }),
            "shadow",
        ),
        (
            json!({ "div": { "children": [{ "icon": { "icon": { "emoji": "🙂" }, "tint": "red" } }] } }),
            "tint",
        ),
        // A misspelt slot or flag of an actionable would drop the action
        // or its confirmation.
        (
            json!({ "actionable": {
                "key": "a", "label": "A", "child": { "text": { "text": "a" } },
                "actions": { "primary": { "command": "go" }, "delete_now": { "command": "x" } }
            } }),
            "delete_now",
        ),
        (
            json!({ "actionable": {
                "key": "a", "label": "A", "child": { "text": { "text": "a" } },
                "actions": { "delete": { "command": "x", "destructve": true } }
            } }),
            "destructve",
        ),
    ] {
        let error = serde_json::from_value::<Wire>(tree).expect_err("an unknown field");
        assert!(
            error
                .to_string()
                .contains(&format!("unknown field `{field}`")),
            "{error}"
        );
    }
}

/// A grid has no sections, so a tree that gives it `sections` or a
/// `section_height` fails to decode like any other misspelt field.
#[test]
fn a_grid_with_section_fields_is_an_unknown_field() {
    for (section_field, value) in [
        ("sections", json!([{ "title": "Smileys", "first": 0 }])),
        ("section_height", json!(28.0)),
    ] {
        let mut grid = json!({
            "key": "cells", "min_cell_width": 40.0, "aspect": 1.0, "total": 10,
            "placeholder": { "text": { "text": "" } }
        });
        grid[section_field] = value;
        let error = serde_json::from_value::<Wire>(json!({ "virtual_grid": grid }))
            .expect_err("a grid has no section fields");
        assert!(
            error
                .to_string()
                .contains(&format!("unknown field `{section_field}`")),
            "{error}"
        );
    }
}

#[test]
fn a_missing_required_field_is_refused() {
    let error =
        serde_json::from_value::<Wire>(json!({ "actionable": { "key": "a", "label": "A" } }))
            .expect_err("an actionable needs its child");
    assert!(
        error.to_string().contains("missing field `child`"),
        "{error}"
    );
}

fn problems(node: &Wire) -> Vec<(String, String)> {
    let mut report = Report::new();
    node.check(&mut report);
    report
        .into_problems()
        .into_iter()
        .map(|problem| (problem.field, problem.message))
        .collect()
}

fn fields(node: &Wire) -> Vec<String> {
    problems(node).into_iter().map(|(field, _)| field).collect()
}

#[test]
fn the_sample_tree_has_no_problem() {
    fn walk(node: &Wire) {
        assert_eq!(problems(node), [], "{node:?}");
        match node {
            Primitive::Div(div) => div.children.iter().for_each(walk),
            Primitive::VirtualList(list) => list
                .rows
                .built()
                .iter()
                .chain([&list.placeholder])
                .for_each(walk),
            Primitive::VirtualGrid(grid) => grid
                .cells
                .built()
                .iter()
                .chain([&grid.placeholder])
                .for_each(walk),
            Primitive::Actionable(actionable) => walk(&actionable.child),
            Primitive::Tabgroup(group) => walk(&group.child),
            Primitive::Overlay(overlay) => walk(&overlay.child),
            Primitive::Animate(animate) => walk(&animate.child),
            Primitive::Text(_)
            | Primitive::Time(_)
            | Primitive::Icon(_)
            | Primitive::Image(_)
            | Primitive::Markdown(_) => {}
        }
    }
    walk(&every_primitive());
}

#[test]
fn check_reports_sizes_outside_their_bounds() {
    let node: Wire = Primitive::from(DivProps {
        layout: Layout {
            display: Display::Grid(Grid {
                tracks: Tracks::Rows,
                count: 0,
                min: TrackMin::Zero,
            }),
            gap: Space::Points(-1.0),
            padding: Edges {
                left: Space::Points(5000.0),
                ..Edges::default()
            },
            ..Layout::default()
        },
        sizing: Sizing {
            grow: f32::NAN,
            shrink: -1.0,
            size: Dimensions {
                width: Size::Fraction(2.0),
                height: Size::Points(f32::INFINITY),
            },
            span: 30,
            start: Some(0),
            ..Sizing::default()
        },
        ..DivProps::default()
    });
    assert_eq!(
        fields(&node),
        [
            "layout.display.grid.count",
            "layout.gap",
            "layout.padding.left",
            "sizing.grow",
            "sizing.shrink",
            "sizing.size.width",
            "sizing.size.height",
            "sizing.span",
            "sizing.start",
        ]
    );
}

#[test]
fn a_scrolling_div_needs_a_key_and_only_it_scrolls_from_the_field() {
    let unkeyed: Wire = Primitive::from(DivProps {
        overflow: Overflow {
            x: OverflowMode::Visible,
            y: OverflowMode::Scroll,
        },
        ..DivProps::default()
    });
    assert_eq!(fields(&unkeyed), ["key"]);
    let still: Wire = Primitive::from(DivProps {
        scrolled_by_search_field: true,
        ..DivProps::default()
    });
    assert_eq!(fields(&still), ["scrolled_by_search_field"]);
    let auto_unkeyed: Wire = Primitive::from(DivProps {
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: OverflowMode::Auto,
        },
        scrolled_by_search_field: true,
        ..DivProps::default()
    });
    assert_eq!(fields(&auto_unkeyed), ["key"], "auto scrolls as well");
}

#[test]
fn overflow_takes_the_four_css_values() {
    for (name, mode) in [
        ("visible", OverflowMode::Visible),
        ("hidden", OverflowMode::Hidden),
        ("scroll", OverflowMode::Scroll),
        ("auto", OverflowMode::Auto),
    ] {
        let read: Overflow = serde_json::from_value(json!({ "y": name })).expect("a CSS value");
        assert_eq!(read.y, mode, "{name}");
    }
    assert!(serde_json::from_value::<Overflow>(json!({ "y": "clip" })).is_err());
}

#[test]
fn check_reports_a_virtual_lists_heights_and_excerpt() {
    let list =
        |row_height, section_height, total: u32, offset, rows: usize, firsts: &[u32]| -> Wire {
            Primitive::VirtualList(Box::new(VirtualListProps {
                key: "list".into(),
                label: Line::default(),
                row_height,
                section_height,
                total,
                offset,
                rows: (0..rows).map(|_| text("row")).collect(),
                sections: firsts
                    .iter()
                    .map(|first| Section {
                        title: line("Section"),
                        first: *first,
                    })
                    .collect(),
                placeholder: text(""),
                scroll_x: false,
                reading: false,
                active: false,
            }))
        };
    assert_eq!(
        fields(&list(44.0, None, 10, 0, 3, &[])),
        Vec::<String>::new()
    );
    assert_eq!(
        fields(&list(10.0, Some(500.0), 3, 0, 3, &[])),
        ["row_height", "section_height"]
    );
    assert_eq!(fields(&list(44.0, None, 4, 2, 3, &[])), ["total"]);
    assert_eq!(
        fields(&list(44.0, None, 10, 0, 3, &[0, 4])),
        ["section_height"],
        "sections need a header height"
    );
    assert_eq!(
        fields(&list(44.0, Some(28.0), 10, 0, 3, &[4, 4, 12])),
        ["sections[1].first", "sections[2].first"]
    );
}

#[test]
fn check_reports_a_virtual_grids_cell_bounds() {
    let grid: Wire = Primitive::VirtualGrid(Box::new(VirtualGridProps {
        key: "grid".into(),
        label: Line::default(),
        min_cell_width: 8.0,
        aspect: 10.0,
        total: 0,
        offset: 0,
        cells: Vec::new().into(),
        placeholder: text(""),
        active: false,
    }));
    assert_eq!(fields(&grid), ["min_cell_width", "aspect"]);
}

/// A grid of three cells, `min_cell_width` wide at least and `aspect`
/// times as wide as high.
fn grid_of(min_cell_width: f32, aspect: f32) -> Wire {
    Primitive::VirtualGrid(Box::new(VirtualGridProps {
        key: "grid".into(),
        label: Line::default(),
        min_cell_width,
        aspect,
        total: 3,
        offset: 0,
        cells: vec![text("a"), text("b"), text("c")].into(),
        placeholder: text(""),
        active: false,
    }))
}

#[test]
fn check_reports_the_zero_sizes_that_leave_a_collection_without_rows() {
    let list: Wire = Primitive::VirtualList(Box::new(VirtualListProps {
        key: "list".into(),
        label: Line::default(),
        row_height: 0.0,
        section_height: Some(0.0),
        total: 1,
        offset: 0,
        rows: vec![text("row")].into(),
        sections: Vec::new(),
        placeholder: text(""),
        scroll_x: false,
        reading: false,
        active: false,
    }));
    assert_eq!(fields(&list), ["row_height", "section_height"]);
    assert_eq!(fields(&grid_of(0.0, 0.0)), ["min_cell_width", "aspect"]);
}

#[test]
fn check_reports_text_lines_highlights_and_blank_labels() {
    let line: Wire = Primitive::Text(TextProps {
        text: block("héllo"),
        max_lines: Some(0),
        highlights: vec![4, 5],
        ..TextProps::default()
    });
    assert_eq!(fields(&line), ["max_lines", "highlights"]);
    let entry: Wire = Primitive::Actionable(Box::new(ActionableProps {
        key: " ".into(),
        label: Line::default(),
        actions: Actions::new(),
        disabled: false,
        query_preview: None,
        child: text("entry"),
    }));
    assert_eq!(fields(&entry), ["key", "label"]);
}

#[test]
fn every_radius_has_its_wire_name() {
    let names = [
        (Radius::Sm, "sm"),
        (Radius::Md, "md"),
        (Radius::Lg, "lg"),
        (Radius::Xl, "xl"),
        (Radius::TwoXl, "2xl"),
        (Radius::Full, "full"),
    ];
    for (radius, name) in names {
        assert_eq!(
            serde_json::to_value(radius).expect("a radius writes"),
            json!(name)
        );
        let read: Radius = serde_json::from_value(json!(name)).expect("a radius reads");
        assert_eq!(read, radius);
    }
}

/// GPUI draws one border colour per element, so a look that names a colour
/// per side is a value no host can draw. It is refused, not reduced.
#[test]
fn a_border_with_a_colour_per_side_is_refused() {
    let per_side = json!({ "border": { "top": "border", "left": "divider" } });
    let read = serde_json::from_value::<Style>(per_side);
    assert!(read.is_err(), "a colour per side reads: {read:?}");
}

#[test]
fn the_look_tokens_have_their_wire_names() {
    let style = Style {
        fill: Some(Color::Accent(Step::of(10))),
        border: Some(Color::Clear),
        border_sides: Some(BorderSides::LEFT),
        border_width: Some(2.0),
        radius: Some(Radius::Xl),
    };
    assert_eq!(
        serde_json::to_value(style).expect("a style writes"),
        json!({
            "fill": { "accent": 10 },
            "border": "clear",
            "border_sides": { "left": true },
            "border_width": 2.0,
            "radius": "xl"
        })
    );
    let sides: BorderSides = serde_json::from_value(json!({ "top": true })).expect("sides read");
    assert_eq!(sides, BorderSides::TOP);
    let placeholder: Color = serde_json::from_value(json!("placeholder")).expect("a role reads");
    assert_eq!(placeholder, Color::Placeholder);
    let large: IconSize = serde_json::from_value(json!("lg")).expect("an icon size reads");
    assert_eq!(large, IconSize::Lg);
    let entry: IconSize = serde_json::from_value(json!("xl")).expect("an icon size reads");
    assert_eq!(entry, IconSize::Xl);
}

#[test]
fn a_colour_is_a_role_a_step_of_a_scale_or_a_scale_s_contrast() {
    let read = |value| serde_json::from_value::<Color>(value);
    assert_eq!(
        read(json!("text_muted")).expect("a role reads"),
        Color::TextMuted
    );
    assert_eq!(
        read(json!({ "danger": 11 })).expect("a step reads"),
        Color::Danger(Step::of(11))
    );
    assert_eq!(
        read(json!({ "contrast": "warning" })).expect("a contrast reads"),
        Color::Contrast(Scale::Warning)
    );
    assert_eq!(
        serde_json::to_value(Color::Neutral(Step::of(1))).expect("a step writes"),
        json!({ "neutral": 1 })
    );
}

#[test]
fn a_colour_step_outside_one_to_twelve_does_not_decode() {
    for step in [0, 13] {
        let error = serde_json::from_value::<Color>(json!({ "accent": step }))
            .expect_err("only steps 1 to 12 exist");
        assert!(error.to_string().contains("1 to 12"), "{error}");
    }
}

#[test]
fn check_reports_an_aspect_outside_its_range() {
    let aspect = |aspect| -> Wire {
        Primitive::from(DivProps {
            sizing: Sizing {
                aspect: Some(aspect),
                ..Sizing::default()
            },
            ..DivProps::default()
        })
    };
    assert!(fields(&aspect(4.0 / 3.0)).is_empty());
    assert_eq!(fields(&aspect(10.0)), ["sizing.aspect"]);
}

#[test]
fn check_reports_a_border_wider_than_four_points() {
    let bordered = |width| -> Wire {
        Primitive::from(DivProps {
            look: Look {
                hover: Some(Style {
                    border_width: Some(width),
                    ..Style::default()
                }),
                ..Look::default()
            },
            ..DivProps::default()
        })
    };
    assert!(fields(&bordered(2.0)).is_empty());
    assert_eq!(fields(&bordered(6.0)), ["look.hover.border_width"]);
}

#[test]
fn check_reports_a_focus_ring_on_a_div_that_clips_or_scrolls() {
    let ringed = |x, y| -> Wire {
        Primitive::from(DivProps {
            key: Some("frame".into()),
            look: Look {
                focus_ring: true,
                ..Look::default()
            },
            overflow: Overflow { x, y },
            ..DivProps::default()
        })
    };
    assert!(fields(&ringed(OverflowMode::Visible, OverflowMode::Visible)).is_empty());
    for (x, y) in [
        (OverflowMode::Hidden, OverflowMode::Visible),
        (OverflowMode::Visible, OverflowMode::Auto),
        (OverflowMode::Scroll, OverflowMode::Scroll),
    ] {
        assert_eq!(
            fields(&ringed(x, y)),
            ["look.focus_ring"],
            "overflow {x:?}, {y:?}"
        );
    }
}

#[test]
fn a_focus_ring_writes_only_when_it_is_asked_for() {
    let ringed = Look {
        focus_ring: true,
        ..Look::default()
    };
    assert_eq!(
        serde_json::to_value(ringed).expect("a look writes"),
        json!({ "focus_ring": true })
    );
    assert_eq!(
        serde_json::to_value(Look::default()).expect("a look writes"),
        json!({})
    );
    let read: Look = serde_json::from_value(json!({ "focus_ring": true })).expect("a look reads");
    assert_eq!(read, ringed);
    let refused = serde_json::from_value::<Look>(json!({ "ring": true }))
        .expect_err("a look knows only its own fields");
    assert!(refused.to_string().contains("unknown field"), "{refused}");
}

#[test]
fn a_text_wraps_and_starts_by_default_and_writes_only_what_differs() {
    let plain: TextProps = serde_json::from_value(json!({ "text": "a" })).expect("a text reads");
    assert!(plain.wrap);
    assert_eq!(plain.align, TextAlign::Start);
    let code = TextProps {
        wrap: false,
        align: TextAlign::Center,
        ..plain
    };
    assert_eq!(
        serde_json::to_value(&code).expect("a text writes"),
        json!({ "text": "a", "wrap": false, "align": "center" })
    );
}

#[test]
fn an_inline_tree_leaves_out_its_defaults_and_reads_back() {
    let inline: InlineTree<String> = InlineTree {
        key: "result".into(),
        title: line("2 + 2 = 4"),
        score: 0,
        actions: Actions::new(),
        content: text("4"),
    };
    let written = serde_json::to_value(&inline).expect("an inline tree writes");
    assert_eq!(
        written,
        json!({ "key": "result", "title": "2 + 2 = 4", "content": { "text": { "text": "4" } } })
    );
    let read: InlineTree<String> = serde_json::from_value(written).expect("and reads");
    assert_eq!(read, inline);
}

/// One naming scheme for the whole tree: an action's slots and an
/// icon's kinds are snake_case as the primitives and their props are.
#[test]
fn slots_and_icon_kinds_are_snake_case_on_the_wire() {
    let actionable = |actions: serde_json::Value| {
        json!({ "actionable": {
            "key": "a", "label": "A", "actions": actions,
            "child": { "icon": { "icon": { "hero": "cog-6-tooth" } } }
        } })
    };
    let snake = actionable(json!({ "open_settings": { "command": "settings" } }));
    let node: Wire = serde_json::from_value(snake.clone()).expect("snake_case reads");
    assert_eq!(serde_json::to_value(&node).expect("the node writes"), snake);
    let kebab = serde_json::from_value::<Wire>(actionable(
        json!({ "open-settings": { "command": "settings" } }),
    ))
    .expect_err("a kebab-case slot is unknown");
    assert!(
        kebab.to_string().contains("unknown field `open-settings`"),
        "{kebab}"
    );
    for (icon, kind) in [
        (Icon::Hero("bolt".into()), "hero"),
        (Icon::Data("data:,".into()), "data"),
        (Icon::Asset("icon.png".into()), "asset"),
        (Icon::Favicon(crate::Favicon::new("a.png")), "favicon"),
        (
            Icon::Launchable(crate::LaunchableIcon::new("ab")),
            "launchable",
        ),
        (Icon::Emoji("🙂".into()), "emoji"),
        (Icon::App("com.example".into()), "app"),
    ] {
        let written = serde_json::to_value(&icon).expect("an icon writes");
        assert!(written.get(kind).is_some(), "{written}");
    }
    let error = serde_json::from_value::<Icon>(json!({ "hero-icon": "bolt" }))
        .expect_err("a kebab-case icon kind is unknown");
    assert!(error.to_string().contains("unknown variant"), "{error}");
}

fn icon(icon: Icon) -> Wire {
    Wire::from(IconProps {
        icon,
        size: IconSize::default(),
        color: Color::default(),
        color_in: States::default(),
        label: None,
    })
}

/// An emoji is drawn as text in the icon's box, so it is one grapheme
/// cluster of clean text, not blank.
#[test]
fn an_icon_s_emoji_is_one_clean_grapheme_cluster() {
    for fit in [
        "🙂",
        "\u{1f469}\u{200d}\u{1f4bb}",
        "\u{1f1e9}\u{1f1ea}",
        "1\u{fe0f}\u{20e3}",
        "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
        "\u{1f44d}\u{1f3fd}",
    ] {
        assert_eq!(
            problems(&icon(Icon::Emoji(fit.into()))),
            [],
            "{fit:?} is one cluster"
        );
    }
    for unfit in ["", " ", "🙂🙂", "ab", "🙂\u{202e}", "\u{200b}🙂", "🙂\u{7}"] {
        let found = problems(&icon(Icon::Emoji(unfit.into())));
        assert!(
            matches!(found.as_slice(), [(field, _)] if field == "icon.emoji"),
            "{unfit:?}: {found:?}"
        );
    }
}

/// A Heroicons name is a short `[a-z0-9-]` string; a well-formed name the
/// host does not know draws the fallback glyph.
#[test]
fn an_icon_s_heroicons_name_is_short_and_lowercase() {
    for fit in [
        "bolt",
        "arrow-path",
        "chat-bubble-bottom-center-text",
        "no-such-icon-9",
    ] {
        assert_eq!(problems(&icon(Icon::Hero(fit.into()))), [], "{fit:?}");
    }
    let long = "a".repeat(65);
    for unfit in [
        "",
        "Bolt",
        "arrow path",
        "bolt.svg",
        "../x",
        "ä",
        long.as_str(),
    ] {
        let found = problems(&icon(Icon::Hero(unfit.into())));
        assert!(
            matches!(found.as_slice(), [(field, _)] if field == "icon.hero"),
            "{unfit:?}: {found:?}"
        );
    }
}

/// The renderer walks a text's highlights with one cursor beside its
/// characters, so the offsets are strictly ascending.
#[test]
fn a_text_s_highlights_are_strictly_ascending() {
    let highlighted = |highlights: Vec<u32>| {
        Wire::from(TextProps {
            text: block("cargo test"),
            highlights,
            ..TextProps::default()
        })
    };
    assert_eq!(problems(&highlighted(vec![0, 1, 6])), []);
    for unfit in [vec![1, 0], vec![2, 2], vec![0, 5, 3]] {
        let found = problems(&highlighted(unfit.clone()));
        assert!(
            matches!(found.as_slice(), [(field, message)] if field == "highlights" && message.contains("ascending")),
            "{unfit:?}: {found:?}"
        );
    }
}
