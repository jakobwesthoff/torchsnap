// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::{Value, json};
use torchsnap_ui_kit::Primitive;

use super::*;

fn check(tree: Value) -> Result<Primitive<String>, Refusal> {
    Primitive::from_wire(
        &TreeJson::from_json(tree.to_string()),
        Root::View,
        &Caps::HOST,
    )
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
fn a_pressed_look_stands_only_inside_an_actionable() {
    let face = json!({ "div": { "key": "face", "look": { "pressed": { "fill": "active" } } } });
    let (kind, detail) = refused(json!({ "div": { "key": "root", "children": [face.clone()] } }));
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(
        detail.starts_with("/root/face: ") && detail.contains("pressed"),
        "{detail}"
    );
    let button = json!({ "actionable": { "key": "ok", "label": "OK", "child": face } });
    check(button).expect("a pressed look inside an actionable is accepted");
    let hover = json!({ "div": { "key": "face", "look": { "hover": { "fill": "hover" } } } });
    check(hover).expect("a hover look stands anywhere");
}

#[test]
fn a_tabgroup_without_an_actionable_is_refused() {
    let (kind, detail) =
        refused(json!({ "tabgroup": { "key": "empty", "child": { "text": { "text": "none" } } } }));
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(detail.contains("holds no actionable"), "{detail}");
}

#[test]
fn a_tabgroups_initial_names_one_of_its_members() {
    let group = |initial: &str, extra: Value| {
        json!({ "tabgroup": { "key": "buttons", "initial": initial, "child": { "div": {
            "children": [entry("cancel"), entry("confirm"), extra]
        } } } })
    };
    let spacer = json!({ "text": { "text": "" } });
    check(group("confirm", spacer.clone())).expect("confirm is a member");

    let (kind, detail) = refused(group("delete", spacer));
    assert_eq!(kind, RefusalKind::BadValue);
    assert!(
        detail.contains("initial: \"delete\" names no member"),
        "{detail}"
    );

    // A list is a stop of its own: the group refuses it before its rows
    // could be taken for members.
    let rows = json!({ "virtual_list": {
        "key": "rows", "label": "Rows", "row_height": 24.0, "total": 1,
        "rows": [entry("row")], "placeholder": { "text": { "text": "" } }
    } });
    assert_eq!(refused(group("row", rows)).0, RefusalKind::MisplacedKind);
}

// =========================================================
// Tab stops: the cases the kit's walk and the renderer share
// =========================================================

/// The cases of the kit's `stops_cases.json`: the check accepts each tree
/// the file gives stops for, and refuses the others with the kind and at
/// the node the file names, as the renderer's tests read the same file.
#[test]
fn every_shared_stop_case_is_accepted_or_refused_as_its_file_says() {
    let file: Value = serde_json::from_str(include_str!("../../ui-kit/src/stops_cases.json"))
        .expect("the stop cases are JSON");
    let mut wrong = Vec::new();
    for case in file["cases"].as_array().expect("a list of cases") {
        let name = case["name"].as_str().expect("a named case");
        let checked = check(case["tree"].clone());
        match (case.get("refused"), checked) {
            (None, Ok(_)) => {}
            (None, Err(refusal)) => wrong.push(format!("{name}: refused: {refusal}")),
            (Some(_), Ok(_)) => wrong.push(format!("{name}: accepted")),
            (Some(refused), Err(refusal)) => {
                let kind = match refused["kind"].as_str() {
                    Some("misplaced_kind") => RefusalKind::MisplacedKind,
                    Some("bad_value") => RefusalKind::BadValue,
                    Some("duplicate_key") => RefusalKind::DuplicateKey,
                    other => panic!("{name}: an unknown kind {other:?}"),
                };
                let at = format!("{}: ", refused["path"].as_str().expect("a path"));
                if refusal.kind != kind || !refusal.detail.starts_with(&at) {
                    wrong.push(format!("{name}: {:?} {}", refusal.kind, refusal.detail));
                }
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn a_list_of_lines_to_read_is_never_marked_active() {
    let list = |reading: bool| {
        json!({ "virtual_list": {
            "key": "code", "label": "Code", "row_height": 20.0, "reading": reading, "active": true,
            "total": 1, "rows": [{ "text": { "text": "fn main() {}" } }], "placeholder": { "text": { "text": "" } }
        } })
    };
    check(list(false)).expect("a list to choose from may be active");
    let (kind, detail) = refused(list(true));
    assert_eq!(kind, RefusalKind::BadValue);
    assert!(detail.starts_with("/code: active:"), "{detail}");
}

/// An icon's emoji is one clean grapheme cluster and its Heroicons name a
/// short `[a-z0-9-]` string; a well-formed name the host does not know
/// keeps the fallback glyph.
#[test]
fn an_icon_value_the_host_cannot_draw_is_a_bad_value() {
    let icon = |value: Value| json!({ "div": { "key": "root", "children": [{ "icon": { "icon": value } }] } });
    for (value, field) in [
        (json!({ "emoji": "🙂🙂" }), "icon.emoji"),
        (json!({ "emoji": "🙂\u{202e}" }), "icon.emoji"),
        (json!({ "emoji": " " }), "icon.emoji"),
        (json!({ "hero": "Bolt" }), "icon.hero"),
        (json!({ "hero": "../bolt" }), "icon.hero"),
    ] {
        let (kind, detail) = refused(icon(value.clone()));
        assert_eq!(kind, RefusalKind::BadValue, "{value}");
        assert!(
            detail.starts_with(&format!("/root/#0: {field}: ")),
            "{value}: {detail}"
        );
    }
    check(icon(json!({ "hero": "no-such-icon" }))).expect("an unknown name draws the fallback");
    check(icon(json!({ "emoji": "\u{1f469}\u{200d}\u{1f4bb}" })))
        .expect("a joined emoji is one cluster");
}

#[test]
fn highlights_out_of_order_are_a_bad_value() {
    let text = json!({ "text": { "text": "cargo test", "highlights": [3, 1] } });
    let (kind, detail) = refused(text);
    assert_eq!(kind, RefusalKind::BadValue);
    assert!(detail.starts_with("/#0: highlights: "), "{detail}");
}

#[test]
fn a_spin_turns_only_an_icon() {
    let icon = json!({ "icon": { "icon": { "hero": "arrow-path" } } });
    check(json!({ "animate": { "animation": "spin", "child": icon } })).expect("a spinning icon");
    let text = json!({ "text": { "text": "busy" } });
    assert_eq!(
        refused(json!({ "animate": { "animation": "spin", "child": text } })).0,
        RefusalKind::MisplacedKind
    );
}

#[test]
fn a_spin_around_an_icon_that_cannot_turn_is_refused() {
    for source in [
        json!({ "emoji": "x" }),
        json!({ "asset": "icons/busy.svg" }),
        json!({ "favicon": "reference" }),
        json!({ "app": "org.gnome.Nautilus.desktop" }),
        json!({ "data": "data:image/png;base64,AA==" }),
    ] {
        let icon = json!({ "icon": { "icon": source } });
        let (kind, detail) =
            refused(json!({ "animate": { "animation": "spin", "child": icon.clone() } }));
        assert_eq!(kind, RefusalKind::MisplacedKind, "{icon}");
        assert!(
            detail.ends_with("a spin turns only an icon with a `hero` source"),
            "{detail}"
        );
        check(json!({ "animate": { "animation": "pulse", "child": icon } }))
            .expect("the other animations take every icon");
    }
}

#[test]
fn a_view_has_one_overlay_and_one_div_scrolled_by_the_search_field_per_layer() {
    let overlay = |label: &str| json!({ "overlay": { "label": label, "child": { "text": { "text": label } } } });
    let scrolled = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "scroll" }, "scrolled_by_search_field": true } });
    let two_overlays = json!({ "div": { "children": [overlay("one"), overlay("two")] } });
    assert_eq!(refused(two_overlays).0, RefusalKind::MisplacedKind);
    let two_scrolled =
        json!({ "div": { "key": "root", "children": [scrolled("first"), scrolled("second")] } });
    let (kind, detail) = refused(two_scrolled);
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(detail.starts_with("/root/second"), "{detail}");
}

#[test]
fn a_view_may_hold_several_scroll_areas_and_one_marked_div_per_layer() {
    let area = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "scroll" } } });
    let marked = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "scroll" }, "scrolled_by_search_field": true } });
    let overlay = |child: Value| json!({ "overlay": { "label": "Dialog", "child": child } });
    check(json!({ "div": { "key": "root", "children": [area("first"), area("second")] } }))
        .expect("two unmarked scrolling divs");
    check(json!({ "div": { "key": "root", "children": [marked("detail"), area("second")] } }))
        .expect("one marked div beside an unmarked one");
    check(json!({ "div": { "key": "root", "children": [marked("detail"), overlay(marked("inner"))] } }))
        .expect("a marked div in the base layer and one in the overlay");
    let (kind, detail) = refused(json!({ "div": { "key": "root", "children": [
        overlay(json!({ "div": { "key": "dialog", "children": [marked("one"), marked("two")] } }))
    ] } }));
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(detail.contains("per layer"), "{detail}");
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
    let long_label = "x".repeat(torchsnap_ui_kit::text::MAX_LINE_GRAPHEMES + 1);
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
    use torchsnap_ui_kit::primitives::{Alt, DivProps, ImageProps, ImageSource, Sizing};
    use torchsnap_ui_kit::text::{Block, Line};
    use torchsnap_ui_kit::tokens::{Family, Scale};
    use torchsnap_ui_kit::{Actions, Dimensions, Edges, Icon, Primitive, Size};

    use super::*;

    fn line(text: &str) -> Line {
        Line::new(text).expect("a test's line fits")
    }

    fn passes(name: &str, tree: Primitive<String>) {
        let wire = serde_json::to_string(&tree).expect("a component's tree writes");
        if let Err(refusal) =
            Primitive::<String>::from_wire(&TreeJson::from_json(wire), Root::View, &Caps::HOST)
        {
            panic!("{name} is refused: {refusal:?}");
        }
    }

    fn entry(key: &str) -> Primitive<String> {
        list_entry(ListEntry {
            icon: Some(Icon::Hero("clipboard".into())),
            subtitle: Some(Subtitle::Text(line("Copied from the terminal"))),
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
        passes("badge", badge(line("Beta"), Scale::Warning));
        passes("card", card(text("2 + 2 = 4")));
        passes(
            "group",
            group(Some(line("Recent")), vec![entry("a"), entry("b")]),
        );
        passes("horizontal divider", horizontal_divider());
        passes("vertical divider", vertical_divider());
        passes("spacer", spacer());
        passes("facts as rows", facts(Facts::new(sample_facts())));
        passes(
            "facts as cells",
            facts(Facts {
                layout: FactsLayout::Cells,
                ..Facts::new(sample_facts())
            }),
        );
        passes("status line", status_line(line("3 items")));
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
                icon: Some(Icon::Hero("inbox".into())),
                description: Some(line("Copy something to see it here.")),
                actions: Some((
                    "empty".into(),
                    Actions::new().primary("Open settings", "settings".to_owned()),
                )),
                ..EmptyState::new(line("No clips yet"))
            }),
        );
        passes(
            "dialog",
            dialog(Dialog {
                key: "delete-clip".into(),
                tone: Scale::Danger,
                icon: Some(Icon::Hero("trash".into())),
                title: line("Delete this clip?"),
                message: Some(Block::sanitized("It cannot be undone.")),
                confirm: DialogAction {
                    label: line("Delete"),
                    message: "delete".to_owned(),
                },
                cancel: Some(DialogAction {
                    label: line("Cancel"),
                    message: "keep".to_owned(),
                }),
            }),
        );
        let image = ImageProps {
            source: ImageSource::Asset("preview.png".into()),
            alt: Alt::Decorative,
            fit: Default::default(),
        };
        // A detail as a gadget lays it out: its content in a scroll area
        // above its facts, with an image the content's width at 4:3.
        let image_box = Primitive::from(DivProps {
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Fraction(1.0),
                    height: Size::Auto,
                },
                aspect: Some(4.0 / 3.0),
                ..Sizing::default()
            },
            children: vec![Primitive::from(image)],
            ..DivProps::default()
        });
        let content = column(Column {
            gap: 12.0,
            padding: Edges::all(16.0),
            ..Column::new(vec![text("The whole clip"), image_box])
        });
        let detail = column(Column::new(vec![
            scroll_area("detail-one", vec![content]),
            horizontal_divider(),
            facts(Facts {
                layout: FactsLayout::Cells,
                ..Facts::new(sample_facts())
            }),
        ]));
        passes(
            "list with detail",
            list_with_detail(ListWithDetail::new(
                List::new("history", line("History"), vec![entry("one"), entry("two")]),
                Some(detail),
            )),
        );
        passes(
            "list with detail placeholder",
            list_with_detail(ListWithDetail {
                share: Share::Half,
                ..ListWithDetail::new(
                    List::new("history", line("History"), vec![entry("one")]),
                    None,
                )
            }),
        );
        let source = Block::new("fn main() {}\n").expect("a test's block fits");
        passes("code", code(Code::new("source", source.clone())));
        passes(
            "wrapped code",
            code(Code {
                wrap: true,
                ..Code::new("source", source)
            }),
        );
        passes(
            "long text",
            long_text(LongText::new(
                "log",
                Block::new("one\ntwo\n").expect("fits"),
            )),
        );
        passes(
            "monospaced long text",
            long_text(LongText {
                family: Family::Mono,
                ..LongText::new("log", Block::new("one\ntwo\n").expect("fits"))
            }),
        );
        passes("progress", progress(Some(line("Copying")), Some(0.5)));
        passes("indeterminate progress", progress(None, None));
        passes("spinner", spinner());
        passes("placeholder entry", placeholder_entry(EntrySize::Single));
        passes("placeholder cell", placeholder_cell());
        passes("placeholder block", placeholder_block());
        passes("placeholder detail", placeholder_detail());
    }
}

