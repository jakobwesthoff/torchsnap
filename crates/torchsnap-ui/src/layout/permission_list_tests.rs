// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Modifiers, TestAppContext};

use super::*;
use crate::test_support::{both_themes, laid_out_height, probe};
use crate::theme::Metrics;

fn group(title: &str, entries: &[&str]) -> PermissionGroup {
    PermissionGroup::new(
        title.to_owned(),
        entries
            .iter()
            .map(|text| PermissionEntry::new(*text))
            .collect(),
    )
}

#[test]
fn a_node_without_a_namer_is_a_part_of_the_lists_id() {
    let draw = Draw {
        id: "perms".into(),
        namer: None,
        line_selector: None,
        theme: both_themes()[0],
        metrics: Metrics::standard(),
    };
    assert_eq!(
        draw.node_id(Node::Text, "group-0"),
        ElementId::from((ElementId::from("perms"), "group-0"))
    );
    assert_eq!(
        draw.node_id(Node::Tag, "group-0-tag"),
        ElementId::from((ElementId::from("perms"), "group-0-tag"))
    );
}

#[gpui::test]
fn every_text_and_tag_is_named_by_its_part_in_reading_order(cx: &mut TestAppContext) {
    let named: Rc<RefCell<Vec<(Node, String)>>> = Rc::default();
    let (_, _cx) = probe(cx, {
        let named = named.clone();
        move || {
            let mut files = group("Files", &["Reads ~/Notes"]);
            files.note = Some("One sentence".into());
            files.tag = Some(PermissionTag::new("Broad access", Scale::Warning));
            files.entries[0].tags = vec![PermissionTag::new("New", Scale::Accent)];
            files.entries[0].lines = vec![PermissionLine::new("Folder ~/Notes")];
            let named = named.clone();
            PermissionList::new("perms", vec![files, group("Network", &["example.org"])])
                .node_ids(move |node, part| {
                    named.borrow_mut().push((node, part.to_owned()));
                    ElementId::from(SharedString::from(part.to_owned()))
                })
                .into_any_element()
        }
    });
    let parts: Vec<_> = named
        .borrow()
        .iter()
        .map(|(node, part)| (*node, part.as_str().to_owned()))
        .collect();
    let expected = [
        (Node::Text, "group-0"),
        (Node::Tag, "group-0-tag"),
        (Node::Text, "group-0-note"),
        (Node::Text, "group-0-entry-0"),
        (Node::Tag, "group-0-entry-0-tag-0"),
        (Node::Text, "group-0-entry-0-line-0"),
        (Node::Text, "group-1"),
        (Node::Text, "group-1-entry-0"),
    ];
    for (node, part) in expected {
        assert!(
            parts.contains(&(node, part.to_owned())),
            "{part} is not named, got {parts:?}"
        );
    }
    assert_eq!(parts.len(), expected.len());
}

#[gpui::test]
fn a_group_is_its_title_and_its_grants_high(cx: &mut TestAppContext) {
    let plain = laid_out_height(cx, || {
        PermissionList::new("p", vec![group("Network", &["example.org"])]).into_any_element()
    });
    // A 16 pt line each, 2 pt between them.
    assert_eq!(plain, 16. + 2. + 16.);
    let with_note = laid_out_height(cx, || {
        let mut network = group("Network", &["example.org"]);
        network.note = Some("A note".into());
        PermissionList::new("p", vec![network]).into_any_element()
    });
    assert_eq!(with_note, plain + 2. + 16.);
}

#[gpui::test]
fn groups_are_a_gap_apart(cx: &mut TestAppContext) {
    let one = laid_out_height(cx, || {
        PermissionList::new("p", vec![group("A", &["x"])]).into_any_element()
    });
    let two = laid_out_height(cx, || {
        PermissionList::new("p", vec![group("A", &["x"]), group("B", &["y"])])
            .gap(12.)
            .into_any_element()
    });
    assert_eq!(two, one + 12. + one);
}

#[gpui::test]
fn the_condition_lines_carry_the_selector_prefix(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        let mut programs = group("Runs programs", &["git"]);
        programs.entries[0].lines =
            vec![PermissionLine::new("Folder"), PermissionLine::new("Limits")];
        PermissionList::new("p", vec![programs])
            .line_selector("line")
            .into_any_element()
    });
    assert!(cx.debug_bounds("line-0-0-0").is_some());
    assert!(cx.debug_bounds("line-0-0-1").is_some());
    assert!(cx.debug_bounds("line-0-0-2").is_none());
}

#[gpui::test]
fn grants_for_another_system_wait_in_a_closed_disclosure(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        let mut files = group("Files", &["~/Notes"]);
        files.other_systems = Some(OtherSystems {
            label: "+1 for other systems".into(),
            entries: vec![PermissionEntry {
                lines: vec![PermissionLine::new("Folder")],
                ..PermissionEntry::new("C:\\Notes")
            }],
        });
        PermissionList::new("p", vec![files])
            .line_selector("line")
            .into_any_element()
    });
    let header = cx
        .debug_bounds("disclosure-header")
        .expect("the disclosure header is drawn");
    assert!(cx.debug_bounds("line-0-other-0-0").is_none());
    cx.simulate_click(header.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("line-0-other-0-0").is_some());
}
