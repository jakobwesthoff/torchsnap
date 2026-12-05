// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of where each cap of [`Caps`] draws its line: the bytes of text
//! each kind counts, the node limit and the node it names, the depth at
//! which each place of a view nests, and the rows and children a cap cuts.
//! Each case takes the cap down to the tree's own size, so a count that is
//! off by one, or a place that forgets to count, shows.

use crate::ValidateView as _;
use crate::model::{
    Caps, DiagnosticKind, KeepIcons, Refusal, RefusalKind, validate_inline, validate_results,
    validate_view, validate_view_with,
};
use crate::test_support::{inline_json, json, results_json, view_json};
use torchsnap_gadget_ui::Never;
use torchsnap_gadget_ui::geometry::{Aspect, CellSize};
use torchsnap_gadget_ui::ui::{self, Accessory, Alt, ImageRef, Node, Share, Tone};
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_ui_kit::Icon;

type Msg = &'static str;

fn emoji(glyph: &str) -> Icon {
    Icon::Emoji(glyph.to_owned())
}

fn is_text_cap(result: Result<impl Sized, Refusal>) -> bool {
    matches!(result, Err(refusal) if refusal.kind == RefusalKind::TooMuchText)
}

/// How many bytes of text the tree's cap counts: the least cap that does
/// not refuse it for its text.
fn counted_bytes(refuses: impl Fn(&Caps) -> bool) -> usize {
    (0..64)
        .find(|&limit| {
            !refuses(&Caps {
                tree_text_bytes: limit,
                ..Caps::HOST
            })
        })
        .expect("the trees of these cases hold under 64 bytes")
}

fn counted_in_view(node: impl Into<Node<Msg>>) -> usize {
    let tree = view_json(node);
    counted_bytes(|caps| is_text_cap(validate_view(&tree, caps)))
}

// --- the text each kind counts ----------------------------------------------------

#[test]
fn every_kind_counts_the_text_it_holds() {
    let cases: Vec<(&str, Node<Msg>, usize)> = vec![
        (
            "a group's title and children",
            ui::group("tt").child(ui::text("x")).into(),
            3,
        ),
        ("a progress label", ui::progress("pp").into(), 2),
        ("a status line", ui::status("sss").into(), 3),
        (
            "an empty state's title, description and icon",
            ui::empty("e").description("dd").icon(emoji("i")).into(),
            4,
        ),
        (
            "both panes of a split",
            ui::split(Share::Half, ui::text("a"), ui::text("bb")).into(),
            3,
        ),
        (
            "a detail's key and content",
            ui::detail("kk", ui::text("x")).into(),
            3,
        ),
        (
            "a scroll's key and child",
            ui::scroll("s", ui::text("xx")).into(),
            3,
        ),
        ("a markdown source", ui::markdown("mmm").into(), 3),
        (
            "an asset image's path and alt text",
            ui::image(ImageRef::asset("a/b"), Alt::text("alt")).into(),
            6,
        ),
        (
            "a stored image's key",
            ui::image(ImageRef::key("kk"), Alt::decorative()).into(),
            2,
        ),
        (
            "an inline's key (the node's too), title, actions and content",
            ui::inline("k", "t", ui::text("x")).primary("l", "c").into(),
            6,
        ),
        (
            "a collection's label, an empty state of it and its row",
            ui::list("L")
                .empty(ui::empty("ee").description("d"))
                .item(ui::item("k", "t"))
                .into(),
            1 + 3 + 2,
        ),
        (
            "a row's text accessory",
            ui::list("L")
                .item(ui::item("k", "t").accessory(Accessory::text("aa")))
                .into(),
            5,
        ),
        (
            "a row's badge accessory",
            ui::list("L")
                .item(ui::item("k", "t").accessory(Accessory::badge("bbb", Tone::Normal)))
                .into(),
            6,
        ),
        (
            "a row's icon accessory",
            ui::list("L")
                .item(ui::item("k", "t").accessory(Accessory::icon(emoji("e"))))
                .into(),
            4,
        ),
        (
            "a row's labelled icon accessory",
            ui::list("L")
                .item(ui::item("k", "t").accessory(Accessory::labelled_icon(emoji("e"), "ll")))
                .into(),
            6,
        ),
        (
            "a row's action command and label",
            ui::list("L")
                .item(ui::item("k", "t").primary("lll", "cc"))
                .into(),
            1 + 2 + 5,
        ),
        (
            "a grid cell's icon",
            ui::grid("L", CellSize::Small, Aspect::Square)
                .item(ui::item("k", "t").cell(ui::Cell::icon(emoji("e"))))
                .into(),
            1 + 2 + 1,
        ),
    ];
    for (name, node, bytes) in cases {
        assert_eq!(counted_in_view(node), bytes, "{name}");
    }
}

