// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the split, the detail, scroll, code, markdown and images: how
//! they are built and encoded, and where the validator lets them stand.

use crate::model;
use crate::{ValidateContent as _, ValidateView as _};
use std::sync::Arc;

use crate::model::{Caps, DiagnosticKind, ImageSource, RefusalKind, ValidKind, ValidPane};
use torchsnap_gadget_ui::ui::{self, Alt, ImageFit, ImageRef, Share};
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Icon, Prop, Value};

type Msg = &'static str;

fn encode(node: impl Into<ui::Node<Msg>>) -> WireTree {
    node.into()
        .encode_with(|message| Ok(message.to_string()))
        .expect("encodes")
}

fn prop<'a>(node: &'a WireNode, name: &str) -> Option<&'a Value> {
    node.props
        .iter()
        .find(|prop| prop.name == name)
        .map(|prop| &prop.value)
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn ok(wire: &WireTree) -> model::Checked<model::ValidView<Icon>> {
    model::validate_view(wire, &Caps::HOST).unwrap_or_else(|refusal| panic!("refused: {refusal}"))
}

fn refusal(wire: &WireTree) -> RefusalKind {
    match model::validate_view(wire, &Caps::HOST) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal.kind,
    }
}

fn kinds<T>(checked: &model::Checked<T>) -> Vec<DiagnosticKind> {
    checked.diagnostics.iter().map(|d| d.kind).collect()
}

fn list() -> ui::Collection<'static, Msg> {
    ui::list("History")
        .item(ui::item("a", "First"))
        .item(ui::item("b", "Second"))
}

/// The only node of the view's header, as a view of display content.
fn only(view: &model::ValidView<Icon>) -> &model::ValidNode<Icon> {
    let [node] = view.header() else {
        panic!("one node: {:?}", view.header());
    };
    node
}

// --- split and detail ---------------------------------------------------------

#[test]
fn with_detail_splits_the_list_from_the_detail_of_its_selection() {
    let detail = ui::detail("a", ui::text("All about the first"));
    let wire = encode(ui::with_detail(list(), Some(detail)));
    let root = &wire.nodes[0];
    assert_eq!(root.kind, "ts.split");
    assert_eq!(prop(root, "share"), Some(&text("two-fifths")));
    assert_eq!(root.children.len(), 2);
    let detail = &wire.nodes[root.children[1] as usize];
    assert_eq!(detail.kind, "ts.detail");
    assert_eq!(prop(detail, "for"), Some(&text("a")));

    let checked = ok(&wire);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let view = checked.value;
    assert_eq!(view.collection().expect("a collection").items().len(), 2);
    let split = view.split().expect("a split");
    assert_eq!(split.share(), Share::TwoFifths);
    let ValidPane::Detail(detail) = split.second() else {
        panic!("a detail");
    };
    assert_eq!(detail.for_key(), Some("a"));
    assert!(matches!(
        detail.content().expect("content").kind(),
        ValidKind::Text { content, .. } if content == "All about the first"
    ));
}

#[test]
fn without_a_detail_the_pane_holds_the_host_s_placeholder() {
    let wire = encode(ui::with_detail(list(), None));
    let view = ok(&wire).value;
    let ValidPane::Detail(detail) = view.split().expect("a split").second() else {
        panic!("a detail");
    };
    assert_eq!(detail.for_key(), None);
    assert!(detail.content().is_none());
}

#[test]
fn a_split_may_put_any_display_node_beside_its_first_pane() {
    let wire = encode(ui::split(
        Share::Half,
        ui::vstack().child(ui::text("Left")),
        ui::markdown("**Right**"),
    ));
    let view = ok(&wire).value;
    let split = view.split().expect("a split");
    assert_eq!(split.share(), Share::Half);
    assert!(matches!(split.second(), ValidPane::Content(node)
        if matches!(node.kind(), ValidKind::Markdown { .. })));
}

