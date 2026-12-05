// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `vocabulary.json` says where each kind may stand and how many of them a
//! tree may hold. The validator holds those rules as literals in its arms,
//! so this test reads them off the validator: for every kind and every
//! entry point it builds the tree that puts the kind there and compares the
//! outcome with the file.

use crate::model;
use serde_json::{Value as Json, json};

use crate::model::{Caps, DiagnosticKind};
use crate::vocabulary::KINDS;
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Prop, Value};

fn prop(name: &str, value: Value) -> Prop {
    Prop::new(name, value)
}

/// The value that makes a required property of `ty` valid.
fn filler(def: &crate::vocabulary::PropDef) -> Value {
    use crate::vocabulary::PropType;
    match def.ty {
        PropType::Text => Value::Text(def.values.first().copied().unwrap_or("x").to_owned()),
        PropType::Int => Value::Int(1),
        PropType::Float => Value::Float(0.5),
        PropType::Flag => Value::Flag(true),
        PropType::Nodes => Value::Nodes(Vec::new()),
        PropType::Texts => Value::Texts(vec!["x".to_owned()]),
        PropType::Ints => Value::Ints(Vec::new()),
        PropType::Floats => Value::Floats(Vec::new()),
    }
}

/// A node of `kind` with every required property, the key `key` when given
/// and no children yet.
fn bare(kind: &str, key: Option<&str>) -> WireNode {
    let def = crate::vocabulary::find(kind).expect("a kind of the table");
    let mut props: Vec<Prop> = def
        .props
        .iter()
        .filter(|prop| prop.required)
        .map(|prop| Prop::new(prop.name, filler(prop)))
        .collect();
    if kind == "ts.image" {
        props.push(prop("alt", Value::Text("x".into())));
    }
    WireNode {
        kind: kind.to_owned(),
        key: key.map(str::to_owned),
        props,
        children: Vec::new(),
    }
}

/// A node to build: its kind, key and children.
#[derive(Clone)]
struct Spec {
    kind: &'static str,
    key: Option<&'static str>,
    kids: Vec<Spec>,
}

fn spec(kind: &'static str, key: Option<&'static str>, kids: Vec<Spec>) -> Spec {
    Spec { kind, key, kids }
}

fn leaf() -> Spec {
    spec("ts.text", None, vec![])
}

/// Writes `spec` and its children into `nodes`, parent first, and returns
/// the index of the parent.
fn emit(nodes: &mut Vec<WireNode>, spec: &Spec) -> u32 {
    let index = nodes.len();
    nodes.push(bare(spec.kind, spec.key));
    let kids: Vec<u32> = spec.kids.iter().map(|kid| emit(nodes, kid)).collect();
    nodes[index].children = kids;
    u32::try_from(index).expect("a small tree")
}

fn wire(root: &Spec) -> WireTree {
    let mut nodes = Vec::new();
    emit(&mut nodes, root);
    WireTree {
        nodes,
        props: Vec::new(),
    }
}

/// What a kind needs below it to be a whole node, and the children it reads.
fn natural(kind: &'static str) -> Vec<Spec> {
    match kind {
        "ts.scroll" | "ts.group" | "ts.inline" | "ts.detail" => vec![leaf()],
        "ts.split" => vec![leaf(), leaf()],
        "ts.collection" | "ts.results" => vec![spec("ts.item", Some("i"), vec![])],
        _ => vec![],
    }
}

/// The key a kind needs when it is probed, if it can have one.
fn key_of(kind: &str) -> Option<&'static str> {
    match kind {
        "ts.inline" => Some("k"),
        "ts.item" => Some("i"),
        "ts.collection" => Some("c"),
        "ts.scroll" => Some("s"),
        _ => None,
    }
}

/// The keys the copies of one kind get: each its own, so a second copy is
/// never dropped for taking the first one's.
const COPY_KEYS: [&str; PROBE_CAP] = ["k0", "k1", "k2", "k3", "k4", "k5", "k6", "k7"];

/// How many copies of a kind and how many children of a container the
/// probes try. A limit that is not below this reads as "no limit" in the
/// table, so the cap stays above the largest limit the validator has
/// (`MAX_ACCESSORIES` and the child counts of the containers) with room
/// for a new rule.
const PROBE_CAP: usize = 8;