// =========================================================
// Paths, actions, images and collections
// =========================================================

fn check_as(tree: Value, root: Root) -> Result<Primitive<String>, Refusal> {
    Primitive::from_wire(&TreeJson::from_json(tree.to_string()), root, &Caps::HOST)
}

fn list(key: &str, offset: u32, rows: Vec<Value>) -> Value {
    json!({ "virtual_list": {
        "key": key, "row_height": 20.0, "total": 1000, "offset": offset,
        "rows": rows, "placeholder": { "text": { "text": "" } }
    } })
}

#[test]
fn an_unkeyed_root_is_named_by_its_position() {
    let (_, detail) = refused(json!({ "div": { "children": [
        { "div": { "sizing": { "size": { "width": { "fraction": 3.0 } } } } }
    ] } }));
    assert!(detail.starts_with("/#0/#0: "), "{detail}");
}

#[test]
fn a_row_of_an_excerpt_is_named_by_its_index_in_the_whole_list() {
    let bad_row = json!({ "div": { "sizing": { "size": { "width": { "fraction": 3.0 } } } } });
    let (_, detail) = refused(list(
        "lines",
        40,
        vec![json!({ "text": { "text": "a" } }), bad_row],
    ));
    assert!(detail.starts_with("/lines/#41: "), "{detail}");
}

