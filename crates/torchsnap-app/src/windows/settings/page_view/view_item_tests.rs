// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of a page's `view` items: the session each opens and ends, the
//! tree it draws, and what a click or a key does to it. The host is the
//! scripted `FakeGadgets`, which the tests send a view's messages through.

use crate::test_support::ids::gid;
use std::collections::HashMap;

use gpui::{
    Context, Entity, InteractiveElement as _, Modifiers, Render, Subscription, TestAppContext,
    VisualTestContext, WindowHandle, div, px,
};
use serde_json::Value;
use torchsnap_base::settings::page::{Item, Section, SettingsPage};
use torchsnap_ui_kit::Slot;
use torchsnap_ui_kit::components::{ListEntry, list_entry};
use torchsnap_ui_kit::primitives::{DivProps, TabgroupProps};
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::{Actions, Primitive};

use super::super::*;
use super::keys;
use crate::ports::launcher::{
    EndReason, OpenRefused, SessionId, UpdateEntry, ViewImages, ViewMessage, ViewTree,
};
use crate::test_support::gadgets::FakeGadgets;
use crate::test_support::views::ViewCall;
use torchsnap_ui::layout::section::Section as Frame;

// =========================================================
// Rig
// =========================================================

/// Whether the gadget of the page is on.
struct Switch(bool);

/// A page source with no values of its own, over the fake gadget host.
struct ViewSource {
    host: Arc<FakeGadgets>,
    switch: Entity<Switch>,
}

impl PageSource for ViewSource {
    fn value(&self, _: &str, _: &App) -> Option<Value> {
        None
    }

    fn set_value(&self, _: &str, _: Value, _: &mut App) {}

    fn stats(&self, _: &str, cx: &mut App) -> Task<Result<StatsTree, PortError>> {
        cx.spawn(async move |_| Err(PortError::new("no stats")))
    }

    fn run(&self, _: &str, cx: &mut App) -> Task<Result<(), PortError>> {
        cx.spawn(async move |_| Ok(()))
    }

    fn views(&self, _: &App) -> Option<(GadgetId, Arc<dyn GadgetsPort>)> {
        Some((gid("notes"), self.host.clone()))
    }

    fn enabled(&self, cx: &App) -> bool {
        self.switch.read(cx).0
    }

    fn observe(&self, cx: &mut App, mut on_change: Box<dyn FnMut(&mut App)>) -> Subscription {
        cx.observe(&self.switch, move |_, cx| on_change(cx))
    }
}

/// The window's root: the page, which a test can take away to leave it.
struct Root {
    page: Option<Entity<PageView>>,
    /// The window's focus before a test moves it, so keys have a context.
    focus: gpui::FocusHandle,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .track_focus(&self.focus)
            .key_context(crate::windows::settings::CONTEXT)
            .on_action(|_: &torchsnap_ui::actions::FocusNext, window, cx| {
                torchsnap_ui::actions::move_focus(true, window, cx)
            })
            .w(px(640.))
            .children(self.page.clone())
    }
}

/// One action the page ran on a view's session.
#[derive(Debug)]
struct Activation {
    session: SessionId,
    version: u64,
    path: String,
    slot: Slot,
}

struct Rig {
    cx: VisualTestContext,
    root: WindowHandle<Root>,
    host: Arc<FakeGadgets>,
    switch: Entity<Switch>,
}

fn view_item(label: Option<&str>, view: &str) -> Item {
    Item::View {
        label: label.map(str::to_owned),
        view: view.to_owned(),
    }
}