/// `count` copies of `kind` below `context`'s root, each with `kids` as its
/// children and its own key when the kind takes one. A kind that only
/// stands inside another one (a detail in a split, an item in a
/// collection) gets that one around it. A kind that is the root of its
/// tree has a second copy beside the root, which nothing refers to.
fn tree_in(
    context: &str,
    kind: &'static str,
    key: Option<&'static str>,
    kids: Vec<Spec>,
    count: usize,
) -> WireTree {
    let copy = |index: usize| spec(kind, key.map(|_| COPY_KEYS[index]), kids.clone());
    let copies: Vec<Spec> = (0..count).map(copy).collect();
    // Display content is its own root alone; several copies stand in a
    // stack, as nodes of a tree do.
    let is_root = match (context, kind) {
        ("content", _) => count == 1,
        ("inline", "ts.inline") | ("results", "ts.results") => true,
        _ => false,
    };
    if is_root {
        let mut wire = wire(&copy(0));
        for index in 1..count {
            emit(&mut wire.nodes, &copy(index));
        }
        return wire;
    }
    let root = match (context, kind) {
        ("content", _) => spec("ts.stack", None, copies),
        ("view", "ts.detail") => spec(
            "ts.split",
            None,
            std::iter::once(spec("ts.collection", Some("c"), natural("ts.collection")))
                .chain(copies)
                .collect(),
        ),
        ("view", "ts.item") => spec("ts.collection", Some("c"), copies),
        ("view", _) => spec("ts.stack", None, copies),
        // An inline holds one content node: copies stand in a stack in it.
        ("inline", _) => spec(
            "ts.inline",
            Some("root"),
            vec![spec("ts.stack", None, copies)],
        ),
        ("results", _) => spec("ts.results", None, copies),
        _ => panic!("no entry point for {context}"),
    };
    wire(&root)
}

/// What validating a tree came to for the kind probed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The kind stands where it was put.
    Placed,
    /// The tree is refused.
    Refused,
    /// The tree is accepted and the kind, or a copy of it, is dropped.
    Repaired,
}

fn outcome(
    context: &str,
    kind: &'static str,
    key: Option<&'static str>,
    kids: Vec<Spec>,
    count: usize,
) -> Outcome {
    let wire = tree_in(context, kind, key, kids, count);
    match context {
        "content" => judge(&model::validate_content(&wire, &Caps::HOST)),
        "view" => judge(&model::validate_view(&wire, &Caps::HOST)),
        "inline" => judge(&model::validate_inline(&wire, &Caps::HOST)),
        "results" => judge(&model::validate_results(&wire, &Caps::HOST)),
        other => panic!("no entry point for {other}"),
    }
}

/// Whether a tree of this kind alone is a valid answer to a `stats` item.
fn stats_accepts(kind: &'static str) -> bool {
    let wire = wire(&spec(kind, key_of(kind), natural(kind)));
    model::validate_stats(&wire, &Caps::HOST).is_ok()
}

fn accepted(
    context: &str,
    kind: &'static str,
    key: Option<&'static str>,
    kids: Vec<Spec>,
    count: usize,
) -> bool {
    outcome(context, kind, key, kids, count) == Outcome::Placed
}

/// Whether a validation placed what was put in the tree. A diagnostic that
/// drops a node, a key or a section means it did not.
fn judge<T>(outcome: &Result<model::Checked<T>, model::Refusal>) -> Outcome {
    match outcome {
        Err(_) => Outcome::Refused,
        Ok(checked) => {
            let dropped = checked.diagnostics.iter().any(|diagnostic| {
                matches!(
                    diagnostic.kind,
                    DiagnosticKind::UnknownKind
                        | DiagnosticKind::UnusableKind
                        | DiagnosticKind::MisplacedKind
                        | DiagnosticKind::MissingProperty
                        | DiagnosticKind::KeyRejected
                        | DiagnosticKind::DuplicateKey
                        | DiagnosticKind::EmptyGroup
                        | DiagnosticKind::EmptySection
                        | DiagnosticKind::ChildrenCut
                )
            });
            if dropped {
                Outcome::Repaired
            } else {
                Outcome::Placed
            }
        }
    }
}

const CONTEXTS: [&str; 4] = ["content", "view", "inline", "results"];

/// The kinds that read their children: the rest ignore any they are given.
const CONTAINERS: [&str; 8] = [
    "ts.stack",
    "ts.group",
    "ts.scroll",
    "ts.inline",
    "ts.split",
    "ts.detail",
    "ts.collection",
    "ts.results",
];

/// `count` children for `kind`: items for the kinds that hold items, text
/// leaves for the others.
fn kids(kind: &str, count: usize) -> Vec<Spec> {
    const KEYS: [&str; PROBE_CAP] = ["i0", "i1", "i2", "i3", "i4", "i5", "i6", "i7"];
    (0..count)
        .map(|index| match kind {
            "ts.collection" | "ts.results" => spec("ts.item", Some(KEYS[index]), vec![]),
            _ => leaf(),
        })
        .collect()
}

