// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeSet;

use serde_json::json;

use crate::primitives::*;
use crate::tokens::*;
use crate::*;

type Wire = Node<String>;

fn text(text: &str) -> Wire {
    WireUi::new().text(TextProps {
        text: text.into(),
        ..TextProps::default()
    })
}

/// A tree with every primitive, built through the SDK backend the way a
/// shared component builds one.
fn every_primitive() -> Wire {
    let mut ui = WireUi::<String>::new();
    // A backend method borrows the backend mutably, so the nodes a
    // primitive holds are built before it.
    let icon = ui.icon(IconProps {
        icon: Icon::HeroIcon("clipboard".into()),
        size: IconSize::Small,
        tone: Tone::Muted,
        tone_in: States::default(),
        label: None,
    });
    let title = ui.text(TextProps {
        text: "Hello world".into(),
        max_lines: Some(1),
        highlights: vec![0, 1],
        tone_in: States {
            selected: Some(Tone::Accent),
            ..States::default()
        },
        ..TextProps::default()
    });
    let copied = ui.time(TimeProps {
        unix_seconds: 1_764_201_600,
        style: TimeStyle::Relative,
        ..TimeProps::default()
    });
    let row = ui.div(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Center,
            gap: Space::Points(8.0),
            ..Layout::default()
        },
        look: Look {
            selected: Some(Style {
                fill: Some(Fill::Selection),
                ..Style::default()
            }),
            ..Look::default()
        },
        children: vec![icon, title, copied],
        ..DivProps::default()
    });
    let entry = ui.actionable(ActionableProps {
        key: "clip-42".into(),
        label: "Hello world".into(),
        actions: Actions::new().primary("Paste", "paste:42".to_owned()),
        disabled: false,
        child: row,
    });
    let bar = ui.div(DivProps {
        look: Look {
            base: Style {
                fill: Some(Fill::Tint(Tone::Muted)),
                radius: Some(Radius::Small),
                ..Style::default()
            },
            ..Look::default()
        },
        ..DivProps::default()
    });
    let placeholder = ui.animate(AnimateProps {
        animation: Animation::Pulse,
        child: bar,
    });
    let list = ui.virtual_list(VirtualListProps {
        key: "history".into(),
        label: "History".into(),
        row_height: 44.0,
        section_height: Some(28.0),
        total: Some(120),
        offset: 0,
        rows: vec![entry],
        sections: vec![Section {
            title: "Today".into(),
            first: 0,
        }],
        placeholder: placeholder.clone(),
    });
    let grid = ui.virtual_grid(VirtualGridProps {
        key: "emoji".into(),
        label: "Emoji".into(),
        min_cell_width: 40.0,
        aspect: 1.0,
        section_height: None,
        total: None,
        offset: 0,
        cells: vec![text("a"), text("b")],
        sections: Vec::new(),
        placeholder,
    });
    let panes = ui.div(DivProps {
        children: vec![list, grid],
        ..DivProps::default()
    });
    let group = ui.tabgroup(TabgroupProps {
        key: "tabs".into(),
        active: true,
        child: panes,
    });
    let preview = ui.image(ImageProps {
        source: ImageSource::Asset("img/preview.png".into()),
        alt: Alt::Text("Preview".into()),
        fit: ImageFit::Cover,
    });
    let notes = ui.markdown(MarkdownProps {
        source: "See [the docs](https://example.org).".into(),
    });
    let detail = ui.div(DivProps {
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
            x: OverflowMode::Clip,
            y: OverflowMode::Scroll,
        },
        scroll_from_field: true,
        children: vec![preview, notes],
        ..DivProps::default()
    });
    let dialog = ui.overlay(OverlayProps {
        label: "Delete entry".into(),
        dismiss: Some("cancel".into()),
        child: text("Delete it?"),
    });
    ui.div(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            ..Layout::default()
        },
        children: vec![group, detail, dialog],
        ..DivProps::default()
    })
}

