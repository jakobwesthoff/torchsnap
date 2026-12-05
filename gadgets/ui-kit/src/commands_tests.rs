// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::components::{Button, Dialog, DialogAction, ListEntry, button, dialog, list_entry};
use crate::primitives::DivProps;
use crate::text::Line;
use crate::tokens::Scale;
use crate::{Actions, Primitive};

/// The messages of a pretend gadget, and the strings they become.
#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Open(u32),
    Cancel,
    Broken,
}

fn encode(msg: &Msg) -> Result<String, &'static str> {
    match msg {
        Msg::Open(id) => Ok(format!("open:{id}")),
        Msg::Cancel => Ok("cancel".to_owned()),
        Msg::Broken => Err("cannot encode"),
    }
}

fn line(text: &str) -> Line {
    Line::new(text).expect("a test's line fits")
}

fn entry(id: u32) -> Primitive<Msg> {
    list_entry(ListEntry {
        actions: Actions::new().primary("Open", Msg::Open(id)),
        ..ListEntry::new(format!("entry-{id}"), line("Entry"))
    })
}

#[test]
fn an_actionables_query_preview_survives_the_conversion() {
    let tree = list_entry(ListEntry {
        query_preview: Some(line("12*7")),
        actions: Actions::new().primary("Open", Msg::Open(1)),
        ..ListEntry::new("entry-1", line("84"))
    });
    let wire = tree
        .try_map_commands(&mut encode)
        .expect("every message encodes");
    let Primitive::Actionable(actionable) = wire else {
        panic!("an entry is an actionable");
    };
    assert_eq!(actionable.query_preview, Some(line("12*7")));
}

#[test]
fn every_command_of_a_tree_converts_in_place() {
    let tree = Primitive::from(DivProps {
        children: vec![
            entry(1),
            dialog(Dialog {
                key: "sure".into(),
                tone: Scale::Danger,
                icon: None,
                title: line("Sure?"),
                message: None,
                confirm: DialogAction {
                    label: line("Open"),
                    message: Msg::Open(2),
                },
                cancel: Some(DialogAction {
                    label: line("Cancel"),
                    message: Msg::Cancel,
                }),
            }),
        ],
        ..DivProps::default()
    });
    let wire = tree
        .try_map_commands(&mut encode)
        .expect("every message encodes");
    let json = serde_json::to_string(&wire).expect("the tree writes");
    assert!(json.contains("\"open:1\""), "{json}");
    assert!(json.contains("\"dismiss\":\"cancel\""), "{json}");
    assert!(json.contains("\"command\":\"cancel\""), "{json}");
}

#[test]
fn one_command_that_does_not_convert_fails_the_tree() {
    let broken = button(Button::new(
        "broken",
        line("Broken"),
        Actions::new().primary("Broken", Msg::Broken),
    ));
    let tree = Primitive::from(DivProps {
        children: vec![entry(1), broken, entry(2)],
        ..DivProps::default()
    });
    assert_eq!(
        tree.try_map_commands(&mut encode).err(),
        Some("cannot encode")
    );
}

#[test]
fn an_inline_view_converts_its_actions_and_its_content() {
    let inline = crate::InlineTree::new("answer", line("4"), entry(4))
        .scored(900)
        .with_actions(Actions::new().copy(Msg::Open(9)));
    let wire = inline
        .try_map_commands(&mut encode)
        .expect("every message encodes");
    assert_eq!((wire.key.as_str(), wire.score), ("answer", 900));
    assert_eq!(
        wire.actions.copy.map(|action| action.command),
        Some("open:9".to_owned())
    );
    let json = serde_json::to_string(&wire.content).expect("the content writes");
    assert!(json.contains("\"open:4\""), "{json}");
}

#[test]
fn an_inline_view_with_a_command_that_does_not_encode_fails() {
    let inline = crate::InlineTree::new("answer", line("4"), entry(4))
        .with_actions(Actions::new().primary("Break", Msg::Broken));
    assert_eq!(
        inline.try_map_commands(&mut encode).map(|_| ()),
        Err("cannot encode")
    );
}
