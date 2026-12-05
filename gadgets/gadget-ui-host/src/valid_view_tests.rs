// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the validator for a view's tree: where the inline, the
//! collection and the status line may stand, what refuses the tree and
//! what is repaired.

use crate::ValidateView as _;
use crate::model;
use crate::model::{
    Caps, Checked, DiagnosticKind, RefusalKind, ValidAccessory, ValidKind, ValidView,
};
use torchsnap_gadget_ui::ui::{self, Accessory};
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Action, Icon, Prop, Slot, Value};

type Msg = &'static str;

fn wire(node: impl Into<ui::Node<Msg>>) -> WireTree {
    node.into()
        .encode_with(|message| Ok(message.to_string()))
        .expect("every message encodes")
}

fn view_of(wire: &WireTree) -> Result<Checked<ValidView<Icon>>, model::Refusal> {
    model::validate_view(wire, &Caps::HOST)
}

fn ok(wire: &WireTree) -> Checked<ValidView<Icon>> {
    view_of(wire).unwrap_or_else(|refusal| panic!("expected a valid view, got {refusal}"))
}

fn refusal(wire: &WireTree) -> RefusalKind {
    match view_of(wire) {
        Ok(checked) => panic!("expected a refusal, got {checked:?}"),
        Err(refusal) => refusal.kind,
    }
}

fn kinds<T>(checked: &Checked<T>) -> Vec<DiagnosticKind> {
    checked.diagnostics.iter().map(|d| d.kind).collect()
}

fn t(name: &str, value: &str) -> Prop {
    Prop::new(name, Value::Text(value.into()))
}

fn node(kind: &str, key: Option<&str>, props: Vec<Prop>, children: Vec<u32>) -> WireNode {
    WireNode {
        kind: kind.into(),
        key: key.map(str::to_owned),
        props,
        children,
    }
}

fn tree(nodes: Vec<WireNode>) -> WireTree {
    WireTree {
        nodes,
        props: Vec::new(),
    }
}

fn item(key: &str) -> ui::Item<Msg> {
    ui::item(key, key.to_uppercase()).primary("Copy", "copy")
}

fn list() -> ui::Collection<'static, Msg> {
    ui::list("History").item(item("a")).item(item("b"))
}

fn inline() -> ui::Inline<Msg> {
    ui::inline("result", "4", ui::content::value("4", "2+2")).primary("Copy", "copy")
}

/// The key of each slot in order, `-` for an inert one.
fn item_keys(view: &ValidView<Icon>) -> Vec<&str> {
    view.collection()
        .expect("a collection")
        .items()
        .iter()
        .map(|slot| slot.item().map_or("-", |item| item.key()))
        .collect()
}

// --- placement -----------------------------------------------------------

#[test]
fn a_calculator_like_view_decodes_without_diagnostics() {
    let view: ui::Node<Msg> = ui::vstack()
        .child(inline())
        .child(
            ui::list("History")
                .filter_matcher()
                .items(&["h1", "h2"], |key| *key, |key| item(key))
                .empty(ui::empty("No calculations yet")),
        )
        .into();
    let checked = view
        .validate_view_with(|message| Ok(message.to_string()))
        .expect("valid");

    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let view = checked.value;
    assert!(view.header().is_empty());
    assert!(view.footer().is_empty());
    assert_eq!(view.inline().expect("an inline").title(), "4");
    let collection = view.collection().expect("a collection");
    assert_eq!(collection.label(), "History");
    assert_eq!(collection.filter(), model::Filter::Matcher);
    assert_eq!(item_keys(&view), ["h1", "h2"]);
    assert_eq!(
        collection.empty().expect("an empty state").title(),
        "No calculations yet"
    );
}