#[test]
fn an_action_over_the_payload_cap_is_refused() {
    let tree = json!({ "actionable": {
        "key": "a", "label": "A",
        "actions": { "primary": { "command": "x".repeat(4 * 1024 + 1) } },
        "child": { "text": { "text": "a" } }
    } });
    assert_eq!(refused(tree).0, RefusalKind::ActionTooLarge);
}

#[test]
fn an_action_label_with_a_control_character_is_refused() {
    let tree = json!({ "actionable": {
        "key": "a", "label": "A",
        "actions": { "primary": { "label": "Open\u{7}", "command": "open" } },
        "child": { "text": { "text": "a" } }
    } });
    assert_eq!(refused(tree).0, RefusalKind::BadValue);
}

#[test]
fn an_image_key_that_names_nothing_is_refused() {
    let tree = json!({ "image": { "source": { "key": "  " }, "alt": "decorative" } });
    assert_eq!(refused(tree).0, RefusalKind::BadValue);
}

#[test]
fn two_lists_under_one_key_path_are_refused() {
    let tree = json!({ "div": { "children": [
        { "div": { "children": [list("rows", 0, Vec::new())] } },
        { "div": { "children": [list("rows", 0, Vec::new())] } }
    ] } });
    let (kind, detail) = refused(tree);
    assert_eq!(kind, RefusalKind::DuplicateKey);
    assert!(detail.contains("key path \"rows\""), "{detail}");
}

