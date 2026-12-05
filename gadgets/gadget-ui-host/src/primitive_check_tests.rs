// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::{Value, json};
use torchsnap_ui_kit::Primitive;

use super::*;

fn check(tree: Value) -> Result<Primitive<String>, Refusal> {
    Primitive::from_wire(&TreeJson::from_json(tree.to_string()), "view", &Caps::HOST)
}

/// The kind and the detail of the refusal of `tree`.
fn refused(tree: Value) -> (RefusalKind, String) {
    let refusal = check(tree).expect_err("the tree is refused");
    (refusal.kind, refusal.detail)
}

fn entry(key: &str) -> Value {
    json!({ "actionable": { "key": key, "label": key, "child": { "text": { "text": key } } } })
}

#[test]
fn a_clean_tree_passes_unchanged() {
    let tree = json!({ "div": { "key": "root", "children": [
        { "tabgroup": { "key": "rows", "child": { "div": { "children": [entry("a"), entry("b")] } } } },
        { "text": { "text": "Hello\n\tthere" } }
    ] } });
    let node = check(tree.clone()).expect("a clean tree is accepted");
    assert_eq!(serde_json::to_value(&node).expect("the tree writes"), tree);
}

#[test]
fn an_unknown_field_refuses_the_tree_with_its_path() {
    let (kind, detail) = refused(json!({ "div": { "children": [{ "text": { "txt": "a" } }] } }));
    assert_eq!(kind, RefusalKind::Decode);
    assert!(detail.contains("view.div.children[0].text"), "{detail}");
}

#[test]
fn a_value_outside_its_bounds_is_refused_with_the_node_and_the_field() {
    let (kind, detail) = refused(json!({ "div": { "key": "root", "children": [
        { "div": { "sizing": { "size": { "width": { "fraction": 3.0 } } } } }
    ] } }));
    assert_eq!(kind, RefusalKind::BadValue);
    assert!(
        detail.starts_with("/root/#0: sizing.size.width:"),
        "{detail}"
    );
}

#[test]
fn nested_tabgroups_and_nested_actionables_are_refused() {
    let inner = json!({ "tabgroup": { "key": "inner", "child": entry("a") } });
    let tabgroups = json!({ "tabgroup": { "key": "outer", "child": { "div": { "children": [inner, entry("b")] } } } });
    assert_eq!(refused(tabgroups).0, RefusalKind::MisplacedKind);
    let actionables =
        json!({ "actionable": { "key": "outer", "label": "Outer", "child": entry("inner") } });
    let (kind, detail) = refused(actionables);
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(
        detail.contains("an actionable inside an actionable"),
        "{detail}"
    );
}

#[test]
fn a_tabgroup_without_an_actionable_is_refused() {
    let (kind, detail) =
        refused(json!({ "tabgroup": { "key": "empty", "child": { "text": { "text": "none" } } } }));
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(detail.contains("holds no actionable"), "{detail}");
}

#[test]
fn a_spin_turns_only_an_icon() {
    let icon = json!({ "icon": { "icon": { "hero-icon": "arrow-path" } } });
    check(json!({ "animate": { "animation": "spin", "child": icon } })).expect("a spinning icon");
    let text = json!({ "text": { "text": "busy" } });
    assert_eq!(
        refused(json!({ "animate": { "animation": "spin", "child": text } })).0,
        RefusalKind::MisplacedKind
    );
}

#[test]
fn a_view_has_one_overlay_and_one_div_scrolled_from_the_field() {
    let overlay = |label: &str| json!({ "overlay": { "label": label, "child": { "text": { "text": label } } } });
    let scrolled = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "scroll" }, "scroll_from_field": true } });
    let two_overlays = json!({ "div": { "children": [overlay("one"), overlay("two")] } });
    assert_eq!(refused(two_overlays).0, RefusalKind::MisplacedKind);
    let two_scrolled =
        json!({ "div": { "key": "root", "children": [scrolled("first"), scrolled("second")] } });
    let (kind, detail) = refused(two_scrolled);
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(detail.starts_with("/root/second"), "{detail}");
}

#[test]
fn a_key_that_is_unusable_or_taken_is_refused() {
    assert_eq!(refused(entry(" ")).0, RefusalKind::MissingKey);
    assert_eq!(
        refused(json!({ "div": { "key": "a\u{7}b" } })).0,
        RefusalKind::MissingKey
    );
    let (kind, detail) =
        refused(json!({ "div": { "key": "root", "children": [entry("a"), entry("a")] } }));
    assert_eq!(kind, RefusalKind::DuplicateKey);
    assert!(detail.starts_with("/root/a:"), "{detail}");
}

#[test]
fn text_with_control_characters_or_past_its_length_fails_the_decode_with_its_path() {
    let (kind, detail) = refused(json!({ "text": { "text": "a\u{0}b" } }));
    assert_eq!(kind, RefusalKind::Decode);
    assert!(
        detail.contains("view.text.text") && detail.contains("control"),
        "{detail}"
    );
    let long_label = "x".repeat(Caps::HOST.line_graphemes + 1);
    let (kind, detail) = refused(
        json!({ "actionable": { "key": "a", "label": long_label, "child": { "text": { "text": "a" } } } }),
    );
    assert_eq!(kind, RefusalKind::Decode);
    assert!(
        detail.contains("view.actionable.label") && detail.contains("a line is at most"),
        "{detail}"
    );
}