#[test]
fn display_nodes_split_into_header_and_footer_around_the_list() {
    let view = ok(&wire(
        ui::vstack()
            .child(ui::text("Today").title())
            .child(ui::vstack().child(ui::text("above")).child(inline()))
            .child(list())
            .child(ui::text("below")),
    ))
    .value;

    let texts = |nodes: &[model::ValidNode<Icon>]| -> Vec<String> {
        nodes
            .iter()
            .map(|node| match node.kind() {
                ValidKind::Text { content, .. } => content.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(texts(view.header()), ["Today", "above"]);
    assert!(view.inline().is_some());
    assert!(view.between().is_empty());
    assert!(view.collection().is_some());
    assert_eq!(texts(view.footer()), ["below"]);

    let view = ok(&wire(
        ui::vstack()
            .child(inline())
            .child(ui::text("between"))
            .child(list()),
    ))
    .value;
    assert_eq!(texts(view.between()), ["between"]);
    assert!(view.header().is_empty());
    assert!(view.footer().is_empty());
}

#[test]
fn a_document_without_collection_is_all_header() {
    let view = ok(&wire(
        ui::vstack()
            .child(ui::text("a"))
            .child(ui::status("b"))
            .child(ui::text("c")),
    ))
    .value;

    assert_eq!(view.header().len(), 1, "the root stack stays whole");
    assert!(view.inline().is_none());
    assert!(view.collection().is_none());
    assert!(view.footer().is_empty());
    assert_eq!(view.status(), Some("b"));
}

#[test]
fn a_lone_collection_or_empty_state_is_a_view() {
    let view = ok(&wire(list())).value;
    assert_eq!(item_keys(&view), ["a", "b"]);

    let view = ok(&wire(ui::empty("Gone").description("It was deleted"))).value;
    let [empty] = view.header() else {
        panic!("one node");
    };
    let ValidKind::Empty {
        title, description, ..
    } = empty.kind()
    else {
        panic!("an empty state");
    };
    assert_eq!(title, "Gone");
    assert_eq!(description.as_deref(), Some("It was deleted"));
}

#[test]
fn placement_mistakes_refuse_the_tree() {
    let cases: Vec<(&str, ui::Node<Msg>)> = vec![
        (
            "two collections",
            ui::vstack().child(list()).child(list()).into(),
        ),
        (
            "an inline after the collection",
            ui::vstack().child(list()).child(inline()).into(),
        ),
        (
            "two inlines",
            ui::vstack().child(inline()).child(inline()).into(),
        ),
        (
            "a collection under a horizontal stack",
            ui::hstack().child(list()).into(),
        ),
        (
            "an inline under a horizontal stack",
            ui::vstack().child(ui::hstack().child(inline())).into(),
        ),
        (
            "a second status",
            ui::vstack()
                .child(ui::status("a"))
                .child(ui::vstack().child(ui::status("b")))
                .into(),
        ),
    ];
    for (case, node) in cases {
        assert_eq!(refusal(&wire(node)), RefusalKind::MisplacedKind, "{case}");
    }
}

#[test]
fn a_status_or_a_collection_inside_an_inline_is_refused() {
    let content: model::Content = ui::vstack().child(ui::status("x")).into();
    let wire_status = wire(ui::inline::<Msg>("i", "t", content));
    assert_eq!(refusal(&wire_status), RefusalKind::MisplacedKind);

    let collection_inside = tree(vec![
        node("ts.inline", Some("i"), vec![t("title", "t")], vec![1]),
        node("ts.collection", None, vec![t("label", "l")], vec![]),
    ]);
    assert_eq!(refusal(&collection_inside), RefusalKind::MisplacedKind);
}

#[test]
fn a_grid_is_a_collection_of_a_view() {
    let grid = tree(vec![node(
        "ts.collection",
        None,
        vec![t("label", "Emoji"), t("layout", "grid")],
        vec![],
    )]);
    let view = ok(&grid).value;
    assert_eq!(
        view.collection().expect("a collection").layout(),
        ui::CollectionLayout::Grid(ui::CellSize::Small, ui::Aspect::Square),
        "the defaults"
    );
}

#[test]
fn rows_outside_a_collection_are_refused() {
    for kind in ["ts.item", "ts.results"] {
        let wire = tree(vec![
            node("ts.stack", None, vec![], vec![1]),
            node(kind, Some("k"), vec![t("title", "T")], vec![]),
        ]);
        assert_eq!(refusal(&wire), RefusalKind::MisplacedKind, "{kind}");
    }
}

#[test]
fn a_form_is_an_unknown_kind_in_a_view() {
    let wire = tree(vec![
        node("ts.stack", None, vec![], vec![1, 2]),
        node("ts.form", None, vec![], vec![]),
        node("ts.text", None, vec![t("text", "x")], vec![]),
    ]);
    let checked = ok(&wire);
    assert_eq!(kinds(&checked), [DiagnosticKind::UnknownKind]);
}

#[test]
fn a_collection_needs_a_label_and_an_empty_action_needs_one_too() {
    assert_eq!(
        refusal(&wire(ui::list::<Msg>("  "))),
        RefusalKind::MissingLabel
    );
    let blank_action = ui::list("History").empty(ui::empty("Nothing").action(" ", "help"));
    assert_eq!(refusal(&wire(blank_action)), RefusalKind::MissingLabel);
}

/// A wire placement node that asks for a newer vocabulary level, with or
/// without a fallback and the `required` flag, inside a vertical stack.
fn newer(kind: &str, fallback: bool, required: bool) -> WireTree {
    let mut props = vec![
        t("label", "L"),
        t("title", "T"),
        t("text", "S"),
        Prop::new("requires-ui", Value::Int(2)),
    ];
    if fallback {
        props.push(Prop::new("fallback", Value::Nodes(vec![2])));
    }
    if required {
        props.push(Prop::new("required", Value::Flag(true)));
    }
    let mut nodes = vec![
        node("ts.stack", None, vec![], vec![1]),
        node(kind, Some("k"), props, vec![]),
    ];
    if fallback {
        nodes.push(node("ts.text", None, vec![t("text", "older")], vec![]));
    }
    tree(nodes)
}

#[test]
fn a_placement_node_of_a_newer_level_takes_its_fallback_or_is_dropped_or_refuses() {
    for kind in ["ts.collection", "ts.inline", "ts.empty", "ts.status"] {
        let dropped = ok(&newer(kind, false, false));
        assert!(
            kinds(&dropped).contains(&DiagnosticKind::UnusableKind),
            "{kind}: {dropped:?}"
        );
        assert!(dropped.value.collection().is_none(), "{kind}");
        assert!(dropped.value.inline().is_none(), "{kind}");

        let fallen_back = ok(&newer(kind, true, false)).value;
        let texts: Vec<_> = fallen_back
            .header()
            .iter()
            .flat_map(|node| match node.kind() {
                ValidKind::Stack { children, .. } => children.clone(),
                _ => vec![node.clone()],
            })
            .filter_map(|node| match node.kind() {
                ValidKind::Text { content, .. } => Some(content.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, ["older"], "{kind}");

        assert_eq!(
            refusal(&newer(kind, false, true)),
            RefusalKind::RequiredNodeUnusable,
            "{kind}"
        );
        let detail = view_of(&newer(kind, false, true))
            .expect_err("a required node of a newer level refuses the view")
            .detail;
        assert!(
            detail.ends_with(&format!(
                "a required node is unusable: {kind} needs a newer vocabulary level than 1"
            )),
            "{kind}: {detail}"
        );
    }
}

#[test]
fn an_item_of_a_newer_level_follows_the_same_rule() {
    let collection = |child: WireNode, extra: Vec<WireNode>| {
        let mut nodes = vec![
            node("ts.collection", None, vec![t("label", "L")], vec![1, 2]),
            child,
            node("ts.item", Some("b"), vec![t("title", "B")], vec![]),
        ];
        nodes.extend(extra);
        tree(nodes)
    };
    let newer_item = |props: Vec<Prop>| {
        let mut all = vec![t("title", "A"), Prop::new("requires-ui", Value::Int(2))];
        all.extend(props);
        node("ts.item", Some("a"), all, vec![])
    };

    let dropped = ok(&collection(newer_item(vec![]), vec![]));
    assert_eq!(
        item_keys(&dropped.value),
        ["-", "b"],
        "the unusable item keeps its place"
    );
    assert_eq!(kinds(&dropped), [DiagnosticKind::UnusableKind]);

    let fallback = ok(&collection(
        newer_item(vec![Prop::new("fallback", Value::Nodes(vec![3]))]),
        vec![node(
            "ts.item",
            Some("a"),
            vec![t("title", "Older A")],
            vec![],
        )],
    ));
    assert_eq!(item_keys(&fallback.value), ["a", "b"]);

    let required = collection(
        newer_item(vec![Prop::new("required", Value::Flag(true))]),
        vec![],
    );
    assert_eq!(refusal(&required), RefusalKind::RequiredNodeUnusable);
    assert_eq!(
        view_of(&required)
            .expect_err("a required row refuses the view")
            .detail,
        "/a: a required row is unusable: ts.item needs a newer vocabulary level than 1"
    );
}

// --- repairs ---------------------------------------------------------------

#[test]
fn more_than_512_items_are_cut_and_sections_past_the_cut_with_them() {
    let keys: Vec<String> = (0..513).map(|n| format!("k{n}")).collect();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let view = ok(&sectioned(
        vec![Value::Texts(vec!["Last".into()])],
        vec![Value::Ints(vec![512])],
        &refs,
    ));
    let collection = view.value.collection().expect("kept");
    assert_eq!(collection.items().len(), 512);
    assert_eq!(
        collection.total(),
        512,
        "a list sent whole holds what is left"
    );
    assert_eq!(
        collection.sections().len(),
        1,
        "the cut emptied the last one"
    );
    assert_eq!(
        kinds(&view),
        [DiagnosticKind::ChildrenCut, DiagnosticKind::EmptySection]
    );
}

#[test]
fn the_cut_row_of_a_views_header_stack_has_its_own_path() {
    let mut nodes = vec![WireNode {
        kind: "ts.stack".into(),
        key: None,
        props: Vec::new(),
        children: (1..=258).collect(),
    }];
    nodes.extend((0..258).map(|position| WireNode {
        kind: "ts.text".into(),
        key: (position == 1).then(|| "more".to_owned()),
        props: vec![Prop::new("text", Value::Text("x".into()))],
        children: Vec::new(),
    }));
    let view = ok(&WireTree {
        nodes,
        props: Vec::new(),
    });
    let ValidKind::Stack { children, .. } = view.value.header()[0].kind() else {
        panic!("the header holds the root stack");
    };
    assert_eq!(children[1].path(), "/more");
    assert_eq!(children[256].path(), "/#more");
}

/// An item with a good key and a blank title is still a stop with its
/// slots: the user can run what it does, and the host draws a placeholder
/// title. A search row with a blank title is dropped as before.
#[test]
fn a_list_item_with_a_blank_title_stays_a_stop_with_its_slots() {
    let view = ok(&wire(
        ui::list("Clipboard")
            .item(ui::item("a", "First"))
            .item(ui::item("blank", " \n ").primary("Paste", "paste")),
    ));
    assert_eq!(kinds(&view), [DiagnosticKind::MissingProperty]);
    let blank = view.value.collection().expect("kept").items()[1]
        .item()
        .expect("a real stop, not an inert slot");
    assert_eq!(blank.key(), "blank");
    assert_eq!(blank.title(), "", "the host draws its placeholder title");
    assert!(blank.actions().primary.is_some(), "its slots stay");

    let rows = model::encode_results(&[ui::item::<Msg>("blank", " ").scored(1)], |message| {
        Ok(message.to_string())
    });
    let checked = model::validate_results(&rows.tree, &model::Caps::HOST).expect("valid");
    assert!(checked.value.items().is_empty(), "a search row is dropped");
}

/// An item the validator cannot use keeps its index as an inert slot, so
/// every later item keeps its position in the list the gadget sent.
#[test]
fn a_repaired_item_keeps_its_index_as_an_inert_slot() {
    let cases: Vec<(&str, ui::Collection<'static, Msg>, DiagnosticKind)> = vec![
        (
            "a duplicate key",
            ui::list("History")
                .item(ui::item("a", "First"))
                .item(ui::item("a", "Second")),
            DiagnosticKind::DuplicateKey,
        ),
        (
            "a key that cleans to nothing",
            ui::list("History")
                .item(ui::item("a", "First"))
                .item(ui::item("\u{200B}", "Second")),
            DiagnosticKind::KeyRejected,
        ),
        (
            "a key over 128 bytes",
            ui::list("History")
                .item(ui::item("a", "First"))
                .item(ui::item("k".repeat(129), "Second")),
            DiagnosticKind::KeyRejected,
        ),
        (
            "an action over the payload cap",
            ui::list("History")
                .item(ui::item("a", "First"))
                .item(ui::item("b", "Second").primary("Go", "m".repeat(5_000).leak())),
            DiagnosticKind::ActionTooLarge,
        ),
    ];
    for (case, list, diagnostic) in cases {
        let view = ok(&wire(list.item(ui::item("c", "Third"))));
        assert_eq!(item_keys(&view.value), ["a", "-", "c"], "{case}");
        assert_eq!(kinds(&view), [diagnostic], "{case}");
        let collection = view.value.collection().expect("kept");
        assert!(collection.items()[1].item().is_none(), "{case}");
        assert_eq!(
            collection.items()[2].item().expect("an item").title(),
            "Third"
        );
    }
}

#[test]
fn an_item_with_the_inline_key_becomes_an_inert_slot() {
    let view =
        ok(&wire(ui::vstack().child(inline()).child(
            ui::list("History").item(item("result")).item(item("b")),
        )));
    assert_eq!(item_keys(&view.value), ["-", "b"]);
    assert_eq!(kinds(&view), [DiagnosticKind::DuplicateKey]);
}

#[test]
fn a_later_item_with_a_taken_key_never_hides_the_first() {
    let view = ok(&wire(
        ui::list("History")
            .item(ui::item("a", "First"))
            .item(ui::item("a", "Second"))
            .initial("a"),
    ));
    let collection = view.value.collection().expect("kept");
    assert_eq!(collection.initial(), Some("a"));
    assert_eq!(
        collection.items()[0].item().expect("an item").title(),
        "First"
    );
}

#[test]
fn an_initial_key_naming_no_item_is_dropped() {
    let view = ok(&wire(list().initial("gone")));
    assert_eq!(view.value.collection().expect("kept").initial(), None);
    assert_eq!(kinds(&view), [DiagnosticKind::BadPropertyValue]);

    let view = ok(&wire(list().initial("b")));
    assert_eq!(view.value.collection().expect("kept").initial(), Some("b"));
}

#[test]
fn sections_become_runs_and_an_empty_section_is_dropped() {
    let view = ok(&wire(
        ui::list("Parcels")
            .item(item("loose"))
            .section("On the way", &["p1", "p2"], |key| *key, |key| item(key))
            .section("Delayed", &[] as &[&str], |key| *key, |key| item(key))
            .section("Delivered", &["p3"], |key| *key, |key| item(key)),
    ));
    let collection = view.value.collection().expect("kept");
    let runs: Vec<(Option<&str>, std::ops::Range<usize>)> = collection
        .sections()
        .iter()
        .map(|run| (run.title(), run.items()))
        .collect();
    assert_eq!(
        runs,
        [
            (None, 0..1),
            (Some("On the way"), 1..3),
            (Some("Delivered"), 3..4)
        ]
    );
    assert_eq!(kinds(&view), [DiagnosticKind::EmptySection]);
}

#[test]
fn a_flat_list_is_one_untitled_run() {
    let view = ok(&wire(list())).value;
    let collection = view.collection().expect("kept");
    let [run] = collection.sections() else {
        panic!("one run");
    };
    assert_eq!(run.title(), None);
    assert_eq!(run.items(), 0..2);
}

/// A collection written by hand, with the section table `titles` and
/// `firsts` and one item per key.
fn sectioned(titles: Vec<Value>, firsts: Vec<Value>, keys: &[&str]) -> WireTree {
    let mut props = vec![t("label", "Parcels")];
    props.extend(
        titles
            .into_iter()
            .map(|value| Prop::new("section-titles", value)),
    );
    props.extend(
        firsts
            .into_iter()
            .map(|value| Prop::new("section-firsts", value)),
    );
    let children = (1..=keys.len() as u32).collect();
    let mut nodes = vec![node("ts.collection", None, props, children)];
    for key in keys {
        nodes.push(node("ts.item", Some(key), vec![t("title", key)], vec![]));
    }
    tree(nodes)
}

fn texts(values: &[&str]) -> Value {
    Value::Texts(values.iter().map(|value| value.to_string()).collect())
}

fn runs(view: &ValidView<Icon>) -> Vec<(Option<&str>, std::ops::Range<usize>)> {
    view.collection()
        .expect("kept")
        .sections()
        .iter()
        .map(|run| (run.title(), run.items()))
        .collect()
}

#[test]
fn the_section_table_gives_the_runs() {
    let view = ok(&sectioned(
        vec![texts(&["On the way", "Delivered"])],
        vec![Value::Ints(vec![1, 3])],
        &["a", "b", "c", "d"],
    ))
    .value;
    assert_eq!(
        runs(&view),
        [
            (None, 0..1),
            (Some("On the way"), 1..3),
            (Some("Delivered"), 3..4)
        ]
    );
}

#[test]
fn a_section_table_that_does_not_fit_the_items_refuses_the_tree() {
    let keys = ["a", "b", "c"];
    let cases = [
        (
            "more titles than firsts",
            vec![texts(&["S", "T"])],
            vec![Value::Ints(vec![0])],
        ),
        ("titles without firsts", vec![texts(&["S"])], vec![]),
        ("firsts without titles", vec![], vec![Value::Ints(vec![0])]),
        (
            "firsts going back",
            vec![texts(&["S", "T"])],
            vec![Value::Ints(vec![2, 1])],
        ),
        (
            "a first past the items",
            vec![texts(&["S"])],
            vec![Value::Ints(vec![4])],
        ),
        (
            "a negative first",
            vec![texts(&["S"])],
            vec![Value::Ints(vec![-1])],
        ),
    ];
    for (case, titles, firsts) in cases {
        assert_eq!(
            refusal(&sectioned(titles, firsts, &keys)),
            RefusalKind::SectionTable,
            "{case}"
        );
    }
}

#[test]
fn a_section_that_starts_after_the_last_item_or_holds_none_is_dropped() {
    let view = ok(&sectioned(
        vec![texts(&["Empty", "Full", "After"])],
        vec![Value::Ints(vec![0, 0, 2])],
        &["a", "b"],
    ));
    assert_eq!(runs(&view.value), [(Some("Full"), 0..2)]);
    assert_eq!(
        kinds(&view),
        [DiagnosticKind::EmptySection, DiagnosticKind::EmptySection]
    );
}

#[test]
fn a_section_with_a_blank_title_is_dropped_and_its_items_join_the_run_before() {
    let view = ok(&sectioned(
        vec![texts(&["Today", " ", "Older"])],
        vec![Value::Ints(vec![0, 1, 2])],
        &["a", "b", "c"],
    ));
    assert_eq!(
        runs(&view.value),
        [(Some("Today"), 0..2), (Some("Older"), 2..3)]
    );
    assert_eq!(kinds(&view), [DiagnosticKind::MissingProperty]);
}

#[test]
fn a_section_title_is_one_cleaned_line() {
    let long = "x".repeat(300);
    let view = ok(&sectioned(
        vec![texts(&["\u{202e}Today", &long])],
        vec![Value::Ints(vec![0, 1])],
        &["a", "b"],
    ));
    let runs = runs(&view.value);
    assert_eq!(runs[0].0, Some("Today"));
    assert_eq!(runs[1].0.expect("titled").chars().count(), 256);
    assert_eq!(kinds(&view), [DiagnosticKind::TextCut]);
}

#[test]
fn a_section_node_among_the_items_is_refused() {
    let wire = tree(vec![
        node("ts.collection", None, vec![t("label", "L")], vec![1, 2]),
        node("ts.section", None, vec![t("title", "S")], vec![]),
        node("ts.item", Some("a"), vec![t("title", "A")], vec![]),
    ]);
    assert_eq!(refusal(&wire), RefusalKind::MisplacedKind);
}

#[test]
fn the_matcher_never_matches_an_inert_slot_and_keeps_the_indices() {
    let view = ok(&wire(
        ui::list("Fruit")
            .filter_matcher()
            .item(ui::item("a", "Apple"))
            .item(ui::item("a", "Apricot"))
            .item(ui::item("b", "Banana apple")),
    ))
    .value;
    let filtered = view
        .collection()
        .expect("kept")
        .filter_by("ap")
        .expect("a matcher list");
    let indices: Vec<usize> = filtered.sections[0]
        .items
        .iter()
        .map(|item| item.index)
        .collect();
    assert_eq!(indices, [0, 2], "the inert duplicate at 1 never matches");
}

#[test]
fn the_matcher_filters_a_collection_whatever_its_icon_type() {
    let view = ok(&wire(
        ui::list("Fruit")
            .filter_matcher()
            .item(ui::item("a", "Apple"))
            .item(ui::item("b", "Banana")),
    ))
    .value
    .map_icons(&mut |_| Some("host icon"));
    let filtered = view
        .collection()
        .expect("kept")
        .filter_by("ban")
        .expect("a matcher list");
    assert_eq!(filtered.sections[0].items[0].index, 1);
}

#[test]
fn accessories_decode_and_the_fourth_is_dropped() {
    let row = ui::item("p", "Parcel")
        .accessory(Accessory::text("3 kg"))
        .accessory(Accessory::time(1_700_000_000))
        .accessory(Accessory::badge("Late", ui::Tone::Warning))
        .accessory(Accessory::icon(Icon::Emoji("📦".into())));
    let view = ok(&wire(ui::list("Parcels").item(row)));
    let item = &view.value.collection().expect("kept").items()[0]
        .item()
        .expect("an item");
    assert_eq!(
        item.accessories(),
        [
            ValidAccessory::Text("3 kg".into()),
            ValidAccessory::Time {
                unix_seconds: 1_700_000_000
            },
            ValidAccessory::Badge {
                label: "Late".into(),
                tone: ui::Tone::Warning
            },
        ]
    );
    assert_eq!(kinds(&view), [DiagnosticKind::ChildrenCut]);
}

#[test]
fn an_accessory_of_another_kind_is_dropped() {
    let wire = tree(vec![
        node("ts.collection", None, vec![t("label", "L")], vec![1]),
        node(
            "ts.item",
            Some("a"),
            vec![
                t("title", "A"),
                Prop::new("accessories", Value::Nodes(vec![2, 3])),
            ],
            vec![],
        ),
        node("ts.progress", None, vec![t("label", "p")], vec![]),
        node("ts.badge", None, vec![t("label", "ok")], vec![]),
    ]);
    let view = ok(&wire);
    let item = &view.value.collection().expect("kept").items()[0]
        .item()
        .expect("an item");
    assert_eq!(item.accessories().len(), 1);
    assert_eq!(kinds(&view), [DiagnosticKind::MisplacedKind]);
}

#[test]
fn highlights_on_a_matcher_list_are_dropped() {
    let row = ui::item("a", "Apple").title_highlights(vec![0, 1]);
    let view = ok(&wire(ui::list("Fruit").filter_matcher().item(row)));
    let item = &view.value.collection().expect("kept").items()[0]
        .item()
        .expect("an item");
    assert!(item.title_highlights().is_empty());
    assert_eq!(kinds(&view), [DiagnosticKind::HighlightsDropped]);

    let row = ui::item("a", "Apple").title_highlights(vec![0, 1]);
    let view = ok(&wire(ui::list("Fruit").item(row)));
    assert_eq!(
        view.value.collection().expect("kept").items()[0]
            .item()
            .expect("an item")
            .title_highlights(),
        [0, 1]
    );
}

#[test]
fn destructive_flags_reach_the_view_items_inline_and_empty_state() {
    let view = ok(&wire(
        ui::vstack()
            .child(
                ui::inline("result", "4", ui::text("4")).delete(Action::new("clear").destructive()),
            )
            .child(
                ui::list("History")
                    .item(ui::item("a", "A").delete(Action::new("remove").destructive()))
                    .empty(ui::empty("Nothing")),
            ),
    ));
    assert!(view.diagnostics.is_empty(), "{:?}", view.diagnostics);
    let inline = view.value.inline().expect("an inline");
    assert!(inline.actions().delete.as_ref().expect("set").destructive);
    let item = &view.value.collection().expect("kept").items()[0]
        .item()
        .expect("an item");
    assert!(item.actions().delete.as_ref().expect("set").destructive);
}

#[test]
fn the_empty_state_of_a_list_carries_its_action() {
    let view = ok(&wire(
        ui::list("History").empty(
            ui::empty("Nothing yet")
                .action("Open help", "help")
                .description("Copy a result"),
        ),
    ))
    .value;
    let empty = view.collection().expect("kept").empty().expect("set");
    assert_eq!(empty.title(), "Nothing yet");
    assert_eq!(empty.description(), Some("Copy a result"));
    let action = empty.action().expect("an action");
    assert_eq!(action.label.as_deref(), Some("Open help"));
    assert_eq!(action.command, "help");
}

// --- paths and fingerprints ---------------------------------------------------

#[test]
fn an_item_path_is_the_collection_path_plus_its_key() {
    let view = ok(&wire(
        ui::vstack().child(inline()).child(
            ui::list("History")
                .key("history")
                .item(item("a/b"))
                .item(item("c")),
        ),
    ))
    .value;
    let collection = view.collection().expect("kept");
    assert_eq!(collection.path(), "/history");
    let paths: Vec<&str> = collection
        .items()
        .iter()
        .map(|slot| slot.item().expect("an item").path())
        .collect();
    assert_eq!(paths, ["/history/a%2Fb", "/history/c"]);
    assert_eq!(view.inline().expect("an inline").path(), "/result");
    assert_eq!(
        collection.empty_path(),
        "/history/#empty",
        "a key cannot spell it, as a `#` in a key is escaped"
    );
}

fn first_item(node: ui::Item<Msg>) -> model::ValidItem<Icon> {
    ok(&wire(ui::list("L").item(node)))
        .value
        .collection()
        .expect("kept")
        .items()[0]
        .item()
        .expect("an item")
        .clone()
}

#[test]
fn an_item_fingerprint_changes_with_what_the_user_reads_or_runs() {
    let base = || {
        ui::item("a", "Title")
            .subtitle("Sub")
            .accessory(Accessory::text("3 kg"))
            .primary("Copy", "copy")
    };
    let print = first_item(base()).fingerprint();
    assert_eq!(first_item(base()).fingerprint(), print);
    assert_eq!(
        first_item(base().title_highlights(vec![0])).fingerprint(),
        print,
        "highlights are not text"
    );
    let changed = [
        ui::item("a", "Other")
            .subtitle("Sub")
            .accessory(Accessory::text("3 kg"))
            .primary("Copy", "copy"),
        ui::item("a", "Title")
            .subtitle("Other")
            .accessory(Accessory::text("3 kg"))
            .primary("Copy", "copy"),
        ui::item("a", "Title")
            .subtitle("Sub")
            .accessory(Accessory::text("4 kg"))
            .primary("Copy", "copy"),
        ui::item("a", "Title")
            .subtitle("Sub")
            .accessory(Accessory::text("3 kg"))
            .primary("Paste", "copy"),
        ui::item("a", "Title")
            .subtitle("Sub")
            .accessory(Accessory::text("3 kg"))
            .primary("Copy", "paste"),
        base().delete(Action::new("remove")),
        base().delete(Action::new("remove").destructive()),
    ];
    let without_destructive = first_item(base().delete(Action::new("remove"))).fingerprint();
    for (position, item) in changed.into_iter().enumerate() {
        let other = first_item(item).fingerprint();
        assert_ne!(other, print, "change {position}");
        if position == 6 {
            assert_ne!(other, without_destructive, "the flag counts");
        }
    }
}

#[test]
fn an_inline_fingerprint_changes_with_its_title_content_and_actions() {
    let print_of = |inline: ui::Inline<Msg>| {
        ok(&wire(inline))
            .value
            .inline()
            .expect("an inline")
            .fingerprint()
    };
    let base = || ui::inline("r", "4", ui::content::value("4", "2+2")).primary("Copy", "copy");
    let print = print_of(base());
    assert_eq!(print_of(base()), print);
    assert_ne!(
        print_of(ui::inline("r", "5", ui::content::value("4", "2+2")).primary("Copy", "copy")),
        print
    );
    assert_ne!(
        print_of(ui::inline("r", "4", ui::content::value("4", "2+3")).primary("Copy", "copy")),
        print
    );
    assert_ne!(
        print_of(ui::inline("r", "4", ui::content::value("4", "2+2")).primary("Copy", "paste")),
        print
    );
}

#[test]
fn the_matcher_filters_a_valid_collection() {
    let view = ok(&wire(
        ui::list("Fruit")
            .filter_matcher()
            .item(ui::item("a", "Apple"))
            .item(ui::item("b", "Banana")),
    ))
    .value;
    let collection = view.collection().expect("kept");
    let filtered = collection.filter_by("ban").expect("a matcher list");
    assert_eq!(filtered.sections[0].items[0].index, 1);

    let view = ok(&wire(list())).value;
    assert!(view.collection().expect("kept").filter_by("x").is_none());
}

#[test]
fn map_icons_and_highlights_reach_every_part_of_a_view() {
    let view = ok(&wire(
        ui::vstack()
            .child(ui::icon(Icon::Emoji("x".into())))
            .child(ui::inline("r", "4", ui::icon(Icon::Emoji("y".into()))))
            .child(
                ui::list("L")
                    .item(
                        ui::item("a", "Apple")
                            .icon(Icon::Emoji("z".into()))
                            .accessory(Accessory::icon(Icon::Emoji("w".into())))
                            .title_highlights(vec![0]),
                    )
                    .empty(ui::empty("Nothing").icon(Icon::Emoji("v".into()))),
            ),
    ))
    .value;
    let mut seen = Vec::new();
    let mapped = view.map_icons(&mut |icon| {
        seen.push(icon);
        Some(1_u8)
    });
    assert_eq!(seen.len(), 5, "{seen:?}");
    let item = &mapped.collection().expect("kept").items()[0]
        .item()
        .expect("an item");
    assert_eq!(item.icon(), Some(&1));
    assert_eq!(
        item.accessories(),
        [ValidAccessory::Icon {
            icon: Some(1),
            label: None
        }]
    );

    let doubled = mapped
        .map_highlights(&mut |_, offsets| offsets.into_iter().map(|offset| offset + 10).collect());
    assert_eq!(
        doubled.collection().expect("kept").items()[0]
            .item()
            .expect("an item")
            .title_highlights(),
        [10]
    );
}

#[test]
fn slots_of_view_stops_keep_their_order() {
    let item = first_item(
        ui::item("a", "A")
            .open_settings(Action::new("s"))
            .primary("Go", "go"),
    );
    let slots: Vec<Slot> = item.actions().iter().map(|(slot, _)| slot).collect();
    assert_eq!(slots, [Slot::Primary, Slot::OpenSettings]);
}

#[test]
fn an_empty_state_fingerprint_changes_with_its_text_and_action() {
    let print_of = |list: ui::Collection<'static, Msg>| {
        ok(&wire(list))
            .value
            .collection()
            .expect("kept")
            .empty()
            .expect("set")
            .fingerprint()
    };
    let base = || ui::list("L").empty(ui::empty("Nothing").action("Help", "help"));
    let print = print_of(base());
    assert_eq!(print_of(base()), print);
    assert_ne!(print_of(ui::list("L").empty(ui::empty("Nothing"))), print);
    assert_ne!(
        print_of(ui::list("L").empty(ui::empty("Other").action("Help", "help"))),
        print
    );
}

#[test]
fn a_view_nested_too_deep_names_the_path_where_it_goes_too_deep() {
    let mut nodes: Vec<WireNode> = (0..25u32)
        .map(|level| WireNode {
            kind: "ts.stack".into(),
            key: None,
            props: Vec::new(),
            children: if level < 24 { vec![level + 1] } else { vec![] },
        })
        .collect();
    nodes[24].children = Vec::new();
    let detail = view_of(&WireTree {
        nodes,
        props: Vec::new(),
    })
    .expect_err("25 levels are over the cap")
    .detail;
    assert_eq!(
        detail,
        format!(
            "/{}: the content nests to depth 25, counting each fallback as a level, \
             the limit is 24",
            ["#0"; 23].join("/")
        )
    );
}