/// The kit dialog's buttons are the tabgroup at `<dialog key>/buttons`; a
/// view's group under a `div` keyed like the dialog, below unkeyed
/// parents, has the same key path and would share its selection and focus.
#[test]
fn a_view_group_at_the_key_path_of_a_dialog_s_buttons_is_refused() {
    use torchsnap_ui_kit::components::{Dialog, DialogAction, dialog};
    use torchsnap_ui_kit::text::Line;
    let ask: Primitive<String> = dialog(Dialog {
        key: "ask".into(),
        tone: torchsnap_ui_kit::tokens::Scale::Danger,
        icon: None,
        title: Line::new("Delete this clip?").expect("a fit title"),
        message: None,
        confirm: DialogAction {
            label: Line::new("Delete").expect("a fit label"),
            message: "delete".to_owned(),
        },
        cancel: None,
    });
    let ask = serde_json::to_value(&ask).expect("the dialog writes");
    let group = json!({ "div": { "key": "ask", "children": [
        { "tabgroup": { "key": "buttons", "child": entry("yes") } }
    ] } });
    let tree = json!({ "div": { "children": [{ "div": { "children": [group] } }, ask] } });
    let (kind, detail) = refused(tree);
    assert_eq!(kind, RefusalKind::DuplicateKey);
    assert!(
        detail.starts_with("/#0/#1/ask/buttons: ") && detail.contains("key path \"ask/buttons\""),
        "{detail}"
    );
}

/// Two cards may each hold a lone button keyed `open`: its focus goes by
/// its path.
#[test]
fn lone_actionables_under_one_key_path_are_accepted() {
    let card = json!({ "div": { "children": [entry("open")] } });
    check(json!({ "div": { "children": [card.clone(), card] } }))
        .expect("lone actionables may share a key path");
}

#[test]
fn a_placeholder_holds_no_actionable() {
    let tree = json!({ "virtual_list": {
        "key": "rows", "row_height": 20.0, "total": 10, "rows": [],
        "placeholder": entry("a")
    } });
    assert_eq!(refused(tree).0, RefusalKind::MisplacedKind);
}

/// A list of `total` rows of 16 points, with a section of 16 points
/// starting at row 0 when `section`.
fn tall_list(total: u64, section: bool) -> Value {
    let mut list = json!({ "virtual_list": {
        "key": "rows", "row_height": 16.0, "total": total,
        "placeholder": { "text": { "text": "" } }
    } });
    if section {
        list["virtual_list"]["section_height"] = json!(16.0);
        list["virtual_list"]["sections"] = json!([{ "title": "All", "first": 0 }]);
    }
    list
}