#[test]
fn split_and_detail_placement_mistakes_refuse_the_tree() {
    let cases: Vec<(&str, ui::Node<Msg>)> = vec![
        (
            "a split in a horizontal stack",
            ui::vstack()
                .child(ui::hstack().child(ui::with_detail(list(), None)))
                .into(),
        ),
        (
            "a node after the split",
            ui::vstack()
                .child(ui::with_detail(list(), None))
                .child(ui::text("below"))
                .into(),
        ),
        (
            "a collection above the split",
            ui::vstack()
                .child(list())
                .child(ui::split(Share::Half, ui::text("p"), ui::text("q")))
                .into(),
        ),
        (
            "a split in a split's first pane",
            ui::split(
                Share::Half,
                ui::vstack().child(ui::with_detail(list(), None)),
                ui::text("q"),
            )
            .into(),
        ),
        (
            "a split in a scroll",
            ui::scroll("s", ui::with_detail(list(), None)).into(),
        ),
        (
            "a detail beside no collection",
            ui::split(Share::Third, ui::text("x"), ui::detail("a", ui::text("y"))).into(),
        ),
        (
            "a detail outside a split",
            ui::vstack()
                .child(list())
                .child(ui::detail("a", ui::text("y")))
                .into(),
        ),
        (
            "a collection in a detail",
            ui::with_detail(list(), Some(ui::detail("a", ui::list::<Msg>("Inner")))).into(),
        ),
        (
            "a split in a detail",
            ui::with_detail(
                list(),
                Some(ui::detail(
                    "a",
                    ui::split(Share::Half, ui::text("p"), ui::text("q")),
                )),
            )
            .into(),
        ),
        (
            "a collection in the second pane",
            ui::split(Share::Half, ui::text("p"), list()).into(),
        ),
    ];
    for (case, node) in cases {
        assert_eq!(refusal(&encode(node)), RefusalKind::MisplacedKind, "{case}");
    }
}

#[test]
fn a_split_may_stand_below_display_nodes_and_an_inline() {
    // The shape of architecture 12.4: a summary, an inline, then the list
    // with its detail.
    let view = ok(&encode(
        ui::vstack()
            .child(ui::hstack().child(ui::text("3 on the way")))
            .child(ui::inline("track", "Track 123", ui::text("Track 123")))
            .child(ui::with_detail(list(), None)),
    ))
    .value;
    let split = view.split().expect("a split");
    let above = split.above();
    assert_eq!((above.header, above.inline, above.between), (1, true, 0));
    assert_eq!(view.header().len(), 1);
    assert!(view.inline().is_some());
    assert_eq!(view.collection().expect("the list").items().len(), 2);
}

#[test]
fn what_follows_the_inline_above_the_split_stays_above_it() {
    let view = ok(&encode(
        ui::vstack()
            .child(ui::inline("i", "Inline", ui::text("x")))
            .child(ui::text("between"))
            .child(ui::vstack().child(ui::with_detail(list(), None))),
    ))
    .value;
    let above = view.split().expect("a split").above();
    assert_eq!((above.header, above.inline, above.between), (0, true, 1));
}

#[test]
fn content_in_the_first_pane_does_not_count_as_above() {
    let view = ok(&encode(ui::vstack().child(ui::text("above")).child(
        ui::split(
            Share::Half,
            ui::vstack().child(ui::text("in the pane")).child(list()),
            ui::text("beside"),
        ),
    )))
    .value;
    let above = view.split().expect("a split").above();
    assert_eq!((above.header, above.inline, above.between), (1, false, 0));
    assert_eq!(
        view.header().len(),
        2,
        "the pane's header follows the one above"
    );
}

