// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::components::{Button, Dialog, ListEntry, button, dialog, list_entry};
use crate::primitives::DivProps;
use crate::text::Line;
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
fn every_command_of_a_tree_converts_in_place() {
    let tree = Primitive::from(DivProps {
        children: vec![
            entry(1),
            dialog(Dialog {
                title: line("Sure?"),
                body: None,
                buttons: vec![Button::new(
                    "cancel",
                    line("Cancel"),
                    Actions::new().primary("Cancel", Msg::Cancel),
                )],
                dismiss: Some(Msg::Cancel),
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