#[test]
fn a_list_taller_than_the_scroll_offset_reaches_is_refused() {
    // 2^24 points are 1 048 576 rows of 16 points.
    assert!(check(tall_list(1_048_576, false)).is_ok());
    let (kind, detail) = refused(tall_list(1_048_577, false));
    assert_eq!(kind, RefusalKind::ListTooLong);
    assert!(detail.starts_with("/rows: "), "{detail}");
    assert!(detail.contains("16777216"), "names the limit: {detail}");
    assert_eq!(
        refused(tall_list(u64::from(u32::MAX), false)).0,
        RefusalKind::ListTooLong
    );
}

#[test]
fn a_lists_section_titles_count_towards_its_height() {
    assert!(check(tall_list(1_048_575, true)).is_ok());
    assert_eq!(
        refused(tall_list(1_048_576, true)).0,
        RefusalKind::ListTooLong
    );
}

/// The cut leaves a list's sections alone, so the host's cap is the only
/// one: a list with a section more than it takes is refused at the list.
#[test]
fn a_list_with_more_sections_than_allowed_is_refused_with_its_path() {
    let with_sections = |count: usize| {
        let mut list = tall_list(10_000, true);
        list["virtual_list"]["sections"] = (0..count)
            .map(|first| json!({ "title": "Section", "first": first }))
            .collect();
        list
    };
    let cap = Caps::HOST.sections();
    check(with_sections(cap)).expect("the cap itself is allowed");
    let (kind, detail) = refused(with_sections(cap + 1));
    assert_eq!(kind, RefusalKind::ListTooLong);
    assert!(
        detail.starts_with(&format!("/rows: {} sections, the limit is {cap}", cap + 1)),
        "{detail}"
    );
}

/// A grid of `total` cells at least 16 points wide, four times as wide as
/// high.
fn tall_grid(total: u64) -> Value {
    json!({ "virtual_grid": {
        "key": "cells", "min_cell_width": 16.0, "aspect": 4.0, "total": total,
        "placeholder": { "text": { "text": "" } }
    } })
}

#[test]
fn a_grid_is_as_tall_as_its_cells_at_their_largest_in_one_column() {
    // A cell is narrower than twice the minimum width in any pane, so
    // each is at most 2 * 16 / 4 = 8 points high: 2^24 points hold
    // 2 097 152 of them.
    assert!(check(tall_grid(2_097_152)).is_ok());
    assert_eq!(refused(tall_grid(2_097_153)).0, RefusalKind::ListTooLong);
    assert_eq!(
        refused(tall_grid(u64::from(u32::MAX))).0,
        RefusalKind::ListTooLong
    );
}

// =========================================================
// Display-only roots
// =========================================================

#[test]
fn stats_hold_no_actionable_list_or_scrolling_div() {
    let scrolling = json!({ "div": { "key": "pane", "overflow": { "y": "auto" } } });
    for tree in [entry("a"), list("rows", 0, Vec::new()), scrolling] {
        let refusal = check_as(tree, Root::Stats).expect_err("display only");
        assert_eq!(
            refusal.kind,
            RefusalKind::MisplacedKind,
            "{}",
            refusal.detail
        );
    }
}

#[test]
fn facts_pass_as_stats() {
    use torchsnap_ui_kit::components::{Fact, FactValue, Facts, STATS_TEXT_SIZE, facts};
    let tree: Primitive<String> = facts(Facts {
        size: STATS_TEXT_SIZE,
        ..Facts::new(vec![Fact {
            label: torchsnap_ui_kit::text::Line::new("Entries").expect("fits"),
            value: FactValue::Text(torchsnap_ui_kit::text::Line::new("42").expect("fits")),
        }])
    });
    let wire = serde_json::to_value(&tree).expect("writes");
    check_as(wire, Root::Stats).expect("facts are display only");
}

#[test]
fn a_view_does_not_read_as_an_inline_root() {
    let refusal = check_as(json!({ "text": { "text": "a" } }), Root::Inline)
        .expect_err("an inline view reads as an inline tree");
    assert_eq!(refusal.kind, RefusalKind::WrongRoot);
}

// =========================================================
// The inline root
// =========================================================

fn inline(tree: Value) -> Result<InlineTree<String>, Refusal> {
    InlineTree::from_wire(
        &TreeJson::from_json(tree.to_string()),
        Root::Inline,
        &Caps::HOST,
    )
}

#[test]
fn an_inline_tree_with_a_key_a_title_and_display_content_passes() {
    let tree = json!({ "key": "sum", "title": "2 + 2 = 4", "score": 900,
        "actions": { "copy": { "command": "copy:4" } },
        "content": { "text": { "text": "4" } } });
    let read = inline(tree).expect("a clean inline tree passes");
    assert_eq!(read.score, 900);
}