/// Every node of `tree`, depth first, through the generic walk the
/// `Ui` backends use, so the test sees what `build` sees.
fn kinds(tree: &Wire) -> BTreeSet<&'static str> {
    struct Kinds(BTreeSet<&'static str>);
    impl Ui for Kinds {
        type Node = ();
        type Action = String;
        fn div(&mut self, _: DivProps<()>) {
            self.0.insert("div");
        }
        fn text(&mut self, _: TextProps) {
            self.0.insert("text");
        }
        fn time(&mut self, _: TimeProps) {
            self.0.insert("time");
        }
        fn icon(&mut self, _: IconProps) {
            self.0.insert("icon");
        }
        fn image(&mut self, _: ImageProps) {
            self.0.insert("image");
        }
        fn markdown(&mut self, _: MarkdownProps) {
            self.0.insert("markdown");
        }
        fn virtual_list(&mut self, _: VirtualListProps<()>) {
            self.0.insert("virtual_list");
        }
        fn virtual_grid(&mut self, _: VirtualGridProps<()>) {
            self.0.insert("virtual_grid");
        }
        fn actionable(&mut self, _: ActionableProps<String, ()>) {
            self.0.insert("actionable");
        }
        fn tabgroup(&mut self, _: TabgroupProps<()>) {
            self.0.insert("tabgroup");
        }
        fn overlay(&mut self, _: OverlayProps<String, ()>) {
            self.0.insert("overlay");
        }
        fn animate(&mut self, _: AnimateProps<()>) {
            self.0.insert("animate");
        }
    }
    let mut seen = Kinds(BTreeSet::new());
    tree.clone().build(&mut seen);
    seen.0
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
fn building_a_wire_tree_through_the_wire_backend_gives_it_back() {
    let tree = every_primitive();
    assert_eq!(tree.clone().build(&mut WireUi::new()), tree);
}

/// The wire name is in three places: serde's variant name, the macro's
/// method name and the props type's `KIND`.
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
            Node::Div(div) => div.children.iter().collect(),
            Node::VirtualList(list) => list.rows.iter().chain([&list.placeholder]).collect(),
            Node::VirtualGrid(grid) => grid.cells.iter().chain([&grid.placeholder]).collect(),
            Node::Actionable(actionable) => vec![&actionable.child],
            Node::Tabgroup(group) => vec![&group.child],
            Node::Overlay(overlay) => vec![&overlay.child],
            Node::Animate(animate) => vec![&animate.child],
            Node::Text(_) | Node::Time(_) | Node::Icon(_) | Node::Image(_) | Node::Markdown(_) => {
                Vec::new()
            }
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
        "look": { "selected": { "fill": "selection", "border": { "left": "accent" } } },
        "children": [
            { "icon": { "icon": { "hero-icon": "clipboard" } } },
            { "text": { "text": "Hello world", "size": "base", "max_lines": 1 } }
        ]
    } });
    let node: Wire = serde_json::from_value(row.clone()).expect("the example reads");
    let Node::Div(div) = &node else {
        panic!("the example is a div: {node:?}");
    };
    assert_eq!(
        div.look.selected.and_then(|style| style.border.left),
        Some(Border::Accent)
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
            json!({ "div": { "children": [{ "icon": { "icon": { "emoji": "🙂" }, "color": "red" } }] } }),
            "color",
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
    node.clone().check(&mut report);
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
            Node::Div(div) => div.children.iter().for_each(walk),
            Node::VirtualList(list) => list.rows.iter().chain([&list.placeholder]).for_each(walk),
            Node::VirtualGrid(grid) => grid.cells.iter().chain([&grid.placeholder]).for_each(walk),
            Node::Actionable(actionable) => walk(&actionable.child),
            Node::Tabgroup(group) => walk(&group.child),
            Node::Overlay(overlay) => walk(&overlay.child),
            Node::Animate(animate) => walk(&animate.child),
            Node::Text(_) | Node::Time(_) | Node::Icon(_) | Node::Image(_) | Node::Markdown(_) => {}
        }
    }
    walk(&every_primitive());
}