#[test]
fn every_kind_of_icon_counts_its_value() {
    let icons = [
        Icon::HeroIcon("h".to_owned()),
        Icon::DataUrl("d".to_owned()),
        Icon::AssetIcon("a".to_owned()),
        Icon::Emoji("e".to_owned()),
        Icon::AppIcon("p".to_owned()),
    ];
    for icon in icons {
        let name = format!("{icon:?}");
        assert_eq!(counted_in_view(ui::icon(icon)), 1, "{name}");
    }
}

#[test]
fn the_rows_of_a_search_response_count_their_text() {
    let tree = results_json(&[ui::item::<Msg>("k", "t").subtitle("s").scored(1)]);
    let counted = counted_bytes(|caps| is_text_cap(validate_results(&tree, caps)));
    assert_eq!(counted, 3);
}

#[test]
fn an_inline_view_counts_its_text() {
    let tree = inline_json(
        ui::inline("k", "t", ui::text("x"))
            .primary("l", "c")
            .scored(1),
    );
    let counted = counted_bytes(|caps| is_text_cap(validate_inline(&tree, caps)));
    assert_eq!(counted, 5);
}

// --- the key before cleaning -------------------------------------------------------

#[test]
fn a_key_of_exactly_the_raw_limit_is_not_refused_for_its_length() {
    let at_limit = view_json(ui::divider().key("k".repeat(Caps::HOST.raw_key_bytes)));
    let refusal = validate_view(&at_limit, &Caps::HOST).err();
    assert_ne!(
        refusal.map(|refusal| refusal.kind),
        Some(RefusalKind::KeyTooLong)
    );

    let past = view_json(ui::divider().key("k".repeat(Caps::HOST.raw_key_bytes + 1)));
    let refusal = validate_view(&past, &Caps::HOST).expect_err("a key past the limit");
    assert_eq!(refusal.kind, RefusalKind::KeyTooLong);
}

#[test]
fn a_refusal_names_the_kind_of_the_node_it_is_about() {
    let long = "k".repeat(Caps::HOST.raw_key_bytes + 1);
    let cases: Vec<(&str, Node<Msg>)> = vec![
        ("ts.divider", ui::divider().key(&long).into()),
        ("ts.spacer", ui::spacer().key(&long).into()),
        (
            "ts.facts",
            ui::facts(Vec::<(String, String)>::new()).key(&long).into(),
        ),
        ("ts.progress", ui::progress("p").key(&long).into()),
        ("ts.collection", ui::list("L").key(&long).into()),
        ("ts.empty", ui::empty("e").key(&long).into()),
        ("ts.status", ui::status("s").key(&long).into()),
        (
            "ts.split",
            ui::split(Share::Half, ui::text("a"), ui::text("b"))
                .key(&long)
                .into(),
        ),
        ("ts.code", ui::code("c").key(&long).into()),
        ("ts.markdown", ui::markdown("m").key(&long).into()),
    ];
    for (kind, node) in cases {
        let refusal = validate_view(&view_json(node), &Caps::HOST).expect_err(kind);
        assert_eq!(refusal.kind, RefusalKind::KeyTooLong, "{kind}");
        assert!(
            refusal.detail.starts_with(&format!("{kind}: a key of ")),
            "{kind}: {}",
            refusal.detail
        );
    }
}

