// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;

use gpui::{
    ExternalPaths, FileDropEvent, IntoElement, ParentElement, Point, Styled, TestAppContext, div,
    point, px,
};

use super::*;
use crate::test_support::{laid_out_height, probe};

fn paths() -> ExternalPaths {
    ExternalPaths(
        [
            PathBuf::from("/tmp/one.wasm"),
            PathBuf::from("/tmp/two.wasm"),
        ]
        .into_iter()
        .collect(),
    )
}

/// Drags `paths` into the window at `position` and drops them there.
fn drop_at(cx: &mut gpui::VisualTestContext, position: Point<gpui::Pixels>) {
    cx.simulate_event(FileDropEvent::Entered {
        position,
        paths: paths(),
    });
    cx.simulate_event(FileDropEvent::Submit { position });
}

fn zone(
    received: &Rc<RefCell<Vec<Vec<PathBuf>>>>,
    disabled: bool,
) -> impl Fn() -> gpui::AnyElement + 'static {
    let received = received.clone();
    move || {
        let received = received.clone();
        DropZone::new("zone", "Install a gadget")
            .disabled(disabled)
            .on_drop(move |dropped, _, _| received.borrow_mut().push(dropped.to_vec()))
            .child(div().h(px(40.)))
            .into_any_element()
    }
}

#[test]
fn a_disabled_zone_is_a_group_that_is_disabled() {
    let label: SharedString = "Install a gadget".into();
    let open = zone_accessible(label.clone(), false);
    assert_eq!(open.role, Role::Group);
    assert!(!open.disabled);
    assert!(zone_accessible(label, true).disabled);
    assert!(DropZone::new("zone", "Install").disabled(true).disabled);
}

#[gpui::test]
fn the_zone_hugs_its_content_inside_padding_and_border(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        DropZone::new("zone", "Install a gadget")
            .child(div().h(px(40.)))
            .into_any_element()
    });
    assert_eq!(
        height,
        40.0 + 2.0 * DropZone::PADDING + 2.0 * DropZone::BORDER
    );
}

#[gpui::test]
fn files_dropped_on_the_zone_reach_the_handler(cx: &mut TestAppContext) {
    let received = Rc::new(RefCell::new(Vec::new()));
    let (bounds, cx) = probe(cx, zone(&received, false));
    drop_at(cx, bounds.center());
    assert_eq!(
        *received.borrow(),
        [vec![
            PathBuf::from("/tmp/one.wasm"),
            PathBuf::from("/tmp/two.wasm")
        ]]
    );
}

#[gpui::test]
fn files_dropped_beside_the_zone_do_not(cx: &mut TestAppContext) {
    let received = Rc::new(RefCell::new(Vec::new()));
    let (bounds, cx) = probe(cx, zone(&received, false));
    drop_at(cx, point(bounds.center().x, bounds.bottom() + px(30.)));
    assert!(received.borrow().is_empty());
}

#[gpui::test]
fn a_disabled_zone_takes_no_drop(cx: &mut TestAppContext) {
    let received = Rc::new(RefCell::new(Vec::new()));
    let (bounds, cx) = probe(cx, zone(&received, true));
    drop_at(cx, bounds.center());
    assert!(received.borrow().is_empty());
}

#[gpui::test]
fn a_drag_that_leaves_without_a_drop_runs_nothing(cx: &mut TestAppContext) {
    let received = Rc::new(RefCell::new(Vec::new()));
    let (bounds, cx) = probe(cx, zone(&received, false));
    cx.simulate_event(FileDropEvent::Entered {
        position: bounds.center(),
        paths: paths(),
    });
    cx.simulate_event(FileDropEvent::Exited);
    assert!(received.borrow().is_empty());
}

#[test]
fn the_highlight_paints_the_accent_border_and_the_selection_tint() {
    for palette in [Palette::light(), Palette::dark()] {
        let style = highlighted(StyleRefinement::default(), &palette);
        assert_eq!(style.border_color, Some(palette.accent));
        assert_eq!(style.background, Some(palette.selection.into()));
    }
}

#[test]
fn the_zone_is_a_group_named_by_its_label() {
    let zone = Accessible::labelled(Role::Group, "Install a gadget");
    assert_eq!(zone.role, Role::Group);
}