#[test]
fn check_reports_sizes_outside_their_bounds() {
    let node: Wire = Node::Div(DivProps {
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
    let unkeyed: Wire = Node::Div(DivProps {
        overflow: Overflow {
            x: OverflowMode::Visible,
            y: OverflowMode::Scroll,
        },
        ..DivProps::default()
    });
    assert_eq!(fields(&unkeyed), ["key"]);
    let still: Wire = Node::Div(DivProps {
        scroll_from_field: true,
        ..DivProps::default()
    });
    assert_eq!(fields(&still), ["scroll_from_field"]);
}

#[test]
fn check_reports_a_virtual_lists_heights_and_window() {
    let list = |row_height, section_height, total, offset, rows: usize, firsts: &[u32]| -> Wire {
        Node::VirtualList(Box::new(VirtualListProps {
            key: "list".into(),
            label: String::new(),
            row_height,
            section_height,
            total,
            offset,
            rows: (0..rows).map(|_| text("row")).collect(),
            sections: firsts
                .iter()
                .map(|first| Section {
                    title: "Section".into(),
                    first: *first,
                })
                .collect(),
            placeholder: text(""),
        }))
    };
    assert_eq!(
        fields(&list(44.0, None, Some(10), 0, 3, &[])),
        Vec::<String>::new()
    );
    assert_eq!(
        fields(&list(10.0, Some(500.0), None, 0, 3, &[])),
        ["row_height", "section_height"]
    );
    assert_eq!(fields(&list(44.0, None, Some(4), 2, 3, &[])), ["total"]);
    assert_eq!(fields(&list(44.0, None, None, 2, 3, &[])), ["offset"]);
    assert_eq!(
        fields(&list(44.0, None, Some(10), 0, 3, &[0, 4])),
        ["section_height"],
        "sections need a header height"
    );
    assert_eq!(
        fields(&list(44.0, Some(28.0), Some(10), 0, 3, &[4, 4, 12])),
        ["sections[1].first", "sections[2].first"]
    );
}

#[test]
fn check_reports_a_virtual_grids_cell_bounds() {
    let grid: Wire = Node::VirtualGrid(Box::new(VirtualGridProps {
        key: "grid".into(),
        label: String::new(),
        min_cell_width: 8.0,
        aspect: 10.0,
        section_height: None,
        total: None,
        offset: 0,
        cells: Vec::new(),
        sections: Vec::new(),
        placeholder: text(""),
    }));
    assert_eq!(fields(&grid), ["min_cell_width", "aspect"]);
}

#[test]
fn check_reports_text_lines_highlights_and_blank_labels() {
    let line: Wire = Node::Text(TextProps {
        text: "héllo".into(),
        max_lines: Some(0),
        highlights: vec![4, 5],
        ..TextProps::default()
    });
    assert_eq!(fields(&line), ["max_lines", "highlights"]);
    let entry: Wire = Node::Actionable(Box::new(ActionableProps {
        key: " ".into(),
        label: String::new(),
        actions: Actions::new(),
        disabled: false,
        child: text("entry"),
    }));
    assert_eq!(fields(&entry), ["key", "label"]);
}

#[test]
fn check_puts_each_value_back_inside_its_bounds() {
    let mut div: Wire = Node::Div(DivProps {
        layout: Layout {
            display: Display::Grid(Grid {
                tracks: Tracks::Columns,
                count: 0,
                min: TrackMin::Zero,
            }),
            gap: Space::Fraction(f32::NAN),
            ..Layout::default()
        },
        sizing: Sizing {
            shrink: -1.0,
            size: Dimensions {
                width: Size::Fraction(2.0),
                height: Size::Points(9_000.0),
            },
            ..Sizing::default()
        },
        scroll_from_field: true,
        ..DivProps::default()
    });
    div.check(&mut Report::new());
    let Node::Div(div) = div else {
        unreachable!("the node stays a div")
    };
    assert_eq!(
        div.layout.display,
        Display::Grid(Grid {
            tracks: Tracks::Columns,
            count: 1,
            min: TrackMin::Zero
        })
    );
    assert_eq!(
        div.layout.gap,
        Space::Fraction(0.0),
        "NaN takes the start of the range"
    );
    assert_eq!(div.sizing.shrink, 1.0, "a bad shrink takes the default");
    assert_eq!(div.sizing.size.width, Size::Fraction(1.0));
    assert_eq!(div.sizing.size.height, Size::Points(check::MAX_POINTS));
    assert!(!div.scroll_from_field, "only a scrolling div keeps it");

    let mut line: Wire = Node::Text(TextProps {
        text: "abc".into(),
        max_lines: Some(0),
        highlights: vec![0, 2, 3, 9],
        ..TextProps::default()
    });
    line.check(&mut Report::new());
    let Node::Text(line) = line else {
        unreachable!("the node stays a text")
    };
    assert_eq!((line.max_lines, line.highlights), (Some(1), vec![0, 2]));

    let mut list: Wire = Node::VirtualList(Box::new(VirtualListProps {
        key: "list".into(),
        label: String::new(),
        row_height: 2.0,
        section_height: None,
        total: Some(2),
        offset: 1,
        rows: vec![text("a"), text("b")],
        sections: vec![
            Section {
                title: "A".into(),
                first: 0,
            },
            Section {
                title: "B".into(),
                first: 0,
            },
            Section {
                title: "C".into(),
                first: 2,
            },
        ],
        placeholder: text(""),
    }));
    list.check(&mut Report::new());
    let Node::VirtualList(list) = list else {
        unreachable!("the node stays a list")
    };
    assert_eq!(list.row_height, 16.0);
    assert_eq!(list.total, Some(3), "the whole grows to the window");
    let firsts: Vec<u32> = list.sections.iter().map(|section| section.first).collect();
    assert_eq!(firsts, [0, 2], "the section out of order is dropped");
    assert_eq!(list.section_height, Some(check::DEFAULT_SECTION_HEIGHT));
}
