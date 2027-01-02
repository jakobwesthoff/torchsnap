// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The state of scrolling `div`s, lists, grids and tabgroups lives under
//! the node's key path, so a new tree that moves unkeyed nodes around
//! them, such as a banner that appears above, keeps it.

use gpui::IntoElement;

use super::*;

/// A window that draws the tree in `tree` and fills `report`; a test swaps
/// the tree and notifies the view.
struct Reported {
    tree: Rc<RefCell<Primitive<String>>>,
    report: report::FrameReport,
}

impl gpui::Render for Reported {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let owner = Rc::new(TestHost::default()) as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(self.tree.borrow().clone()), owner)
            .report_to(self.report.clone())
    }
}

fn draw_reported(
    cx: &mut TestAppContext,
    tree: Rc<RefCell<Primitive<String>>>,
) -> (
    gpui::Entity<Reported>,
    report::FrameReport,
    &mut VisualTestContext,
) {
    let report = report::FrameReport::default();
    let filled = report.clone();
    let (view, cx) = cx.add_window_view(move |_, _| Reported {
        tree,
        report: filled,
    });
    settle(cx);
    (view, report, cx)
}

fn redraw_reported(view: &gpui::Entity<Reported>, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.notify());
    settle(cx);
}

/// `content` in an unkeyed column below the keyed, vertical root, with an
/// unkeyed banner 20 points high above the column when `banner`. The
/// banner moves the column from position 0 to 1, so every full path
/// below it changes while every key path stays.
fn below_a_banner(banner: bool, content: Primitive<String>) -> Primitive<String> {
    let vertical = Layout {
        axis: Axis::Vertical,
        ..Layout::default()
    };
    let column = Primitive::from(DivProps {
        layout: vertical,
        children: vec![content],
        ..DivProps::default()
    });
    let mut children = Vec::new();
    if banner {
        children.push(Primitive::from(DivProps {
            sizing: width(100.0),
            ..DivProps::default()
        }));
    }
    children.push(column);
    Primitive::from(DivProps {
        key: Some("root".into()),
        layout: vertical,
        children,
        ..DivProps::default()
    })
}

#[gpui::test]
fn an_unkeyed_banner_above_a_scrolling_div_leaves_it_its_offset_and_focus(cx: &mut TestAppContext) {
    let pane = || scroller("pane", scrolls_y(OverflowMode::Auto), 100.0, 400.0);
    let tree = Rc::new(RefCell::new(below_a_banner(false, pane())));
    let (view, report, cx) = draw_reported(cx, tree.clone());
    let start = top_of(cx, "tall");
    wheel_down(cx, 40.0);
    assert_eq!(top_of(cx, "tall"), start - 40.0);
    let focus = report
        .focus("test/root/#0/pane")
        .expect("the pane is a stop");
    cx.update(|window, cx| focus.focus(window, cx));
    settle(cx);

    *tree.borrow_mut() = below_a_banner(true, pane());
    redraw_reported(&view, cx);

    assert_eq!(
        top_of(cx, "tall"),
        start + 20.0 - 40.0,
        "the pane moved down by the banner and kept its offset"
    );
    let focused = cx.update(|window, _| report.focused_stop(window));
    assert_eq!(
        focused,
        Some(report::FocusedStop::Stop("test/root/#1/pane".into())),
        "the pane kept the focus under its new path"
    );
}

#[gpui::test]
fn an_unkeyed_banner_above_a_list_leaves_it_its_offset(cx: &mut TestAppContext) {
    let tree = Rc::new(RefCell::new(below_a_banner(false, long_list())));
    let (view, _, cx) = draw_reported(cx, tree.clone());
    let start = top_of(cx, "row-2");
    wheel_down(cx, 40.0);
    assert_eq!(top_of(cx, "row-2"), start - 40.0, "two rows of 20 points");

    *tree.borrow_mut() = below_a_banner(true, long_list());
    redraw_reported(&view, cx);

    assert_eq!(
        top_of(cx, "row-2"),
        start + 20.0 - 40.0,
        "the list moved down by the banner and kept its offset"
    );
}

/// Two lone buttons keyed "open" in two unkeyed cards share the key path
/// `root/open`, which the check allows for lone actionables: each keeps a
/// focus handle of its own under its full path.
#[gpui::test]
fn two_lone_buttons_of_one_key_path_keep_separate_focus(cx: &mut TestAppContext) {
    let card = || {
        Primitive::from(DivProps {
            children: vec![entry("open")],
            ..DivProps::default()
        })
    };
    let tree = Rc::new(RefCell::new(Primitive::from(DivProps {
        key: Some("root".into()),
        children: vec![card(), card()],
        ..DivProps::default()
    })));
    let (_, report, cx) = draw_reported(cx, tree);
    let first = report.focus("test/root/#0/open").expect("a stop");
    let second = report.focus("test/root/#1/open").expect("a stop");
    assert_ne!(first, second);

    cx.update(|window, cx| first.focus(window, cx));
    settle(cx);
    cx.update(|window, cx| window.focus_next(cx));
    settle(cx);
    let focused = cx.update(|window, _| report.focused_stop(window));
    assert_eq!(
        focused,
        Some(report::FocusedStop::Stop("test/root/#1/open".into())),
        "Tab goes from the first button to the second"
    );
}

#[gpui::test]
fn an_unkeyed_banner_above_a_tabgroup_leaves_it_its_focus(cx: &mut TestAppContext) {
    let group = || {
        Primitive::from(TabgroupProps {
            key: "tools".into(),
            active: false,
            initial: None,
            child: Primitive::from(DivProps {
                children: vec![entry("a"), entry("b")],
                ..DivProps::default()
            }),
        })
    };
    let tree = Rc::new(RefCell::new(below_a_banner(false, group())));
    let (view, report, cx) = draw_reported(cx, tree.clone());
    let focus = report
        .focus("test/root/#0/tools")
        .expect("the group is a stop");
    cx.update(|window, cx| focus.focus(window, cx));
    settle(cx);

    *tree.borrow_mut() = below_a_banner(true, group());
    redraw_reported(&view, cx);

    let focused = cx.update(|window, _| report.focused_stop(window));
    assert_eq!(
        focused,
        Some(report::FocusedStop::Stop("test/root/#1/tools".into())),
        "the group kept the focus under its new path"
    );
}