/// The name a violation is recorded under: `refuse` when some way of
/// breaking the rule refuses the tree, `repair` when every way is mended,
/// `null` when the rule cannot be broken.
fn name_of(outcomes: &[Outcome]) -> Json {
    if outcomes.contains(&Outcome::Refused) {
        json!("refuse")
    } else if outcomes.contains(&Outcome::Repaired) {
        json!("repair")
    } else {
        Json::Null
    }
}

/// What the validator does with `kind`, read in every context that takes
/// it. A limit holds for the kind when it holds in each of them, so the
/// strictest reading of each column counts.
fn observed(kind: &'static str) -> Json {
    let key = key_of(kind);
    let contexts: Vec<&str> = CONTEXTS
        .into_iter()
        .filter(|context| accepted(context, kind, key, natural(kind), 1))
        .collect();
    let outside: Vec<Outcome> = CONTEXTS
        .into_iter()
        .filter(|context| !contexts.contains(context))
        .map(|context| outcome(context, kind, key, natural(kind), 1))
        .collect();

    // A stats answer is one root and nothing beside it, so it only says
    // whether the kind may be that root. It takes no part in the limits
    // below, which read trees that hold more than one node.
    let mut listed = contexts.clone();
    if stats_accepts(kind) {
        listed.push("stats");
    }

    let mut needs_key = false;
    let mut key_outcomes = Vec::new();
    let mut max_per_tree: Option<usize> = None;
    let mut max_outcomes = Vec::new();
    let mut min_children = 0;
    let mut max_children: Option<usize> = None;
    let mut children_outcomes = Vec::new();
    for context in &contexts {
        if key.is_some() {
            let without = outcome(context, kind, None, natural(kind), 1);
            if without != Outcome::Placed {
                needs_key = true;
                key_outcomes.push(without);
            }
        }
        // How many copies fit: up to `PROBE_CAP` are tried.
        let fit = (1..=PROBE_CAP)
            .take_while(|count| accepted(context, kind, key, natural(kind), *count))
            .last()
            .unwrap_or(0);
        if fit < PROBE_CAP {
            max_per_tree = Some(max_per_tree.map_or(fit, |known| known.min(fit)));
            max_outcomes.push(outcome(context, kind, key, natural(kind), fit + 1));
        }
        if CONTAINERS.contains(&kind) {
            let taken: Vec<usize> = (0..=PROBE_CAP)
                .filter(|count| accepted(context, kind, key, kids(kind, *count), 1))
                .collect();
            let (low, high) = (taken[0], *taken.last().expect("some count fits"));
            min_children = min_children.max(low);
            if high < PROBE_CAP {
                max_children = Some(max_children.map_or(high, |known| known.min(high)));
                children_outcomes.push(outcome(context, kind, key, kids(kind, high + 1), 1));
            }
            if low > 0 {
                children_outcomes.push(outcome(context, kind, key, kids(kind, low - 1), 1));
            }
        }
    }
    let max_children = if CONTAINERS.contains(&kind) {
        max_children.map_or(Json::Null, |max| json!(max))
    } else {
        json!(0)
    };
    json!({
        "contexts": listed,
        "max-per-tree": max_per_tree.map_or(Json::Null, |max| json!(max)),
        "needs-key": needs_key,
        "children": { "min": min_children, "max": max_children },
        "outcomes": {
            "contexts": name_of(&outside),
            "max-per-tree": name_of(&max_outcomes),
            "needs-key": name_of(&key_outcomes),
            "children": name_of(&children_outcomes),
        },
    })
}

fn file() -> Json {
    serde_json::from_str(include_str!("../vocabulary.json")).expect("vocabulary.json is JSON")
}

