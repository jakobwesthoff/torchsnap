// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the validator for a view's tree: where the inline, the
//! collection and the status line may stand, what refuses the tree and
//! what is repaired.

use crate::ui::{
    self, Accessory, Caps, Checked, DiagnosticKind, RefusalKind, ValidAccessory, ValidKind,
    ValidView,
};
use crate::wire::{WireNode, WireTree};
use crate::{Action, Icon, Prop, Slot, Value};

type Msg = &'static str;

fn wire(node: impl Into<ui::Node<Msg>>) -> WireTree {
    node.into()
        .encode_with(|message| Ok(message.to_string()))
        .expect("every message encodes")
}

fn view_of(wire: &WireTree) -> Result<Checked<ValidView<Icon>>, ui::Refusal> {
    ui::validate_view(wire, &Caps::HOST)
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
        root: 0,
        nodes,
        props: Vec::new(),
    }
}

fn item(key: &str) -> ui::Item<Msg> {
    ui::item(key, key.to_uppercase()).primary("Copy", "copy")
}

fn list() -> ui::Collection<Msg> {
    ui::list("History").item(item("a")).item(item("b"))
}

fn inline() -> ui::Inline<Msg> {
    ui::inline("result", "4", ui::content::value("4", "2+2")).primary("Copy", "copy")
}

