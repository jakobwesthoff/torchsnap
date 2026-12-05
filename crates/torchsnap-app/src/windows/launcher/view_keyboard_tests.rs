// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;

use gpui::{Bounds, point, px, size};
use torchsnap_ui::primitive::report::CollectionFrame;
use torchsnap_ui_kit::components::{EntrySize, ListEntry, list, list_entry};
use torchsnap_ui_kit::primitives::{DivProps, TabgroupProps};
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::{Actions, Primitive};

use super::*;

fn entry(key: &str) -> Primitive<String> {
    list_entry(ListEntry {
        actions: Actions::new().primary("Open", format!("open:{key}")),
        ..ListEntry::new(key, Line::sanitized(key))
    })
}

/// A view of a tabgroup keyed `tools` of `a` and `b` above a list keyed
/// `rows` of three rows, built as the host builds it.
fn view_tree() -> ViewTree {
    let tools = Primitive::from(TabgroupProps {
        key: "tools".into(),
        active: false,
        initial: None,
        child: Primitive::from(DivProps {
            children: vec![entry("a"), entry("b")],
            ..DivProps::default()
        }),
    });
    let rows = list(
        "rows",
        Line::sanitized("Rows"),
        EntrySize::Single,
        vec![entry("r0"), entry("r1"), entry("r2")],
        Vec::new(),
    );
    let tree = Primitive::from(DivProps {
        children: vec![tools, rows],
        ..DivProps::default()
    });
    ViewTree::from_checked(tree, |_| Default::default(), |_| HashMap::new())
}

fn settled() -> ViewKeyboard {
    let mut keyboard = ViewKeyboard::new(7);
    keyboard.settle(&view_tree(), false);
    keyboard
}

#[test]
fn the_renderer_s_path_is_the_host_s_behind_the_root() {
    let keyboard = ViewKeyboard::new(7);
    assert_eq!(keyboard.root().as_ref(), "view:7");
    assert_eq!(keyboard.host_path("view:7/#0/rows/r1"), "/#0/rows/r1");
    assert_eq!(keyboard.render_path("/#0/rows").as_ref(), "view:7/#0/rows");
}

#[test]
fn without_focus_the_active_stop_s_selection_counts() {
    let keyboard = settled();
    // The tabgroup is the first stop that takes the field's keys.
    let current = keyboard.current(None).expect("a selection");
    assert_eq!(current.key.as_deref(), Some("a"));
    assert_eq!(current.stop_key_path, "tools");
    assert_eq!(
        keyboard.remembered(None),
        Some(RememberedItem {
            key_path: "tools".into(),
            key: "a".into(),
        })
    );
}

#[test]
fn a_step_moves_the_active_stop_by_the_last_frame_s_layout() {
    let mut keyboard = settled();
    let laid_out = |x: f32| Bounds {
        origin: point(px(x), px(0.0)),
        size: size(px(40.0), px(20.0)),
    };
    keyboard
        .report
        .record_bounds("view:7/#0/tools/#0/a", laid_out(0.0));
    keyboard
        .report
        .record_bounds("view:7/#0/tools/#0/b", laid_out(50.0));
    assert!(
        keyboard.field_takes().left_right,
        "a row of two takes left and right"
    );
    assert!(keyboard.step(Step::Right, None));
    assert_eq!(
        keyboard
            .current(None)
            .and_then(|current| current.key)
            .as_deref(),
        Some("b")
    );
}

#[test]
fn the_list_s_selected_key_is_found_by_its_key_path() {
    let keyboard = settled();
    keyboard.report.record_collection(
        "view:7/#0/rows",
        CollectionFrame {
            columns: 1,
            visible: 0..3,
        },
    );
    assert_eq!(keyboard.selected_key_in("rows").as_deref(), Some("r0"));
    assert_eq!(keyboard.selected_key_in("nowhere"), None);
}

#[test]
fn a_tree_without_a_scrolling_detail_does_not_overflow() {
    let keyboard = settled();
    assert!(!keyboard.detail_overflows());
}