#[test]
fn an_inline_tree_holds_no_pressed_look() {
    // Its content holds no actionable, so nothing in it is pressed.
    let tree = json!({ "key": "sum", "title": "2 + 2 = 4",
        "content": { "div": { "look": { "pressed": { "fill": "active" } } } } });
    let refusal = inline(tree).expect_err("a pressed look is refused");
    assert_eq!(refusal.kind, RefusalKind::MisplacedKind);
    assert!(refusal.detail.contains("pressed"), "{}", refusal.detail);
}

#[test]
fn an_inline_tree_is_refused_for_its_envelope() {
    let content = json!({ "text": { "text": "4" } });
    let cases = [
        (
            json!({ "key": " ", "title": "Sum", "content": content }),
            RefusalKind::MissingKey,
        ),
        (
            json!({ "key": "sum", "title": " ", "content": content }),
            RefusalKind::BlankTitle,
        ),
        (
            json!({ "key": "sum", "title": "Sum", "score": 1001, "content": content }),
            RefusalKind::BadValue,
        ),
        (
            json!({ "key": "sum", "title": "Sum", "content": content,
                "actions": { "copy": { "command": "x".repeat(4 * 1024 + 1) } } }),
            RefusalKind::ActionTooLarge,
        ),
    ];
    for (tree, kind) in cases {
        let refusal = inline(tree).expect_err("refused");
        assert_eq!(refusal.kind, kind, "{}", refusal.detail);
    }
}

#[test]
fn an_inline_view_s_content_is_display_only() {
    let tree = json!({ "key": "sum", "title": "Sum", "content": entry("a") });
    assert_eq!(
        inline(tree).expect_err("refused").kind,
        RefusalKind::MisplacedKind
    );
}

// =========================================================
// The pre-scan's bounds
// =========================================================

/// The objects and array elements of a JSON value, as the pre-scan of
/// `decode` counts them.
fn count(value: &Value) -> (usize, usize) {
    match value {
        Value::Object(map) => map.values().fold((1, 0), |(objects, elements), child| {
            let (o, e) = count(child);
            (objects + o, elements + e)
        }),
        Value::Array(items) => items
            .iter()
            .fold((0, items.len()), |(objects, elements), child| {
                let (o, e) = count(child);
                (objects + o, elements + e)
            }),
        _ => (0, 0),
    }
}

/// A `div` with every field set to a value that writes the most JSON: a
/// grid, padding on every side, every size, and a look with a border of
/// a step colour on every side in the base and every state.
fn fullest_div() -> Value {
    let points = |value: f64| json!({ "points": value });
    let style = json!({
        "fill": { "accent": 9 },
        "border": { "accent": 9 },
        "border_sides": { "top": true, "right": true, "bottom": true, "left": true },
        "border_width": 2.0,
        "radius": "md"
    });
    let div = json!({ "div": {
        "key": "k",
        "layout": {
            "display": { "grid": { "tracks": "columns", "count": 2, "min": "zero" } },
            "axis": "vertical", "align": "center", "justify": "end",
            "gap": points(4.0), "row_gap": points(2.0), "wrap": true,
            "padding": { "top": points(1.0), "right": points(1.0),
                "bottom": points(1.0), "left": points(1.0) }
        },
        "sizing": {
            "grow": 1.0, "shrink": 0.0, "basis": points(10.0),
            "size": { "width": points(1.0), "height": points(1.0) },
            "min": { "width": points(1.0), "height": points(1.0) },
            "max": { "width": points(2.0), "height": points(2.0) },
            "span": 2, "start": 1, "aspect": 1.5
        },
        "overflow": { "x": "hidden", "y": "hidden" },
        "look": { "base": style, "hover": style, "selected": style,
            "focused": style, "pressed": style, "disabled": style, "focus_ring": true }
    } });
    // Read back so a field the kit does not know fails here, not silently.
    let read: Primitive<String> = serde_json::from_value(div).expect("the fullest div reads");
    serde_json::to_value(read).expect("and writes")
}

/// The byte cap sits above the largest tree the data caps allow: its text
/// is at most `tree_text_bytes`, which JSON escaping makes at most six
/// times longer, and its structure at most the node cap of the node that
/// writes the most JSON and the list element cap of the longest list
/// element.
#[test]
fn the_byte_cap_is_above_what_the_data_caps_allow() {
    for caps in [&Caps::HOST, &Caps::ANSWER] {
        // A node: the fullest `div`, or a result row with an icon, every slot
        // and a destructive flag, each with a comma after it.
        let div = fullest_div().to_string().len() + 1;
        let slot = r#""primary":{"label":"","command":"","destructive":true},"#;
        let row =
            r#"{"item":{"key":"","title":"","icon":{"emoji":""},"actions":{}},"score":4294967295},"#
                .len() + 6 * slot.len();
        let nodes = caps.nodes * div.max(row);
        // A list element: a section with the largest index; a highlight
        // offset or a keyword writes less.
        let section = r#"{"title":"","first":4294967295},"#;
        let elements = caps.tree_list_elements * section.len();
        let structure = nodes + elements;
        assert!(
            caps.json_bytes >= 6 * caps.tree_text_bytes + structure,
            "{} bytes of JSON, {} bytes of text, {structure} bytes of structure",
            caps.json_bytes,
            caps.tree_text_bytes
        );
    }
}