#[test]
fn a_tree_deeper_than_the_cap_is_refused() {
    let mut tree = json!({ "text": { "text": "deep" } });
    for _ in 0..=Caps::HOST.depth {
        tree = json!({ "div": { "children": [tree] } });
    }
    assert_eq!(refused(tree).0, RefusalKind::TooDeep);
}

#[test]
fn an_image_past_the_cap_is_refused() {
    // Rows of 16 images, so no container holds more children than its cap.
    let image = json!({ "image": { "source": { "asset": "a.png" }, "alt": "decorative" } });
    let row = json!({ "div": { "children": vec![image; 16] } });
    let fits = json!({ "div": { "children": vec![row.clone(); MAX_IMAGES / 16] } });
    check(fits).expect("256 images fit");
    let one_more = json!({ "div": { "children": vec![row; MAX_IMAGES / 16 + 1] } });
    assert_eq!(refused(one_more).0, RefusalKind::TooManyImages);
}

// =========================================================
// The shared components
// =========================================================

mod components {
    use torchsnap_ui_kit::components::*;
    use torchsnap_ui_kit::primitives::{Alt, ImageProps, ImageSource};
    use torchsnap_ui_kit::text::{Block, Line};
    use torchsnap_ui_kit::tokens::{Axis, Scale};
    use torchsnap_ui_kit::{Actions, Icon, Primitive};

    use super::*;

    fn line(text: &str) -> Line {
        Line::new(text).expect("a test's line fits")
    }

    fn passes(name: &str, tree: Primitive<String>) {
        let wire = serde_json::to_string(&tree).expect("a component's tree writes");
        if let Err(refusal) =
            Primitive::<String>::from_wire(&TreeJson::from_json(wire), "view", &Caps::HOST)
        {
            panic!("{name} is refused: {refusal:?}");
        }
    }

    fn entry(key: &str) -> Primitive<String> {
        list_entry(ListEntry {
            icon: Some(Icon::HeroIcon("clipboard".into())),
            subtitle: Some(line("Copied from the terminal")),
            accessories: vec![
                Accessory::Text(line("2 KB")),
                Accessory::Badge {
                    label: line("Pinned"),
                    scale: Scale::Accent,
                },
            ],
            actions: Actions::new().primary("Paste", format!("paste:{key}")),
            ..ListEntry::new(key, line("cargo test"))
        })
    }

    fn sample_facts() -> Vec<Fact> {
        vec![Fact {
            label: line("Size"),
            value: FactValue::Text(line("2 KB")),
        }]
    }

    #[test]
    fn the_host_check_accepts_every_shared_component() {
        let text = |text: &str| {
            Primitive::from(torchsnap_ui_kit::primitives::TextProps {
                text: Block::new(text).expect("a test's block fits"),
                ..Default::default()
            })
        };
        passes("list entry", entry("one"));
        passes("badge", badge(&line("Beta"), Scale::Warning));
        passes("card", card(text("2 + 2 = 4")));
        passes(
            "group",
            group(Some(&line("Recent")), vec![entry("a"), entry("b")]),
        );
        passes("divider", divider(Axis::Vertical));
        passes("spacer", spacer());
        passes("facts as rows", facts(sample_facts(), FactsLayout::Rows));
        passes("facts as cells", facts(sample_facts(), FactsLayout::Cells));
        passes("status line", status_line(&line("3 items")));
        passes(
            "button",
            button(Button::new(
                "save",
                line("Save"),
                Actions::new().primary("Save", "save".to_owned()),
            )),
        );
        passes(
            "empty state",
            empty_state(EmptyState {
                key: "empty".into(),
                icon: Some(Icon::HeroIcon("inbox".into())),
                title: line("No clips yet"),
                description: Some(line("Copy something to see it here.")),
                actions: Actions::new().primary("Open settings", "settings".to_owned()),
            }),
        );
        passes(
            "dialog",
            dialog(Dialog {
                title: line("Delete this clip?"),
                body: Some(text("It cannot be undone.")),
                buttons: vec![
                    Button::new("cancel", line("Cancel"), Actions::new()),
                    Button {
                        kind: ButtonKind::Destructive,
                        ..Button::new(
                            "delete",
                            line("Delete"),
                            Actions::new().primary("Delete", "delete".to_owned()),
                        )
                    },
                ],
                dismiss: Some("cancel".to_owned()),
            }),
        );
        let image = ImageProps {
            source: ImageSource::Asset("preview.png".into()),
            alt: Alt::Decorative,
            fit: Default::default(),
        };
        passes(
            "split with detail",
            split(
                entry("one"),
                Detail {
                    key: "detail-one".into(),
                    content: vec![text("The whole clip"), detail_image(image)],
                    facts: sample_facts(),
                },
                Share::default(),
            ),
        );
        let source = Block::new("fn main() {}\n").expect("a test's block fits");
        passes("code", code("source", line("Source"), &source, false));
        passes(
            "wrapped code",
            code("source", line("Source"), &source, true),
        );
        passes("progress", progress(Some(&line("Copying")), Some(0.5)));
        passes("indeterminate progress", progress(None, None));
        passes("spinner", spinner());
        passes("placeholder entry", placeholder_entry(EntrySize::Single));
        passes("placeholder cell", placeholder_cell());
        passes("placeholder block", placeholder_block());
        passes("placeholder detail", placeholder_detail());
    }
}