#[test]
fn an_inline_view_names_each_kind_it_cannot_hold() {
    let cases: Vec<(&str, Node<Never>)> = vec![
        ("ts.collection", ui::list("L").into()),
        ("ts.empty", ui::empty("e").into()),
        ("ts.status", ui::status("s").into()),
        ("ts.detail", ui::detail("k", ui::text("x")).into()),
        (
            "ts.split",
            ui::split(Share::Half, ui::text("a"), ui::text("b")).into(),
        ),
        ("ts.inline", ui::inline("k2", "t", ui::text("x")).into()),
    ];
    for (kind, content) in cases {
        let tree = inline_json(ui::inline("k", "t", content).scored(1));
        let refusal = validate_inline(&tree, &Caps::HOST).expect_err(kind);
        assert_eq!(
            refusal.detail,
            format!("{kind} cannot be placed inside an inline view")
        );
    }
}

// --- the node limit and the node it names ------------------------------------------------

fn nodes_cap(nodes: usize) -> Caps {
    Caps {
        nodes,
        ..Caps::HOST
    }
}

fn node_limit_detail(node: impl Into<Node<Msg>>, caps: &Caps) -> String {
    let refusal = validate_view(&view_json(node), caps).expect_err("past the node limit");
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    refusal.detail
}

#[test]
fn the_node_past_the_limit_is_named_inside_each_container() {
    let past = |nodes: usize, path: &str| {
        format!(
            "{path}: node number {} of the tree brings it past its limit",
            nodes + 1
        )
    };
    let cases: Vec<(&str, Node<Msg>, usize, &str)> = vec![
        (
            "a group",
            ui::group("G")
                .key("g")
                .child(ui::text("a"))
                .child(ui::text("b"))
                .into(),
            2,
            "/g/#1",
        ),
        (
            "a split's first pane",
            ui::split(Share::Half, ui::text("a"), ui::text("b"))
                .key("s")
                .into(),
            1,
            "/s/#0",
        ),
        (
            "a split's second pane",
            ui::split(Share::Half, ui::text("a"), ui::text("b"))
                .key("s")
                .into(),
            2,
            "/s/#1",
        ),
        (
            "a detail's content",
            ui::detail("k", ui::text("a")).into(),
            1,
            "/#0",
        ),
        (
            "a scroll's child",
            ui::scroll("s", ui::text("a")).into(),
            1,
            "/s/#0",
        ),
        (
            "an inline's content, under the inline's own key",
            ui::vstack()
                .key("r")
                .child(ui::inline("ik", "t", ui::text("x")))
                .into(),
            2,
            "/r/ik/#0",
        ),
        (
            "a node after a collection that fits",
            ui::vstack()
                .child(ui::list("L").item(ui::item("a", "A")))
                .child(ui::text("x"))
                .into(),
            3,
            "/#1",
        ),
    ];
    for (name, node, nodes, path) in cases {
        let detail = node_limit_detail(node, &nodes_cap(nodes));
        assert!(detail.starts_with(&past(nodes, path)), "{name}: {detail}");
    }
}

#[test]
fn a_node_below_the_depth_the_walk_goes_is_not_named() {
    // Four nested stacks: the fourth is node 4 of 3 and stands at depth 4.
    let chain = || -> Node<Msg> {
        ui::vstack()
            .child(ui::vstack().child(ui::vstack().child(ui::vstack())))
            .into()
    };
    let named = node_limit_detail(
        chain(),
        &Caps {
            nodes: 3,
            depth: 4,
            ..Caps::HOST
        },
    );
    assert!(named.starts_with("/#0/#0/#0: node number 4"), "{named}");

    let unnamed = node_limit_detail(
        chain(),
        &Caps {
            nodes: 3,
            depth: 3,
            ..Caps::HOST
        },
    );
    assert_eq!(unnamed, "4 nodes, the limit is 3");
}

#[test]
fn a_long_path_keeps_its_end_at_a_character_boundary() {
    // The path is `/`, the key and `/#0`: 513 bytes, of which the last 256
    // start in the middle of a two-byte character.
    let key = format!("a{}", "é".repeat(254));
    let detail = node_limit_detail(ui::vstack().key(key).child(ui::text("x")), &nodes_cap(1));
    let tail = format!("…{}/#0: node number 2", "é".repeat(126));
    assert!(detail.starts_with(&tail), "{detail}");
}