fn rig(items: Vec<Item>, cx: &mut TestAppContext) -> Rig {
    let host = FakeGadgets::new(Vec::new());
    let switch = cx.update(|cx| {
        cx.bind_keys(crate::windows::settings::keys().bindings(gpui::OperatingSystem::Mac));
        cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
        cx.new(|_| Switch(true))
    });
    let source: Rc<dyn PageSource> = Rc::new(ViewSource {
        host: host.clone(),
        switch: switch.clone(),
    });
    let root = cx.add_window(|_, cx| Root {
        page: None,
        focus: cx.focus_handle(),
    });
    let mut visual = VisualTestContext::from_window(root.into(), cx);
    root.update(&mut visual, |root, window, cx| {
        let page = cx.new(|cx| {
            PageView::new(
                "notes",
                SettingsPage {
                    sections: vec![Section { title: None, items }],
                },
                source,
                window,
                cx,
            )
        });
        root.page = Some(page);
        cx.notify();
    })
    .expect("the window is open");
    let focus = root
        .read_with(&visual, |root, _| root.focus.clone())
        .expect("the window is open");
    visual.update(|window, cx| {
        window.activate_window();
        window.focus(&focus, cx);
    });
    visual.run_until_parked();
    Rig {
        cx: visual,
        root,
        host,
        switch,
    }
}

impl Rig {
    /// The failure under the first item.
    fn view_error(&self) -> Option<String> {
        let page = self
            .root
            .read_with(&self.cx, |root, _| root.page.clone())
            .expect("the window is open")
            .expect("the page is set");
        page.read_with(&self.cx, |page, _| page.views.get(&(0, 0))?.error.clone())
    }

    /// What the page shows of a view the host sent `message` for.
    fn send(&mut self, view: &str, message: ViewMessage) {
        self.host.send_to_settings_view(view, message);
        self.cx.run_until_parked();
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self.cx.debug_bounds(selector).expect(selector);
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn has(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    fn calls_with(&self, prefix: &str) -> Vec<String> {
        self.host
            .calls()
            .into_iter()
            .filter(|call| call.starts_with(prefix))
            .collect()
    }

    /// The actions the page ran, in order.
    fn activations(&self) -> Vec<Activation> {
        self.host
            .views()
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                ViewCall::Activate {
                    session,
                    version,
                    path,
                    slot,
                } => Some(Activation {
                    session: session.id,
                    version,
                    path,
                    slot,
                }),
                _ => None,
            })
            .collect()
    }

    fn leave_the_page(&mut self) {
        self.root
            .update(&mut self.cx, |root, _, cx| {
                root.page = None;
                cx.notify();
            })
            .expect("the window is open");
        self.cx.run_until_parked();
    }

    fn switch_gadget(&mut self, on: bool) {
        self.switch.update(&mut self.cx, |switch, cx| {
            switch.0 = on;
            cx.notify();
        });
        self.cx.run_until_parked();
    }
}

/// A tabgroup keyed `tools` of the entries `a` and `b`, each with a primary
/// action `open:<key>`.
fn tools() -> Arc<ViewTree> {
    let entry = |key: &str| {
        list_entry(ListEntry {
            actions: Actions::new().primary("Open", format!("open:{key}")),
            ..ListEntry::new(key, Line::sanitized(key))
        })
    };
    let tree = Primitive::from(TabgroupProps {
        key: "tools".into(),
        active: false,
        initial: None,
        child: Primitive::from(DivProps {
            children: vec![entry("a"), entry("b")],
            ..DivProps::default()
        }),
    });
    Arc::new(ViewTree::from_checked(
        tree,
        |_| Default::default(),
        |_| HashMap::new(),
    ))
}

fn update(session: SessionId, version: u64, tree: Option<Arc<ViewTree>>) -> ViewMessage {
    update_with(session, version, tree, None, Vec::new())
}

/// An update that carries `refused`, the reason the host refused the tree
/// of the call, and `effects`.
fn update_with(
    session: SessionId,
    version: u64,
    tree: Option<Arc<ViewTree>>,
    refused: Option<&str>,
    effects: Vec<torchsnap_gadget_ui::Effect>,
) -> ViewMessage {
    ViewMessage::Update {
        session,
        version,
        tree,
        refused: refused.map(str::to_owned),
        failed: None,
        covered: 0,
        effects,
        stamp: None,
        gadget_initiated: false,
        entry: UpdateEntry::OpenUser,
        subscribes_selection: false,
        images: ViewImages::default(),
    }
}