fn item_keys(view: &ValidView<Icon>) -> Vec<&str> {
    view.collection()
        .expect("a collection")
        .items()
        .iter()
        .map(|item| item.key())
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
                .items(&["h1", "h2"], |key| key, |key| item(key))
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
    assert_eq!(collection.filter(), ui::Filter::Matcher);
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

    let texts = |nodes: &[ui::ValidNode<Icon>]| -> Vec<String> {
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
    let content: ui::Content = ui::vstack().child(ui::status("x")).into();
    let wire_status = wire(ui::inline::<Msg>("i", "t", content));
    assert_eq!(refusal(&wire_status), RefusalKind::MisplacedKind);

    let collection_inside = tree(vec![
        node("ts.inline", Some("i"), vec![t("title", "t")], vec![1]),
        node("ts.collection", None, vec![t("label", "l")], vec![]),
    ]);
    assert_eq!(refusal(&collection_inside), RefusalKind::MisplacedKind);
}

#[test]
fn kinds_of_a_later_step_are_refused_with_that_reason() {
    for kind in [
        "ts.split",
        "ts.detail",
        "ts.image",
        "ts.markdown",
        "ts.code",
    ] {
        let wire = tree(vec![
            node("ts.stack", None, vec![], vec![1]),
            node(kind, None, vec![], vec![]),
        ]);
        assert_eq!(refusal(&wire), RefusalKind::LaterStep, "{kind}");
    }
    let grid = tree(vec![node(
        "ts.collection",
        None,
        vec![t("label", "Emoji"), t("layout", "grid")],
        vec![],
    )]);
    assert_eq!(refusal(&grid), RefusalKind::LaterStep);
}

#[test]
fn rows_outside_a_collection_are_refused() {
    for kind in ["ts.item", "ts.section", "ts.results"] {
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
    let blank_action = ui::list("History")
        .empty(ui::empty("Nothing"))
        .empty_action(" ", "help");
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
    }
}

#[test]
fn an_item_or_section_of_a_newer_level_follows_the_same_rule() {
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
    assert_eq!(item_keys(&dropped.value), ["b"]);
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

    let newer_section = node(
        "ts.section",
        None,
        vec![t("title", "S"), Prop::new("requires-ui", Value::Int(2))],
        vec![],
    );
    let checked = ok(&collection(newer_section, vec![]));
    assert_eq!(
        checked.value.collection().expect("kept").sections().len(),
        1
    );
    assert_eq!(kinds(&checked), [DiagnosticKind::UnusableKind]);
}

// --- repairs ---------------------------------------------------------------

#[test]
fn more_than_512_items_are_cut() {
    let keys: Vec<String> = (0..513).map(|n| format!("k{n}")).collect();
    let view = ok(&wire(ui::list("Many").items(
        &keys,
        |key| key,
        |key| ui::item(key.as_str(), "T"),
    )));
    assert_eq!(view.value.collection().expect("kept").items().len(), 512);
    assert_eq!(kinds(&view), [DiagnosticKind::ChildrenCut]);
}

#[test]
fn a_duplicate_item_key_drops_the_later_item() {
    let view = ok(&wire(
        ui::list("History")
            .item(ui::item("a", "First"))
            .item(ui::item("a", "Second"))
            .item(ui::item("b", "Third")),
    ));
    let items = view.value.collection().expect("kept").items();
    assert_eq!(items[0].title(), "First");
    assert_eq!(items.len(), 2);
    assert_eq!(kinds(&view), [DiagnosticKind::DuplicateKey]);
}

#[test]
fn an_item_with_the_inline_key_is_dropped() {
    let view =
        ok(&wire(ui::vstack().child(inline()).child(
            ui::list("History").item(item("result")).item(item("b")),
        )));
    assert_eq!(item_keys(&view.value), ["b"]);
    assert_eq!(kinds(&view), [DiagnosticKind::DuplicateKey]);
}

#[test]
fn an_item_without_a_title_is_dropped() {
    let view = ok(&wire(
        ui::list("History").item(ui::item("a", " ")).item(item("b")),
    ));
    assert_eq!(item_keys(&view.value), ["b"]);
    assert_eq!(kinds(&view), [DiagnosticKind::MissingProperty]);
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
            .section("On the way", &["p1", "p2"], |key| key, |key| item(key))
            .section("Delayed", &[] as &[&str], |key| key, |key| item(key))
            .section("Delivered", &["p3"], |key| key, |key| item(key)),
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

#[test]
fn accessories_decode_and_the_fourth_is_dropped() {
    let row = ui::item("p", "Parcel")
        .accessory(Accessory::text("3 kg"))
        .accessory(Accessory::time(1_700_000_000))
        .accessory(Accessory::badge("Late", ui::Tone::Warning))
        .accessory(Accessory::icon(Icon::Emoji("📦".into())));
    let view = ok(&wire(ui::list("Parcels").item(row)));
    let item = &view.value.collection().expect("kept").items()[0];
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
    let item = &view.value.collection().expect("kept").items()[0];
    assert_eq!(item.accessories().len(), 1);
    assert_eq!(kinds(&view), [DiagnosticKind::MisplacedKind]);
}

#[test]
fn highlights_on_a_matcher_list_are_dropped() {
    let row = ui::item("a", "Apple").title_highlights(vec![0, 1]);
    let view = ok(&wire(ui::list("Fruit").filter_matcher().item(row)));
    let item = &view.value.collection().expect("kept").items()[0];
    assert!(item.title_highlights().is_empty());
    assert_eq!(kinds(&view), [DiagnosticKind::HighlightsDropped]);

    let row = ui::item("a", "Apple").title_highlights(vec![0, 1]);
    let view = ok(&wire(ui::list("Fruit").item(row)));
    assert_eq!(
        view.value.collection().expect("kept").items()[0].title_highlights(),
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
    let item = &view.value.collection().expect("kept").items()[0];
    assert!(item.actions().delete.as_ref().expect("set").destructive);
}

#[test]
fn the_empty_state_of_a_list_carries_its_action() {
    let view = ok(&wire(
        ui::list("History")
            .empty(ui::empty("Nothing yet").description("Copy a result"))
            .empty_action("Open help", "help"),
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
    let paths: Vec<&str> = collection.items().iter().map(|item| item.path()).collect();
    assert_eq!(paths, ["/history/a%2Fb", "/history/c"]);
    assert_eq!(view.inline().expect("an inline").path(), "/result");
    assert_eq!(
        collection.empty_path(),
        "/history/#empty",
        "a key cannot spell it, as a `#` in a key is escaped"
    );
}

fn first_item(node: ui::Item<Msg>) -> ui::ValidItem<Icon> {
    ok(&wire(ui::list("L").item(node)))
        .value
        .collection()
        .expect("kept")
        .items()[0]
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
    let item = &mapped.collection().expect("kept").items()[0];
    assert_eq!(item.icon(), Some(&1));
    assert_eq!(item.accessories(), [ValidAccessory::Icon(Some(1))]);

    let doubled = mapped
        .map_highlights(&mut |_, offsets| offsets.into_iter().map(|offset| offset + 10).collect());
    assert_eq!(
        doubled.collection().expect("kept").items()[0].title_highlights(),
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
    let print_of = |list: ui::Collection<Msg>| {
        ok(&wire(list))
            .value
            .collection()
            .expect("kept")
            .empty()
            .expect("set")
            .fingerprint()
    };
    let base = || {
        ui::list("L")
            .empty(ui::empty("Nothing"))
            .empty_action("Help", "help")
    };
    let print = print_of(base());
    assert_eq!(print_of(base()), print);
    assert_ne!(print_of(ui::list("L").empty(ui::empty("Nothing"))), print);
    assert_ne!(
        print_of(
            ui::list("L")
                .empty(ui::empty("Other"))
                .empty_action("Help", "help")
        ),
        print
    );
}