#[test]
fn an_inline_view_holds_as_many_nodes_as_the_cap_and_no_more() {
    let caps = nodes_cap(3);
    let one = ui::vstack().child(ui::text("a"));
    let fits = inline_json(ui::inline("k", "t", one).scored(1));
    assert!(validate_inline(&fits, &caps).is_ok());
    let stack = ui::vstack().child(ui::text("a")).child(ui::text("b"));
    let past = inline_json(ui::inline("k", "t", stack).scored(1));
    let refusal = validate_inline(&past, &nodes_cap(3)).expect_err("four nodes");
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    assert_eq!(refusal.detail, "the tree holds 4 nodes, the limit is 3");
}

#[test]
fn the_rows_of_a_response_hold_as_many_nodes_as_the_cap_and_no_more() {
    let rows = |count: usize| -> TreeJson {
        let rows: Vec<_> = (0..count)
            .map(|index| ui::item::<Msg>(format!("k{index}"), "t").scored(1))
            .collect();
        results_json(&rows)
    };
    // The rows and the response that holds them.
    assert!(validate_results(&rows(2), &nodes_cap(3)).is_ok());
    let refusal = validate_results(&rows(3), &nodes_cap(3)).expect_err("three rows");
    assert_eq!(refusal.kind, RefusalKind::TooManyNodes);
    assert_eq!(refusal.detail, "the tree holds 4 nodes, the limit is 3");
}

// --- what a cap cuts --------------------------------------------------------------------

#[test]
fn rows_past_the_cap_are_counted_as_cut() {
    let rows = |count: usize| -> TreeJson {
        let rows: Vec<_> = (0..count)
            .map(|index| ui::item::<Msg>(format!("k{index}"), "t").scored(1))
            .collect();
        results_json(&rows)
    };
    let caps = Caps {
        items: 2,
        ..Caps::HOST
    };
    let checked = validate_results(&rows(5), &caps).expect("valid");
    assert_eq!(checked.value.cut(), 3);
    assert_eq!(checked.value.items().len(), 2);
    let checked = validate_results(&rows(2), &caps).expect("valid");
    assert_eq!(checked.value.cut(), 0);
}

#[test]
fn children_past_the_cap_are_counted_in_the_diagnostic() {
    let stack = ui::vstack().children((0..300).map(|_| ui::text("x")));
    let checked = validate_view(&view_json(stack), &Caps::HOST).expect("valid");
    let cut: Vec<_> = checked
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.kind == DiagnosticKind::ChildrenCut)
        .map(|diagnostic| diagnostic.detail.as_str())
        .collect();
    assert_eq!(cut, ["44 children over the limit of 256 are cut"]);
}

#[test]
fn children_of_a_stack_that_holds_the_collection_are_cut_at_the_cap() {
    let cut_by = |texts: usize| -> Vec<String> {
        let stack = ui::vstack()
            .child(ui::list("L"))
            .children((0..texts).map(|_| ui::text("x")));
        let checked = validate_view(&view_json(stack), &Caps::HOST).expect("valid");
        checked
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.kind == DiagnosticKind::ChildrenCut)
            .map(|diagnostic| diagnostic.detail.clone())
            .collect()
    };
    assert!(cut_by(255).is_empty(), "256 children are the cap");
    assert_eq!(cut_by(299), ["44 children over the limit of 256 are cut"]);
}

#[test]
fn an_offset_without_a_total_names_the_list_as_empty() {
    let tree = json(
        r#"{"kind":{"ts.collection":{"label":"L","layout":{"rows":{}},"offset":1,"items":[{"key":"a","title":"A"}]}}}"#,
    );
    let refusal = validate_view(&tree, &Caps::HOST).expect_err("an offset without a total");
    assert_eq!(refusal.kind, RefusalKind::Window);
    assert_eq!(
        refusal.detail,
        "/: 1 items from item 1 do not fit a list of 0"
    );
}