/// A `div` 100 points high that scrolls twenty 20 point rows upright.
fn scrolling_rows() -> Arc<ViewTree> {
    use torchsnap_ui_kit::Size;
    use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

    let row = || {
        let mut row = DivProps::default();
        row.sizing.size.height = Size::Points(20.0);
        row.sizing.shrink = 0.0;
        Primitive::from(row)
    };
    let mut pane = DivProps {
        key: Some("rows".into()),
        children: (0..20).map(|_| row()).collect(),
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: OverflowMode::Auto,
        },
        ..DivProps::default()
    };
    pane.sizing.size.height = Size::Points(100.0);
    pane.layout.axis = torchsnap_ui_kit::tokens::Axis::Vertical;
    Arc::new(ViewTree::from_checked(
        Primitive::from(pane),
        |_| Default::default(),
        |_| HashMap::new(),
    ))
}

#[gpui::test]
fn a_scrolling_div_in_a_page_follows_the_system_and_shows_its_bar_where_the_system_does(
    cx: &mut TestAppContext,
) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open").id;
    rig.send("recent", update(session, 1, Some(scrolling_rows())));
    for _ in 0..4 {
        rig.cx.update(|window, cx| window.simulate_next_frame(cx));
        rig.cx.run_until_parked();
    }
    assert!(rig.has("rows"), "the div is drawn");
    assert!(rig.has(torchsnap_ui::scroll::scrollbar::THUMB_SELECTOR));
}

// =========================================================
// The session of an item
// =========================================================

#[gpui::test]
fn a_page_opens_one_session_for_each_view_item(cx: &mut TestAppContext) {
    let rig = rig(
        vec![
            view_item(None, "recent"),
            view_item(Some("Pinned"), "pinned"),
        ],
        cx,
    );
    assert_eq!(rig.host.open_settings_views(), 2);
    assert_eq!(
        rig.calls_with("open_settings_view"),
        [
            "open_settings_view notes recent",
            "open_settings_view notes pinned"
        ]
    );
}

#[gpui::test]
fn a_page_without_view_items_opens_no_session(cx: &mut TestAppContext) {
    let rig = rig(Vec::new(), cx);
    assert_eq!(rig.host.open_settings_views(), 0);
}

#[gpui::test]
fn leaving_the_page_ends_its_sessions(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    assert_eq!(rig.host.open_settings_views(), 1);
    rig.leave_the_page();
    assert_eq!(rig.host.open_settings_views(), 0);
    let closes = rig
        .host
        .views()
        .calls()
        .into_iter()
        .filter(|call| matches!(call, ViewCall::Close(_)))
        .count();
    assert_eq!(closes, 1);
}

#[gpui::test]
fn turning_the_gadget_off_ends_the_sessions_and_on_again_opens_new_ones(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let first = rig.host.settings_view_session("recent").expect("open");
    rig.switch_gadget(false);
    assert_eq!(rig.host.open_settings_views(), 0, "ended with the gadget");
    rig.switch_gadget(true);
    let second = rig
        .host
        .settings_view_session("recent")
        .expect("opens again");
    assert_ne!(first.id, second.id, "a new session, not the old one");
}

#[gpui::test]
fn a_page_of_a_gadget_that_is_off_opens_nothing_until_it_is_on(cx: &mut TestAppContext) {
    let host = FakeGadgets::new(Vec::new());
    let switch = cx.update(|cx| cx.new(|_| Switch(false)));
    let source: Rc<dyn PageSource> = Rc::new(ViewSource {
        host: host.clone(),
        switch: switch.clone(),
    });
    let root = cx.add_window(|_, cx| Root {
        page: None,
        focus: cx.focus_handle(),
    });
    let mut visual = VisualTestContext::from_window(root.into(), cx);
    root.update(&mut visual, |root, window, cx| {
        root.page = Some(cx.new(|cx| {
            PageView::new(
                "notes",
                SettingsPage {
                    sections: vec![Section {
                        title: None,
                        items: vec![view_item(None, "recent")],
                    }],
                },
                source,
                window,
                cx,
            )
        }));
        cx.notify();
    })
    .expect("the window is open");
    visual.run_until_parked();
    assert_eq!(host.open_settings_views(), 0);
    switch.update(&mut visual, |switch, cx| {
        switch.0 = true;
        cx.notify();
    });
    visual.run_until_parked();
    assert_eq!(host.open_settings_views(), 1);
}