#[test]
fn the_author_s_check_warns_when_the_content_above_the_split_is_tall() {
    let warned = |node: ui::Node<Msg>| {
        node.validate_view_with(|message| Ok(message.to_string()))
            .expect("valid")
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.kind == DiagnosticKind::TallAboveSplit)
    };
    let tall = ui::vstack()
        .child(ui::text("x").max_lines(12))
        .child(ui::with_detail(list(), None));
    assert!(
        warned(tall.clone().into()),
        "240 points is over half of 448"
    );
    assert!(
        ok(&encode(tall))
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.kind != DiagnosticKind::TallAboveSplit),
        "the host says nothing"
    );
    let short = ui::vstack()
        .child(ui::text("x"))
        .child(ui::with_detail(list(), None));
    assert!(!warned(short.into()));
}

#[test]
fn a_split_needs_two_children() {
    let wire = WireTree {
        nodes: vec![
            WireNode {
                kind: "ts.split".into(),
                key: None,
                props: Vec::new(),
                children: vec![1],
            },
            WireNode {
                kind: "ts.text".into(),
                key: None,
                props: vec![Prop::new("text", text("x"))],
                children: Vec::new(),
            },
        ],
        props: Vec::new(),
    };
    assert_eq!(refusal(&wire), RefusalKind::MisplacedKind);
}

// --- scroll --------------------------------------------------------------------

#[test]
fn a_scroll_holds_one_child_under_its_key() {
    let wire = encode(ui::scroll("log", ui::code("line 1\nline 2")));
    assert_eq!(wire.nodes[0].kind, "ts.scroll");
    assert_eq!(wire.nodes[0].key.as_deref(), Some("log"));
    let view = ok(&wire).value;
    let ValidKind::Scroll { child, .. } = only(&view).kind() else {
        panic!("a scroll");
    };
    assert!(matches!(child.kind(), ValidKind::Code { .. }));
}

#[test]
fn a_scroll_without_a_key_or_with_two_children_refuses_the_tree() {
    let mut keyless = encode(ui::scroll("log", ui::text("x")));
    keyless.nodes[0].key = None;
    assert_eq!(refusal(&keyless), RefusalKind::MissingKey);

    let mut two = encode(ui::scroll("log", ui::text("x")));
    two.nodes.push(WireNode {
        kind: "ts.text".into(),
        key: None,
        props: vec![Prop::new("text", text("y"))],
        children: Vec::new(),
    });
    two.nodes[0].children.push(2);
    assert_eq!(refusal(&two), RefusalKind::MisplacedKind);
}

// --- code and markdown ---------------------------------------------------------

#[test]
fn code_keeps_its_lines_and_says_whether_it_wraps() {
    let wire = encode(ui::code("fn main() {\n\tprintln!()\n}").wrap(true));
    assert_eq!(prop(&wire.nodes[0], "wrap"), Some(&Value::Flag(true)));
    let view = ok(&wire).value;
    let ValidKind::Code { text, wrap, .. } = only(&view).kind() else {
        panic!("code");
    };
    assert_eq!(text, "fn main() {\n\tprintln!()\n}");
    assert!(wrap);

    let plain = ok(&encode(ui::code("x"))).value;
    assert!(matches!(
        only(&plain).kind(),
        ValidKind::Code { wrap: false, .. }
    ));
}

#[test]
fn code_and_markdown_are_cut_at_128_000_chars() {
    for node in [
        ui::Node::<Msg>::from(ui::code("x".repeat(128_100))),
        ui::markdown("y".repeat(128_100)).into(),
    ] {
        let checked = ok(&encode(node));
        assert_eq!(kinds(&checked), [DiagnosticKind::TextCut]);
        let kept = match only(&checked.value).kind() {
            ValidKind::Code { text, .. } => text.clone(),
            ValidKind::Markdown { source, .. } => source.clone(),
            other => panic!("{other:?}"),
        };
        assert!(
            kept.ends_with("… 100 more characters"),
            "{}",
            &kept[127_990..]
        );
        assert_eq!(kept.chars().take_while(|c| *c != '…').count(), 128_000);
    }
}