#[test]
fn the_items_besides_the_window_do_not_crowd_it() {
    // A list of 400 rows built outside a window scope keeps 50. With the 962
    // nodes besides them the tree is over the window's 1 000 nodes, but
    // the nodes besides the rows are under it.
    let mut list = ui::list("L");
    for index in 0..400 {
        list = list.item(ui::item::<Msg>(format!("k{index}"), "t"));
    }
    let node: Node<Msg> = ui::vstack()
        .child(list)
        .children((0..960).map(|_| ui::text("x")))
        .into();
    assert_eq!(node.item_wire_nodes(), 50);
    let checked = node
        .validate_view_with(|message| Ok((*message).to_owned()))
        .expect("valid");
    assert!(
        checked
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.kind != DiagnosticKind::CrowdedWindow),
        "{:?}",
        checked.diagnostics
    );
}

#[test]
fn a_host_that_does_not_set_highlights_leaves_the_gadgets_alone() {
    let node: Node<Msg> = ui::list("L")
        .item(ui::item("a", "Alpha").title_highlights(vec![0, 2]))
        .into();
    let checked = validate_view_with(&view_json(node), &Caps::HOST, &mut KeepIcons).expect("valid");
    let collection = checked.value.collection().expect("a collection");
    let item = collection.items()[0].item().expect("an item");
    assert_eq!(item.title_highlights(), [0, 2]);
}

// --- the walk says where a kind may not stand ---------------------------------------------

#[test]
fn a_view_names_its_rule_for_a_misplaced_inline() {
    let node: Node<Msg> = ui::group("G")
        .child(ui::inline("k", "t", ui::text("x")))
        .into();
    let refusal = validate_view(&view_json(node), &Caps::HOST).expect_err("an inline in a group");
    assert_eq!(refusal.kind, RefusalKind::MisplacedKind);
    assert!(
        refusal
            .detail
            .starts_with("ts.inline cannot stand here: a view's inline and collection stand in vertical stacks only"),
        "{}",
        refusal.detail
    );
}

// --- the depth each place nests at ---------------------------------------------------------

fn depth_cap(depth: usize) -> Caps {
    Caps {
        depth,
        ..Caps::HOST
    }
}

/// Checks that `node` is refused as too deep with `refused` as the cap and
/// accepted with `accepted`.
fn nests_at(name: &str, node: impl Into<Node<Msg>>, refused: usize, accepted: usize) {
    let tree = view_json(node);
    let refusal = validate_view(&tree, &depth_cap(refused)).expect_err(name);
    assert_eq!(
        refusal.kind,
        RefusalKind::TooDeep,
        "{name}: {}",
        refusal.detail
    );
    let result = validate_view(&tree, &depth_cap(accepted));
    assert!(
        result.is_ok(),
        "{name}: {:?}",
        result.err().map(|refusal| refusal.detail)
    );
}

#[test]
fn a_collection_below_a_stack_stands_one_level_down() {
    nests_at(
        "a collection in a stack",
        ui::vstack().child(ui::list("L")),
        1,
        2,
    );
}

#[test]
fn an_empty_state_stands_one_level_below_its_collection() {
    nests_at(
        "the empty state of the root collection",
        ui::list("L").empty(ui::empty("none")),
        1,
        2,
    );
}

#[test]
fn a_grid_cell_stands_two_levels_below_its_collection() {
    nests_at(
        "the cell of a row of the root grid",
        ui::grid("L", CellSize::Small, Aspect::Square)
            .item(ui::item("k", "t").cell(ui::Cell::icon(emoji("e")))),
        2,
        3,
    );
}

#[test]
fn a_split_places_its_first_pane_one_level_down() {
    let first = ui::vstack().child(ui::list("L"));
    nests_at(
        "a collection in a stack in the first pane",
        ui::split(Share::Half, first, ui::text("x")),
        2,
        3,
    );
}

#[test]
fn a_split_places_its_second_pane_one_level_down() {
    let second = ui::vstack().child(ui::text("x"));
    nests_at(
        "a text in a stack in the second pane",
        ui::split(Share::Half, ui::list("L"), second),
        2,
        3,
    );
}

#[test]
fn a_split_places_its_detail_one_level_down() {
    let detail = ui::detail("a", ui::text("x"));
    nests_at(
        "the content of the detail pane",
        ui::with_detail(ui::list("L"), Some(detail)),
        2,
        3,
    );
}