#[gpui::test]
fn a_view_the_gadget_does_not_have_says_so_under_the_item(cx: &mut TestAppContext) {
    let host = FakeGadgets::new(Vec::new());
    host.refuse_settings_view(OpenRefused::NoSuchView("recent".into()));
    let switch = cx.update(|cx| cx.new(|_| Switch(true)));
    let source: Rc<dyn PageSource> = Rc::new(ViewSource { host, switch });
    let root = cx.add_window(|_, cx| Root {
        page: None,
        focus: cx.focus_handle(),
    });
    let mut visual = VisualTestContext::from_window(root.into(), cx);
    let page = root
        .update(&mut visual, |root, window, cx| {
            let page = cx.new(|cx| {
                PageView::new(
                    "notes",
                    SettingsPage {
                        sections: vec![Section {
                            title: None,
                            items: vec![view_item(None, "recent")],
                        }],
                    },
                    source,
                    window,
                    cx,
                )
            });
            root.page = Some(page.clone());
            cx.notify();
            page
        })
        .expect("the window is open");
    visual.run_until_parked();
    let error = page.read_with(&visual, |page, _| {
        page.views
            .get(&(0, 0))
            .and_then(|block| block.error.clone())
    });
    assert_eq!(
        error.as_deref(),
        Some("Could not open the view: the gadget has no view `recent`")
    );
    assert!(visual.debug_bounds("view-error-0-0").is_some());
}

// =========================================================
// The tree
// =========================================================

#[gpui::test]
fn the_tree_a_view_sends_is_drawn_and_a_click_runs_its_action(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    assert!(!rig.has("a"), "nothing before the first tree");

    rig.send("recent", update(session.id, 1, Some(tools())));
    assert!(rig.has("a") && rig.has("b"));

    rig.click("b");
    let ran = rig.activations();
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert!(
        ran[0].session == session.id
            && ran[0].version == 1
            && ran[0].path.contains("/b")
            && ran[0].slot == Slot::Primary,
        "{:?}",
        ran[0]
    );
}

#[gpui::test]
fn the_host_hears_which_version_the_page_painted(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send("recent", update(session.id, 1, Some(tools())));
    rig.send("recent", update(session.id, 2, Some(tools())));
    let painted: Vec<ViewCall> = rig
        .host
        .views()
        .calls()
        .into_iter()
        .filter(|call| matches!(call, ViewCall::Painted(..)))
        .collect();
    assert_eq!(
        painted,
        [
            ViewCall::Painted(session.clone(), 1),
            ViewCall::Painted(session.clone(), 2)
        ]
    );
}

#[gpui::test]
fn a_refused_tree_keeps_the_last_good_one_and_says_why(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send("recent", update(session.id, 1, Some(tools())));

    let refused = update_with(
        session.id,
        1,
        None,
        Some("/#0: a virtual list in a settings page's view"),
        Vec::new(),
    );
    rig.send("recent", refused);
    assert!(rig.has("a"), "the last good tree stays");
    assert!(rig.has("view-error-0-0"), "the reason shows");

    rig.send("recent", update(session.id, 2, Some(tools())));
    assert!(!rig.has("view-error-0-0"), "a good tree clears it");
}

#[gpui::test]
fn each_failure_of_a_view_is_a_sentence_under_the_item(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open").id;
    let mut failed = update(session, 1, None);
    if let ViewMessage::Update { failed, .. } = &mut failed {
        *failed = Some("the gadget is not started".into());
    }
    let refused = update_with(session, 1, None, Some("too deep"), Vec::new());
    let ended = ViewMessage::Ended {
        session,
        reason: EndReason::Crashed,
    };

    for (message, sentence) in [
        (
            failed,
            "Could not update the view: the gadget is not started",
        ),
        (refused, "Could not show the view: too deep"),
        (ended, "The gadget stopped working"),
    ] {
        rig.send("recent", message);
        assert_eq!(rig.view_error().as_deref(), Some(sentence));
    }
}

#[gpui::test]
fn a_view_whose_open_fails_says_why_under_the_item(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open").id;
    rig.send(
        "recent",
        ViewMessage::Failed {
            session,
            reason: "no history".into(),
        },
    );
    assert_eq!(
        rig.view_error().as_deref(),
        Some("Could not open the view: no history")
    );
}