#[test]
fn the_fullest_div_fits_the_pre_scan_s_bound_per_node() {
    let (objects, _) = count(&fullest_div());
    assert!(
        objects <= crate::decode::MAX_OBJECTS_PER_NODE,
        "the fullest div writes {objects} objects"
    );
}

#[test]
fn a_tree_of_the_most_nodes_of_the_fullest_div_passes_the_pre_scan() {
    // The node cap in groups of children a container may hold.
    let per_group = Caps::HOST.container_children;
    let groups = Caps::HOST.nodes / (per_group + 1);
    let children: Vec<Value> = (0..groups)
        .map(|group| {
            let mut div = fullest_div();
            div["div"]["key"] = json!(format!("g{group}"));
            div["div"]["children"] = Value::Array(
                (0..per_group)
                    .map(|n| {
                        let mut child = fullest_div();
                        child["div"]["key"] = json!(format!("c{n}"));
                        child
                    })
                    .collect(),
            );
            div
        })
        .collect();
    let mut root = fullest_div();
    root["div"]["children"] = Value::Array(children);
    let tree = TreeJson::from_json(root.to_string());
    let refusal = decode::<Primitive<String>>(&tree, "view", &Caps::HOST).err();
    assert!(
        !matches!(
            refusal.as_ref().map(|refusal| refusal.kind),
            Some(RefusalKind::TooManyNodes | RefusalKind::TooManyListElements)
        ),
        "{refusal:?}"
    );
}

/// A tree of exactly `count` nodes: a root `div` with groups of texts in
/// `div`s, each as full as a container may be.
fn tree_of(count: usize) -> Value {
    let per_group = Caps::HOST.container_children;
    let text = || json!({ "text": { "text": "x" } });
    let mut left = count - 1;
    let mut groups = Vec::new();
    while left > 0 {
        let texts = (left - 1).min(per_group);
        groups
            .push(json!({ "div": { "children": (0..texts).map(|_| text()).collect::<Vec<_>>() } }));
        left -= texts + 1;
    }
    json!({ "div": { "children": groups } })
}

#[test]
fn the_kit_counts_a_tree_s_nodes_as_the_check_does() {
    let at_cap = tree_of(Caps::HOST.nodes);
    let counted = check(at_cap.clone()).expect("a tree at the cap passes");
    assert_eq!(counted.node_count(), Caps::HOST.nodes);

    let over = tree_of(Caps::HOST.nodes + 1);
    let decoded: Primitive<String> = serde_json::from_value(over.clone()).expect("decodes");
    assert_eq!(decoded.node_count(), Caps::HOST.nodes + 1);
    assert_eq!(refused(over).0, RefusalKind::TooManyNodes);
}

// =========================================================
// The text of a tree
// =========================================================

/// The least `tree_text_bytes` that takes `tree` as `root`: the bytes of
/// text the check counts in it.
fn counted_text(tree: &Value, root: Root) -> usize {
    let wire = TreeJson::from_json(tree.to_string());
    (0..256)
        .find(|&limit| {
            let caps = Caps {
                tree_text_bytes: limit,
                ..Caps::HOST
            };
            let refused = match root {
                Root::Inline => InlineTree::<String>::from_wire(&wire, root, &caps).err(),
                _ => Primitive::<String>::from_wire(&wire, root, &caps).err(),
            };
            match refused {
                None => true,
                Some(refusal) if refusal.kind == RefusalKind::TooMuchText => false,
                Some(refusal) => panic!("refused for another reason: {refusal}"),
            }
        })
        .expect("the cases hold under 256 bytes of text")
}

/// Every string of a tree counts: keys, labels, texts, sources, alt texts,
/// image keys, icon values, section titles, action labels and commands,
/// an overlay's label and dismiss command.
#[test]
fn every_string_of_a_tree_counts_against_the_text_cap() {
    let tree = json!({ "div": { "key": "ab", "children": [
        { "text": { "text": "cde" } },
        { "markdown": { "source": "fg" } },
        { "icon": { "icon": { "emoji": "h" } } },
        { "image": { "source": { "key": "ij" }, "alt": { "text": "k" } } },
        { "actionable": {
            "key": "l", "label": "mn",
            "actions": { "primary": { "label": "o", "command": "pq" } },
            "child": { "text": { "text": "r" } }
        } },
        { "virtual_list": {
            "key": "s", "label": "t", "row_height": 20.0,
            "section_height": 20.0, "sections": [{ "title": "u", "first": 0 }], "total": 1,
            "rows": [{ "actionable": { "key": "c1", "label": "c2", "child": { "text": { "text": "c3" } } } }],
            "placeholder": { "text": { "text": "v" } }
        } },
        { "overlay": { "label": "w", "dismiss": "x", "child": { "text": { "text": "yz" } } } }
    ] } });
    // ab cde fg h ij k l mn o pq r s t u c1 c2 c3 v w x yz
    assert_eq!(counted_text(&tree, Root::View), 32);
}