#[test]
fn the_placement_table_matches_the_validator() {
    let file = file();
    let mut wrong = Vec::new();
    for def in KINDS {
        let listed = file["kinds"]
            .as_array()
            .expect("kinds")
            .iter()
            .find(|kind| kind["kind"] == def.kind)
            .unwrap_or_else(|| panic!("the file lists {}", def.kind));
        let found = observed(def.kind);
        if listed["placement"] != found {
            wrong.push(format!(
                "{}: the file says {}, the validator does {found}",
                def.kind, listed["placement"]
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Prints the table the validator gives, for writing `vocabulary.json`:
/// `PRINT_PLACEMENT=1 cargo test print_the_observed_placement -- --nocapture`.
#[test]
fn print_the_observed_placement() {
    if std::env::var_os("PRINT_PLACEMENT").is_none() {
        return;
    }
    let mut table = serde_json::Map::new();
    for def in KINDS {
        table.insert(def.kind.to_owned(), observed(def.kind));
    }
    println!(
        "PLACEMENT {}",
        serde_json::to_string(&table).expect("the table is JSON")
    );
}

fn contexts_of<'a>(file: &'a Json, kind: &str) -> Vec<&'a str> {
    file["kinds"]
        .as_array()
        .expect("kinds")
        .iter()
        .find(|entry| entry["kind"] == kind)
        .unwrap_or_else(|| panic!("the file lists {kind}"))["placement"]["contexts"]
        .as_array()
        .unwrap_or_else(|| panic!("{kind} has no contexts"))
        .iter()
        .map(|context| context.as_str().expect("a context"))
        .collect()
}

/// The constants the validator keeps beside its arms say the same about
/// the contexts as the table does.
#[test]
fn the_contexts_agree_with_the_constants_of_the_vocabulary() {
    use crate::validate::{CELL_KINDS, VIEW_PLACED_KINDS};
    use crate::vocabulary::{LATER_KINDS, NOT_INLINE_KINDS, PLACEMENT_KINDS};
    let file = file();
    for def in KINDS {
        let name = def.kind;
        let contexts = contexts_of(&file, name);
        let in_content = contexts.contains(&"content");
        // Display content stands in a tree of any kind; the placement kinds
        // never decode as content nodes.
        if PLACEMENT_KINDS.contains(&name) && !matches!(name, "ts.empty" | "ts.status") {
            assert!(!in_content, "{name} is a placement kind, not content");
        }
        if NOT_INLINE_KINDS.contains(&name) || LATER_KINDS.contains(&name) {
            assert!(!in_content, "{name} cannot be inline content");
        }
        if VIEW_PLACED_KINDS.contains(&name) {
            assert!(!in_content, "{name} is placed by the view pass only");
        }
        if CELL_KINDS.contains(&name) {
            assert!(
                in_content && contexts.contains(&"view"),
                "{name} is display content a cell may hold"
            );
        }
        if !PLACEMENT_KINDS.contains(&name) && !LATER_KINDS.contains(&name) {
            assert!(in_content, "{name} is display content");
        }
    }
}

/// A row shows `MAX_ACCESSORIES` accessories and drops the rest with a
/// diagnostic, so the number is part of what a kind accepts.
#[test]
fn an_item_keeps_at_most_max_accessories_accessories() {
    use crate::validate::MAX_ACCESSORIES;
    // Accessories draw only in a view's list.
    let accessories = |count: usize| {
        let mut nodes = vec![bare("ts.collection", Some("c")), bare("ts.item", Some("i"))];
        nodes[0].children = vec![1];
        let mut ids = Vec::new();
        for _ in 0..count {
            nodes.push(bare("ts.badge", None));
            ids.push(u32::try_from(nodes.len() - 1).expect("small"));
        }
        nodes[1].props.push(prop("accessories", Value::Nodes(ids)));
        WireTree {
            nodes,
            props: Vec::new(),
        }
    };
    let kept =
        model::validate_view(&accessories(MAX_ACCESSORIES), &Caps::HOST).expect("a valid view");
    assert_eq!(kept.diagnostics, []);
    let cut =
        model::validate_view(&accessories(MAX_ACCESSORIES + 1), &Caps::HOST).expect("a valid view");
    assert!(
        cut.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.kind == DiagnosticKind::ChildrenCut),
        "{:?}",
        cut.diagnostics
    );
}

/// A second copy of a kind with a limit per tree shows up: a key of its own
/// is no excuse, and a group nothing stands in is dropped, not kept empty.
#[test]
fn a_second_copy_with_its_own_key_is_counted_and_an_empty_group_does_not_count() {
    assert!(accepted(
        "view",
        "ts.scroll",
        Some("s"),
        natural("ts.scroll"),
        2
    ));
    assert!(!accepted("view", "ts.group", None, Vec::new(), 1));
    assert!(accepted("view", "ts.group", None, natural("ts.group"), 1));
}

/// Only the facts node stands alone as the answer to a `stats` item, so it
/// is the only kind whose contexts name `stats`.
#[test]
fn only_a_facts_node_is_a_stats_answer() {
    let file = file();
    for def in KINDS {
        let listed = contexts_of(&file, def.kind).contains(&"stats");
        assert_eq!(listed, def.kind == "ts.facts", "{}", def.kind);
        assert_eq!(stats_accepts(def.kind), listed, "{}", def.kind);
    }
}