#[gpui::test]
fn a_message_effect_shows_under_the_item(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send(
        "recent",
        update_with(
            session.id,
            1,
            Some(tools()),
            None,
            vec![torchsnap_gadget_ui::Effect::Fail("Cleared 3".into())],
        ),
    );
    assert!(rig.has("action-message-0-0"));
}

/// The rig of a view item whose view showed a message.
fn rig_with_a_message(reduce_motion: bool, cx: &mut TestAppContext) -> Rig {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    rig.cx
        .update(|_, cx| torchsnap_ui::theme::Theme::set_reduce_motion(reduce_motion, cx));
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send(
        "recent",
        update_with(
            session.id,
            1,
            Some(tools()),
            None,
            vec![torchsnap_gadget_ui::Effect::Fail("Cleared 3".into())],
        ),
    );
    assert!(rig.has("action-message-0-0"));
    rig
}

#[gpui::test]
fn a_message_fades_away(cx: &mut TestAppContext) {
    let mut rig = rig_with_a_message(false, cx);

    rig.cx.executor().advance_clock(MESSAGE_SHOWN_DURATION);
    rig.cx.run_until_parked();
    assert!(rig.has("action-message-0-0"), "still there while it fades");

    rig.cx.executor().advance_clock(MESSAGE_FADE_DURATION);
    rig.cx.run_until_parked();
    assert!(!rig.has("action-message-0-0"));
}

#[gpui::test]
fn with_reduce_motion_a_message_goes_without_fading(cx: &mut TestAppContext) {
    let mut rig = rig_with_a_message(true, cx);

    rig.cx.executor().advance_clock(MESSAGE_SHOWN_DURATION);
    rig.cx.run_until_parked();

    assert!(!rig.has("action-message-0-0"));
}

#[gpui::test]
fn the_message_of_a_view_item_stands_in_the_sections_inset(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send(
        "recent",
        update_with(
            session.id,
            1,
            Some(tools()),
            None,
            vec![torchsnap_gadget_ui::Effect::Fail("Cleared 3".into())],
        ),
    );
    let note = rig
        .cx
        .debug_bounds("action-message-0-0")
        .expect("the message shows");
    let text = rig
        .cx
        .debug_bounds(RowNote::TEXT_SELECTOR)
        .expect("the note marks its text");
    let view = rig.cx.debug_bounds("view-0-0").expect("the tree shows");
    // The note carries no spacing, its frame does.
    assert_eq!(text.top(), note.top());
    assert_eq!(text.bottom(), note.bottom());
    assert_eq!(note.left(), px(Frame::BORDER + Frame::INSET_X));
    assert_eq!(
        text.top() - view.bottom(),
        px(Frame::INSET_Y + Frame::HAIRLINE + Frame::INSET_Y)
    );
}

#[gpui::test]
fn a_view_items_tree_stands_in_the_rows_inset(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send("recent", update(session.id, 1, Some(tools())));
    let view = rig.cx.debug_bounds("view-0-0").expect("the tree shows");
    assert_eq!(view.left(), px(Frame::BORDER + Frame::INSET_X));
    assert_eq!(view.right(), px(640.0 - Frame::BORDER - Frame::INSET_X));
}

#[gpui::test]
fn the_end_of_the_session_says_so_and_takes_its_tree_away(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send("recent", update(session.id, 1, Some(tools())));
    rig.send(
        "recent",
        ViewMessage::Ended {
            session: session.id,
            reason: EndReason::Crashed,
        },
    );
    assert!(rig.has("view-error-0-0"));
    assert!(!rig.has("a"), "a tree of an ended session is not shown");
}

#[gpui::test]
fn a_view_that_failed_to_open_says_so(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send(
        "recent",
        ViewMessage::Failed {
            session: session.id,
            reason: "cannot open".into(),
        },
    );
    assert!(rig.has("view-error-0-0"));
}

#[gpui::test]
fn a_message_of_another_session_is_ignored(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send(
        "recent",
        update(SessionId(session.id.0 + 100), 1, Some(tools())),
    );
    assert!(!rig.has("a"));
}

