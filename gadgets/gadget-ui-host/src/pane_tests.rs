// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the split, the detail, scroll, code, markdown and images: how
//! they are built and encoded, and where the validator lets them stand.

use crate::model;
use crate::model::{DiagnosticKind, ImageSource, RefusalKind, ValidKind, ValidPane};
use crate::test_support::{
    inline_json, json, refusal_of_view, valid_inline, valid_view, valid_view_of, view_json,
    view_refusal,
};
use crate::{ValidateContent as _, ValidateView as _};
use std::sync::Arc;
use torchsnap_gadget_ui::Icon;
use torchsnap_gadget_ui::ui::{self, Alt, ImageFit, ImageRef, Share};
use torchsnap_gadget_ui::wire::TreeJson;

type Msg = &'static str;

/// The tree as JSON values, for asserting what the SDK writes.
fn parsed(tree: &TreeJson) -> serde_json::Value {
    serde_json::from_str(tree.as_str()).expect("the SDK writes JSON")
}

fn ok(node: impl Into<ui::Node<Msg>>) -> model::Checked<model::ValidView<Icon>> {
    valid_view(node)
}

fn refusal(node: impl Into<ui::Node<Msg>>) -> RefusalKind {
    view_refusal(node).kind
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
    let node: ui::Node<Msg> = ui::with_detail(list(), Some(detail)).into();
    let written = parsed(&view_json(node.clone()));
    let split = &written["kind"]["ts.split"];
    assert_eq!(split["share"], "two-fifths");
    assert!(split["first"]["kind"]["ts.collection"].is_object());
    assert_eq!(split["second"]["kind"]["ts.detail"]["for"], "a");

    let checked = ok(node);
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
    let view = ok(ui::with_detail(list(), None)).value;
    let ValidPane::Detail(detail) = view.split().expect("a split").second() else {
        panic!("a detail");
    };
    assert_eq!(detail.for_key(), None);
    assert!(detail.content().is_none());
}

#[test]
fn a_split_may_put_any_display_node_beside_its_first_pane() {
    let view = ok(ui::split(
        Share::Half,
        ui::vstack().child(ui::text("Left")),
        ui::markdown("**Right**"),
    ))
    .value;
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
        assert_eq!(refusal(node), RefusalKind::MisplacedKind, "{case}");
    }
}

#[test]
fn a_split_may_stand_below_display_nodes_and_an_inline() {
    // The shape of architecture 12.4: a summary, an inline, then the list
    // with its detail.
    let view = ok(ui::vstack()
        .child(ui::hstack().child(ui::text("3 on the way")))
        .child(ui::inline("track", "Track 123", ui::text("Track 123")))
        .child(ui::with_detail(list(), None)))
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
    let view = ok(ui::vstack()
        .child(ui::inline("i", "Inline", ui::text("x")))
        .child(ui::text("between"))
        .child(ui::vstack().child(ui::with_detail(list(), None))))
    .value;
    let above = view.split().expect("a split").above();
    assert_eq!((above.header, above.inline, above.between), (0, true, 1));
}