#[test]
fn markdown_carries_its_source() {
    let wire = encode(ui::markdown("# Title\n\nSee [docs](https://example.com)."));
    assert_eq!(
        prop(&wire.nodes[0], "source"),
        Some(&text("# Title\n\nSee [docs](https://example.com)."))
    );
    let view = ok(&wire).value;
    assert!(
        matches!(only(&view).kind(), ValidKind::Markdown { source, .. } if source.starts_with("# Title"))
    );
}

// --- images ----------------------------------------------------------------------

#[test]
fn an_image_names_its_source_alt_and_fit() {
    let bytes: Arc<[u8]> = Arc::from(&b"png"[..]);
    let wire = encode(
        ui::vstack()
            .child(ui::image(
                ImageRef::asset("img/logo.png"),
                Alt::text("Logo"),
            ))
            .child(
                ui::image(ImageRef::bytes("shot-1", bytes.clone()), Alt::decorative())
                    .fit(ImageFit::Cover),
            )
            .child(ui::image(ImageRef::key("shot-1"), Alt::text("Again"))),
    );
    let asset = &wire.nodes[1];
    assert_eq!(prop(asset, "source-kind"), Some(&text("asset")));
    assert_eq!(prop(asset, "source"), Some(&text("img/logo.png")));
    assert_eq!(prop(asset, "alt"), Some(&text("Logo")));
    assert_eq!(prop(asset, "fit"), None, "contain is the default");
    let shot = &wire.nodes[2];
    assert_eq!(prop(shot, "source-kind"), Some(&text("key")));
    assert_eq!(prop(shot, "source"), Some(&text("shot-1")));
    assert_eq!(prop(shot, "decorative"), Some(&Value::Flag(true)));
    assert_eq!(prop(shot, "fit"), Some(&text("cover")));
    assert!(
        wire.nodes.iter().all(|node| node
            .props
            .iter()
            .all(|prop| !matches!(prop.value, Value::Data(_)))),
        "bytes never ride in the tree"
    );

    let checked = ok(&wire);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let ValidKind::Stack { children, .. } = only(&checked.value).kind() else {
        panic!("a stack");
    };
    let images: Vec<_> = children
        .iter()
        .map(|child| match child.kind() {
            ValidKind::Image {
                source, alt, fit, ..
            } => (source.clone(), alt.clone(), *fit),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        images,
        [
            (
                Some(ImageSource::Asset("img/logo.png".into())),
                Some("Logo".to_owned()),
                ImageFit::Contain
            ),
            (
                Some(ImageSource::Key("shot-1".into())),
                None,
                ImageFit::Cover
            ),
            (
                Some(ImageSource::Key("shot-1".into())),
                Some("Again".to_owned()),
                ImageFit::Contain
            ),
        ]
    );
}

#[test]
fn the_bytes_of_an_image_stay_with_its_node_for_the_sdk() {
    let bytes: Arc<[u8]> = Arc::from(&b"png"[..]);
    let node: ui::Node<Msg> =
        ui::image(ImageRef::bytes("k", bytes.clone()), Alt::decorative()).into();
    let model::Kind::Image(image) = node.kind() else {
        panic!("an image");
    };
    assert_eq!(image.source.bytes_ref(), Some(&bytes));
    assert_eq!(image.source.key_ref(), Some("k"));
}

#[test]
fn an_image_without_alt_text_refuses_the_tree() {
    let mut wire = encode(ui::image(ImageRef::asset("a.png"), Alt::text("A")));
    wire.nodes[0].props.retain(|prop| prop.name != "alt");
    assert_eq!(refusal(&wire), RefusalKind::MissingAlt);

    let blank = encode(ui::image(ImageRef::asset("a.png"), Alt::text("  ")));
    assert_eq!(refusal(&blank), RefusalKind::MissingAlt);
}

#[test]
fn a_file_source_is_not_known_yet() {
    let mut wire = encode(ui::vstack().child(ui::image(ImageRef::asset("a.png"), Alt::text("A"))));
    for prop in &mut wire.nodes[1].props {
        if prop.name == "source-kind" {
            prop.value = text("file");
        }
    }
    let checked = ok(&wire);
    assert!(kinds(&checked).contains(&DiagnosticKind::BadPropertyValue));
    let ValidKind::Stack { children, .. } = only(&checked.value).kind() else {
        panic!("a stack");
    };
    assert!(children.is_empty(), "the image is dropped");
}

#[test]
fn image_refs_past_256_in_a_tree_show_the_placeholder() {
    let keys: Vec<String> = (0..260).map(|n| format!("k{n}")).collect();
    let mut stack = ui::vstack::<Msg>();
    for chunk in keys.chunks(200) {
        let mut inner = ui::hstack();
        for key in chunk {
            inner = inner.child(ui::image(ImageRef::key(key.as_str()), Alt::decorative()));
        }
        stack = stack.child(inner);
    }
    let checked = ok(&encode(stack));
    let mut sources = Vec::new();
    fn walk(node: &model::ValidNode<Icon>, sources: &mut Vec<Option<ImageSource>>) {
        match node.kind() {
            ValidKind::Stack { children, .. } => children.iter().for_each(|c| walk(c, sources)),
            ValidKind::Image { source, .. } => sources.push(source.clone()),
            _ => {}
        }
    }
    walk(only(&checked.value), &mut sources);
    assert_eq!(sources.len(), 260);
    assert_eq!(
        sources.iter().filter(|source| source.is_some()).count(),
        256
    );
    assert!(sources[256..].iter().all(Option::is_none));
    assert_eq!(kinds(&checked), [DiagnosticKind::ImagesCut]);
}

#[test]
fn a_grid_cell_may_show_an_image() {
    let wire = encode(
        ui::grid("Shots", ui::CellSize::Large, ui::Aspect::Landscape).item(
            ui::item("s", "Shot").cell(ui::Cell::image(ImageRef::key("s"), Alt::text("Shot"))),
        ),
    );
    let checked = ok(&wire);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
}

// --- inline content -----------------------------------------------------------

#[test]
fn an_inline_holds_code_markdown_and_a_package_image() {
    let contents: Vec<model::Content> = vec![
        ui::code("let x = 1;").into(),
        ui::markdown("*x*").into(),
        ui::image(ImageRef::asset("a.png"), Alt::text("A")).into(),
    ];
    for content in contents {
        let wire = encode(ui::inline("i", "Title", content.clone()));
        let checked = model::validate_inline(&wire, &Caps::HOST);
        assert!(checked.is_ok(), "{content:?}: {checked:?}");
        assert!(
            content.validate().is_ok(),
            "as content of its own: {content:?}"
        );
    }
}

#[test]
fn an_inline_still_refuses_a_scroll_area() {
    let wire = encode(ui::inline("i", "Title", ui::scroll("s", ui::text("x"))));
    assert_eq!(refusal(&wire), RefusalKind::LaterStep);
}

#[test]
fn image_uses_lists_every_image_with_the_item_whose_cell_shows_it() {
    let keys: Vec<String> = (0..1_000).map(|n| format!("k{n}")).collect();
    let grid = ui::grid::<Msg>("Shots", ui::CellSize::Small, ui::Aspect::Square).items(
        &keys,
        |key| key.as_str(),
        |key| {
            ui::item(key.as_str(), key.as_str()).cell(ui::Cell::image(
                ImageRef::key(key.as_str()),
                Alt::decorative(),
            ))
        },
    );
    let detail = ui::detail(
        "k500",
        ui::scroll("s", ui::image(ImageRef::asset("big.png"), Alt::text("Big"))),
    );
    let request = torchsnap_gadget_ui::window::WindowRequest {
        start: 500,
        count: 2,
        ..torchsnap_gadget_ui::window::WindowRequest::default()
    };
    let node: ui::Node<Msg> =
        torchsnap_gadget_ui::window::scope(request, || ui::with_detail(grid, Some(detail)).into());
    let uses: Vec<(Option<&str>, Option<u32>)> = ui::image_uses(&node)
        .into_iter()
        .map(|used| (used.source.key_ref(), used.item))
        .collect();
    assert_eq!(
        uses,
        [
            (Some("k500"), Some(500)),
            (Some("k501"), Some(501)),
            (None, None)
        ]
    );
}

// --- layout estimates ------------------------------------------------------------

#[test]
fn the_layout_estimates_the_new_kinds() {
    use torchsnap_gadget_ui::layout::{HOST, INLINE_MAX_HEIGHT, estimate_height};
    let height = |node: ui::Node<Msg>| estimate_height(&node, &HOST);
    let image_height = INLINE_MAX_HEIGHT - 2.0 * HOST.frame_padding_y;

    assert_eq!(height(ui::code("a\nb\nc").into()), 3.0 * HOST.text_mono);
    assert_eq!(
        height(ui::code("").into()),
        HOST.text_mono,
        "at least a line"
    );
    assert_eq!(height(ui::markdown("# A\nb").into()), 2.0 * HOST.text_body);
    assert_eq!(
        height(ui::image(ImageRef::asset("a.png"), Alt::text("A")).into()),
        image_height
    );
    assert_eq!(
        height(ui::scroll("s", ui::code("a\nb")).into()),
        2.0 * HOST.text_mono
    );
    assert_eq!(
        height(ui::split(Share::Half, ui::code("a"), ui::code("a\nb\nc")).into()),
        3.0 * HOST.text_mono,
        "the taller pane"
    );
    assert_eq!(
        height(ui::detail("k", ui::code("a\nb")).into()),
        2.0 * HOST.text_mono
    );
    assert_eq!(
        height(ui::with_detail(ui::list::<Msg>("L"), None).into()),
        0.0
    );

    let grid = ui::grid::<Msg>("G", ui::CellSize::Medium, ui::Aspect::Landscape)
        .item(ui::item("a", "A"))
        .item(ui::item("b", "B"));
    assert_eq!(
        height(grid.into()),
        2.0 * 90.0,
        "one cell of the class's width a row"
    );
    let rows = ui::list::<Msg>("L")
        .rows(ui::RowSize::Triple)
        .item(ui::item("a", "A"));
    assert_eq!(height(rows.into()), 96.0);
}

#[test]
fn the_layout_estimates_the_new_valid_kinds() {
    use crate::estimate_valid_height;
    use torchsnap_gadget_ui::layout::{HOST, INLINE_MAX_HEIGHT};
    let view = ok(&encode(
        ui::vstack()
            .gap(ui::Gap::None)
            .child(ui::scroll("s", ui::code("a\nb")))
            .child(ui::markdown("x\ny\nz"))
            .child(ui::image(ImageRef::key("k"), Alt::decorative())),
    ))
    .value;
    let expected = 2.0 * HOST.text_mono
        + 3.0 * HOST.text_body
        + (INLINE_MAX_HEIGHT - 2.0 * HOST.frame_padding_y);
    assert_eq!(estimate_valid_height(only(&view), &HOST), expected);
}

// --- placement paths -----------------------------------------------------------

fn split_wire(props: Vec<Prop>, second: WireNode, extra: Vec<WireNode>) -> WireTree {
    let mut nodes = vec![
        WireNode {
            kind: "ts.split".into(),
            key: None,
            props,
            children: vec![1, 2],
        },
        WireNode {
            kind: "ts.text".into(),
            key: None,
            props: vec![Prop::new("text", text("first"))],
            children: Vec::new(),
        },
        second,
    ];
    nodes.extend(extra);
    WireTree {
        nodes,
        props: Vec::new(),
    }
}

fn text_node(content: &str) -> WireNode {
    WireNode {
        kind: "ts.text".into(),
        key: None,
        props: vec![Prop::new("text", text(content))],
        children: Vec::new(),
    }
}

fn header_texts(view: &model::ValidView<Icon>) -> Vec<String> {
    view.header()
        .iter()
        .filter_map(|node| match node.kind() {
            ValidKind::Text { content, .. } => Some(content.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_split_of_a_newer_level_takes_its_fallback_refuses_or_leaves_nothing() {
    let newer = || Prop::new("requires-ui", Value::Int(2));
    let fallback = split_wire(
        vec![newer(), Prop::new("fallback", Value::Nodes(vec![3]))],
        text_node("second"),
        vec![text_node("older")],
    );
    let checked = ok(&fallback);
    assert!(checked.value.split().is_none());
    assert_eq!(header_texts(&checked.value), ["older"]);
    assert!(kinds(&checked).contains(&DiagnosticKind::UnusableKind));

    let required = split_wire(
        vec![newer(), Prop::new("required", Value::Flag(true))],
        text_node("second"),
        Vec::new(),
    );
    assert_eq!(refusal(&required), RefusalKind::RequiredNodeUnusable);

    let dropped = split_wire(vec![newer()], text_node("second"), Vec::new());
    assert_eq!(
        refusal(&dropped),
        RefusalKind::RootUnusable,
        "nothing is left to show"
    );
}

#[test]
fn a_second_pane_that_cannot_be_used_leaves_the_first_alone() {
    let wire = split_wire(
        Vec::new(),
        WireNode {
            kind: "ts.unknown".into(),
            key: None,
            props: Vec::new(),
            children: Vec::new(),
        },
        Vec::new(),
    );
    let checked = ok(&wire);
    assert!(checked.value.split().is_none());
    assert_eq!(header_texts(&checked.value), ["first"]);
    assert_eq!(kinds(&checked), [DiagnosticKind::UnknownKind]);
}

#[test]
fn a_detail_that_cannot_be_used_shows_the_placeholder() {
    let detail_of = |key: Option<&str>, props: Vec<Prop>| {
        let mut wire = encode(ui::with_detail(
            list(),
            Some(ui::detail("a", ui::text("About a"))),
        ));
        let at = wire.nodes[0].children[1] as usize;
        wire.nodes[at].key = key.map(str::to_owned);
        wire.nodes[at].props.extend(props);
        wire
    };
    let placeholder = |checked: &model::Checked<model::ValidView<Icon>>| {
        let ValidPane::Detail(detail) = checked.value.split().expect("a split").second() else {
            panic!("a detail");
        };
        detail.for_key().is_none() && detail.content().is_none()
    };

    let bad_key = ok(&detail_of(Some("\u{200B}"), Vec::new()));
    assert!(placeholder(&bad_key));
    assert_eq!(kinds(&bad_key), [DiagnosticKind::KeyRejected]);

    let newer = ok(&detail_of(
        None,
        vec![Prop::new("requires-ui", Value::Int(2))],
    ));
    assert!(placeholder(&newer));
    assert_eq!(kinds(&newer), [DiagnosticKind::UnusableKind]);
}

// --- small helpers ---------------------------------------------------------------

#[test]
fn an_image_ref_prints_its_length_and_not_its_bytes() {
    let printed = format!("{:?}", ImageRef::bytes("scan", vec![9u8; 3]));
    assert_eq!(printed, "Bytes { key: \"scan\", len: 3 }");
    assert_eq!(
        format!("{:?}", ImageRef::asset("a.png")),
        "Asset(\"a.png\")"
    );
    assert_eq!(format!("{:?}", ImageRef::key("k")), "Key(\"k\")");
    assert_eq!(ImageRef::asset("a.png").key_ref(), None);
    assert!(ImageRef::key("k").bytes_ref().is_none());
}

#[test]
fn a_share_is_the_first_pane_s_part_of_the_width() {
    assert_eq!(Share::Third.fraction(), 1.0 / 3.0);
    assert_eq!(Share::TwoFifths.fraction(), 0.4);
    assert_eq!(Share::Half.fraction(), 0.5);
}