/// What the warnings say while the host delivers `message` to `session`.
fn warned_of(rig: &mut Rig, session: SessionId, message: ViewMessage) -> Vec<String> {
    crate::test_support::log_capture::logged_during(|| {
        assert!(rig.host.views().deliver(session, message));
        rig.cx.run_until_parked();
    })
    .into_iter()
    .filter(|record| record.level == log::Level::Warn)
    .map(|record| {
        assert_eq!(record.field("gadget"), "notes");
        record.message
    })
    .collect()
}

fn saying(session: SessionId, texts: &[&str]) -> ViewMessage {
    let effects = texts
        .iter()
        .map(|text| torchsnap_gadget_ui::Effect::Fail((*text).into()))
        .collect();
    update_with(session, 2, None, None, effects)
}

#[gpui::test]
fn what_a_view_says_after_the_user_left_the_page_is_recorded(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open").id;
    rig.leave_the_page();

    let text = "No answer from https://host.test/a?key=s3cret";
    assert_eq!(
        warned_of(&mut rig, session, saying(session, &[text, "again"])),
        [
            "Dropped a message of the gadget, 2 in all: the settings page closed the view. \
             It said: No answer from https://host.test/a"
        ]
    );
    let failed = ViewMessage::Failed {
        session,
        reason: "cannot open".into(),
    };
    assert_eq!(
        warned_of(&mut rig, session, failed),
        ["Dropped the failure of a view: the settings page closed the view. It said: cannot open"]
    );
}

#[gpui::test]
fn the_page_shows_the_first_message_of_a_call_and_records_the_others(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open").id;

    let warned = warned_of(
        &mut rig,
        session,
        saying(session, &["first", "second", "third"]),
    );

    assert!(rig.has("action-message-0-0"));
    assert_eq!(
        warned,
        [
            "Dropped a message of the gadget, 2 in all: the page shows the first message of a \
             call. It said: second"
        ]
    );
}

#[gpui::test]
fn a_message_for_another_session_of_the_page_is_recorded(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open").id;
    let other = SessionId(session.0 + 100);

    let warned = warned_of(&mut rig, session, saying(other, &["lost"]));

    assert!(!rig.has("action-message-0-0"));
    assert_eq!(
        warned,
        [
            "Dropped a message of the gadget, 1 in all: the settings page closed the view. \
             It said: lost"
        ]
    );
}

// =========================================================
// The keyboard
// =========================================================

#[gpui::test]
fn return_runs_the_selected_action_of_the_focused_stop_and_the_arrows_move_it(
    cx: &mut TestAppContext,
) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send("recent", update(session.id, 1, Some(tools())));

    // Tab reaches the view's stop among the page's controls.
    rig.cx.simulate_keystrokes("tab");
    rig.cx.run_until_parked();
    rig.cx.simulate_keystrokes("enter");
    rig.cx.run_until_parked();
    let first = rig.activations();
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(
        first[0].path.contains("/a"),
        "the first member runs: {:?}",
        first[0]
    );

    // The entries of the group stand side by side.
    rig.cx.simulate_keystrokes("right");
    rig.cx.simulate_keystrokes("enter");
    rig.cx.run_until_parked();
    let second = rig.activations();
    assert_eq!(second.len(), 2, "{second:?}");
    assert!(
        second[1].path.contains("/b"),
        "the arrow moved on: {:?}",
        second[1]
    );
}

#[gpui::test]
fn the_keys_of_a_view_item_do_nothing_while_the_focus_is_elsewhere(cx: &mut TestAppContext) {
    let mut rig = rig(vec![view_item(None, "recent")], cx);
    let session = rig.host.settings_view_session("recent").expect("open");
    rig.send("recent", update(session.id, 1, Some(tools())));
    rig.cx.simulate_keystrokes("enter down");
    rig.cx.run_until_parked();
    assert!(rig.activations().is_empty());
}

// =========================================================
// The bindings
// =========================================================

#[test]
fn the_view_item_keys_bind_every_move_and_both_run_keys() {
    let bindings = keys().bindings(gpui::OperatingSystem::Mac);
    assert_eq!(bindings.len(), 8);
}