#[test]
fn content_in_the_first_pane_does_not_count_as_above() {
    let view = ok(ui::vstack().child(ui::text("above")).child(ui::split(
        Share::Half,
        ui::vstack().child(ui::text("in the pane")).child(list()),
        ui::text("beside"),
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
        ok(tall)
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
fn a_split_needs_two_panes() {
    for (text, field) in [
        (
            r#"{"kind":{"ts.split":{"first":{"kind":{"ts.text":{"text":"x"}}}}}}"#,
            "second",
        ),
        (
            r#"{"kind":{"ts.split":{"second":{"kind":{"ts.text":{"text":"x"}}}}}}"#,
            "first",
        ),
    ] {
        let refusal = refusal_of_view(&json(text));
        assert_eq!(refusal.kind, RefusalKind::Decode, "{field}");
        assert!(
            refusal.detail.contains(&format!("missing field `{field}`")),
            "{}",
            refusal.detail
        );
    }
}

// --- scroll --------------------------------------------------------------------

#[test]
fn a_scroll_holds_one_child_under_its_key() {
    let node: ui::Node<Msg> = ui::scroll("log", ui::code("line 1\nline 2")).into();
    let written = parsed(&view_json(node.clone()));
    assert_eq!(written["key"], "log");
    assert!(written["kind"]["ts.scroll"]["child"]["kind"]["ts.code"].is_object());
    let view = ok(node).value;
    let ValidKind::Scroll { child, .. } = only(&view).kind() else {
        panic!("a scroll");
    };
    assert!(matches!(child.kind(), ValidKind::Code { .. }));
}

#[test]
fn a_scroll_without_a_key_refuses_the_tree() {
    let tree = json(r#"{"kind":{"ts.scroll":{"child":{"kind":{"ts.text":{"text":"x"}}}}}}"#);
    assert_eq!(refusal_of_view(&tree).kind, RefusalKind::MissingKey);
}

#[test]
fn a_scroll_without_its_child_refuses_with_the_field_named() {
    let tree = json(r#"{"key":"log","kind":{"ts.scroll":{}}}"#);
    let refusal = refusal_of_view(&tree);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("missing field `child`"),
        "{}",
        refusal.detail
    );
}

// --- code and markdown ---------------------------------------------------------

#[test]
fn code_keeps_its_lines_and_says_whether_it_wraps() {
    let node: ui::Node<Msg> = ui::code("fn main() {\n\tprintln!()\n}").wrap(true).into();
    assert_eq!(
        parsed(&view_json(node.clone()))["kind"]["ts.code"]["wrap"],
        true
    );
    let view = ok(node).value;
    let ValidKind::Code { text, wrap, .. } = only(&view).kind() else {
        panic!("code");
    };
    assert_eq!(text, "fn main() {\n\tprintln!()\n}");
    assert!(wrap);

    let plain = ok(ui::code("x")).value;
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
        let checked = ok(node);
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
    let node: ui::Node<Msg> = ui::markdown("# Title\n\nSee [docs](https://example.com).").into();
    assert_eq!(
        parsed(&view_json(node.clone()))["kind"]["ts.markdown"]["source"],
        "# Title\n\nSee [docs](https://example.com)."
    );
    let view = ok(node).value;
    assert!(
        matches!(only(&view).kind(), ValidKind::Markdown { source, .. } if source.starts_with("# Title"))
    );
}

// --- images ----------------------------------------------------------------------

#[test]
fn an_image_names_its_source_alt_and_fit() {
    let bytes: Arc<[u8]> = Arc::from(&b"PNGDATA"[..]);
    let node: ui::Node<Msg> = ui::vstack()
        .child(ui::image(
            ImageRef::asset("img/logo.png"),
            Alt::text("Logo"),
        ))
        .child(
            ui::image(ImageRef::bytes("shot-1", bytes.clone()), Alt::decorative())
                .fit(ImageFit::Cover),
        )
        .child(ui::image(ImageRef::key("shot-1"), Alt::text("Again")))
        .into();
    let tree = view_json(node.clone());
    let written = parsed(&tree);
    let images = &written["kind"]["ts.stack"]["children"];
    let asset = &images[0]["kind"]["ts.image"];
    assert_eq!(
        asset["source"],
        serde_json::json!({"asset": "img/logo.png"})
    );
    assert_eq!(asset["alt"], serde_json::json!({"text": "Logo"}));
    let shot = &images[1]["kind"]["ts.image"];
    assert_eq!(shot["source"], serde_json::json!({"key": "shot-1"}));
    assert_eq!(shot["alt"], "decorative");
    assert_eq!(shot["fit"], "cover");
    assert!(
        !tree.as_str().contains("PNGDATA"),
        "bytes never ride in the tree"
    );

    let checked = ok(node);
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
fn an_image_with_a_blank_alt_text_refuses_the_tree() {
    let blank = ui::image(ImageRef::asset("a.png"), Alt::text("  "));
    assert_eq!(refusal(blank), RefusalKind::MissingAlt);
}

#[test]
fn an_image_without_alt_or_with_a_source_the_types_do_not_know_refuses_with_the_field_named() {
    let cases = [
        (
            "no alt",
            r#"{"kind":{"ts.image":{"source":{"asset":"a.png"}}}}"#,
            "view.kind.ts.image: missing field `alt`",
        ),
        (
            "a file source",
            r#"{"kind":{"ts.image":{"source":{"file":"a.png"},"alt":"decorative"}}}"#,
            "view.kind.ts.image.source: unknown variant `file`",
        ),
    ];
    for (case, text, start) in cases {
        let refusal = refusal_of_view(&json(text));
        assert_eq!(refusal.kind, RefusalKind::Decode, "{case}");
        assert!(
            refusal.detail.starts_with(start),
            "{case}: {}",
            refusal.detail
        );
    }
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
    let checked = ok(stack);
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
    let checked = ok(
        ui::grid("Shots", ui::CellSize::Large, ui::Aspect::Landscape).item(
            ui::item("s", "Shot").cell(ui::Cell::image(ImageRef::key("s"), Alt::text("Shot"))),
        ),
    );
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
        let tree = inline_json(ui::inline::<Msg>("i", "Title", content.clone()).scored(1));
        valid_inline(&tree);
        assert!(
            content.validate().is_ok(),
            "as content of its own: {content:?}"
        );
    }
}

#[test]
fn an_inline_still_refuses_a_scroll_area() {
    let inline = ui::inline::<Msg>("i", "Title", ui::scroll("s", ui::text("x")));
    assert_eq!(refusal(inline), RefusalKind::LaterStep);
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
    let view = ok(ui::vstack()
        .gap(ui::Gap::None)
        .child(ui::scroll("s", ui::code("a\nb")))
        .child(ui::markdown("x\ny\nz"))
        .child(ui::image(ImageRef::key("k"), Alt::decorative())))
    .value;
    let expected = 2.0 * HOST.text_mono
        + 3.0 * HOST.text_body
        + (INLINE_MAX_HEIGHT - 2.0 * HOST.frame_padding_y);
    assert_eq!(estimate_valid_height(only(&view), &HOST), expected);
}

// --- placement paths -----------------------------------------------------------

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
fn a_second_pane_that_cannot_be_used_leaves_the_first_alone() {
    let second = ui::text("second").key("\u{200b}");
    let checked = ok(ui::split(Share::Half, ui::text("first"), second));
    assert!(checked.value.split().is_none());
    assert_eq!(header_texts(&checked.value), ["first"]);
    assert_eq!(kinds(&checked), [DiagnosticKind::KeyRejected]);
}

#[test]
fn a_detail_that_cannot_be_used_shows_the_placeholder() {
    let node: ui::Node<Msg> =
        ui::with_detail(list(), Some(ui::detail("a", ui::text("About a")))).into();
    let written = view_json(node);
    // The builders give a detail no key, so the key is written into the text.
    let keyed = written.as_str().replace(
        r#"{"kind":{"ts.detail""#,
        r#"{"key":"\u200b","kind":{"ts.detail""#,
    );
    assert_ne!(keyed, written.as_str(), "the detail is where the text says");

    let bad_key = valid_view_of(&json(keyed));
    let ValidPane::Detail(detail) = bad_key.value.split().expect("a split").second() else {
        panic!("a detail");
    };
    assert!(detail.for_key().is_none() && detail.content().is_none());
    assert_eq!(kinds(&bad_key), [DiagnosticKind::KeyRejected]);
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