#[test]
fn an_inline_view_counts_its_key_title_and_actions_too() {
    let inline = json!({
        "key": "ab", "title": "cd",
        "actions": { "copy": { "command": "ef" } },
        "content": { "text": { "text": "gh" } }
    });
    assert_eq!(counted_text(&inline, Root::Inline), 8);
}

/// The host's cap: a view of more text than about 8 ms of a frame takes
/// is refused (the step's measurement put that at 512 KiB).
#[test]
fn a_view_of_more_text_than_the_cap_is_refused() {
    let block = "x".repeat(120_000);
    let view = |blocks: usize| {
        let texts: Vec<Value> = (0..blocks)
            .map(|_| json!({ "text": { "text": block } }))
            .collect();
        json!({ "div": { "key": "root", "children": texts } })
    };
    check(view(4)).expect("480 000 bytes of text fit");
    let (kind, detail) = refused(view(5));
    assert_eq!(kind, RefusalKind::TooMuchText);
    assert!(detail.contains("524288 bytes of text"), "{detail}");
}

// =========================================================
// A view of a settings page
// =========================================================

#[test]
fn a_settings_view_holds_what_a_page_has_room_for() {
    let tree = json!({ "div": { "key": "root", "children": [
        { "text": { "text": "Last run" } },
        { "tabgroup": { "key": "tools", "child": { "div": { "children": [entry("a"), entry("b")] } } } },
        entry("clear"),
    ] } });
    check_as(tree, Root::SettingsView).expect("actionables and tabgroups fit a page");
}

#[test]
fn a_settings_view_holds_no_list_grid_scrolling_div_or_overlay() {
    let scrolling = json!({ "div": { "key": "pane", "overflow": { "y": "auto" } } });
    let overlay = json!({ "overlay": { "label": "w", "child": { "text": { "text": "x" } } } });
    let grid = json!({ "virtual_grid": {
        "key": "cells", "min_cell_width": 40.0, "aspect": 1.0, "total": 0,
        "placeholder": { "text": { "text": "" } }
    } });
    for (tree, kind) in [
        (list("rows", 0, Vec::new()), "a virtual list"),
        (grid, "a virtual grid"),
        (scrolling, "a scrolling div"),
        (overlay, "an overlay"),
    ] {
        let refusal = check_as(tree, Root::SettingsView).expect_err("a page has no room for it");
        assert_eq!(refusal.kind, RefusalKind::MisplacedKind, "{kind}");
        assert!(
            refusal.detail.contains(kind) && refusal.detail.contains("in a settings page's view"),
            "{}",
            refusal.detail
        );
    }
}

#[test]
fn the_same_trees_pass_as_a_launcher_view() {
    let scrolling = json!({ "div": { "key": "pane", "overflow": { "y": "auto" } } });
    check(scrolling).expect("only a settings page refuses a scrolling div");
    check(list("rows", 0, Vec::new())).expect("only a settings page refuses a list");
}

#[test]
fn a_settings_view_keeps_the_rules_of_a_launcher_view() {
    let two_tabgroups_of_one_key = json!({ "div": { "children": [
        { "tabgroup": { "key": "t", "child": entry("a") } },
        { "tabgroup": { "key": "t", "child": entry("b") } },
    ] } });
    let launcher = refused(two_tabgroups_of_one_key.clone());
    let refusal = check_as(two_tabgroups_of_one_key, Root::SettingsView).expect_err("refused");
    assert_eq!((refusal.kind, refusal.detail), launcher);
}

/// No primitive is an input, so a tree that names one does not decode. The
/// follow-up that allows inputs in a settings view starts by changing this.
#[test]
fn a_settings_view_holds_no_input() {
    for kind in ["input", "slider", "select"] {
        let tree = json!({ "div": { "children": [{ kind: { "key": "field" } }] } });
        let refusal = check_as(tree, Root::SettingsView).expect_err("no such primitive");
        assert_eq!(refusal.kind, RefusalKind::Decode, "{kind}");
    }
}

#[test]
fn the_roots_name_themselves_in_refusals() {
    assert_eq!(Root::SettingsView.name(), "settings view");
}

#[test]
fn an_image_takes_a_blob_key_of_1_to_128_bytes() {
    let image = |key: &str| json!({ "image": { "source": { "blob": key }, "alt": "decorative" } });

    check(image(&"k".repeat(128))).expect("128 bytes are a key");
    for key in [String::new(), "k".repeat(129), "é".repeat(65)] {
        assert_eq!(refused(image(&key)).0, RefusalKind::BadValue, "{key:?}");
    }
}
