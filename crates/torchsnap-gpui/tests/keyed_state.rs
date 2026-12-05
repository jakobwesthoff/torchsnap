// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Probe for `Window::use_keyed_state`: which lifetime does state created
//! under an element id have? The rewrite's components rely on the answers
//! pinned down here.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{
    Context, IntoElement, ParentElement, Render, TestAppContext, VisualTestContext, Window, div,
};

/// State under test. Each instance takes a fresh `serial` and bumps the
/// shared drop counter when it goes away, so tests can tell "same
/// instance" from "equal value" and see when an instance dies.
struct Slot {
    serial: usize,
    drops: Arc<AtomicUsize>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

/// Renders one keyed slot per frame and records which instance it got.
struct Host {
    key: &'static str,
    created: Arc<AtomicUsize>,
    drops: Arc<AtomicUsize>,
    /// `serial` of the slot seen by the latest render.
    seen: Option<usize>,
    renders: usize,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let created = self.created.clone();
        let drops = self.drops.clone();
        let slot = window.use_keyed_state(self.key, cx, move |_, _| Slot {
            serial: created.fetch_add(1, Ordering::SeqCst),
            drops,
        });
        self.seen = Some(slot.read(cx).serial);
        self.renders += 1;
        div().child("host")
    }
}

fn host(cx: &mut TestAppContext) -> (gpui::Entity<Host>, &mut VisualTestContext) {
    let created = Arc::new(AtomicUsize::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    cx.add_window_view(|_, _| Host {
        key: "first",
        created,
        drops,
        seen: None,
        renders: 0,
    })
}

/// Notifies the host and lets the window draw the resulting frame.
fn redraw(host: &gpui::Entity<Host>, cx: &mut VisualTestContext) {
    let before = host.read_with(cx, |host, _| host.renders);
    host.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let after = host.read_with(cx, |host, _| host.renders);
    assert!(after > before, "notify must lead to a new draw");
}

#[gpui::test]
fn state_survives_frames_under_the_same_id(cx: &mut TestAppContext) {
    let (host, cx) = host(cx);
    let first = host.read_with(cx, |host, _| host.seen).expect("drew once");

    for _ in 0..4 {
        redraw(&host, cx);
        let seen = host.read_with(cx, |host, _| host.seen).expect("drew again");
        assert_eq!(seen, first, "same id keeps the same instance");
    }
    host.read_with(cx, |host, _| {
        assert_eq!(host.created.load(Ordering::SeqCst), 1, "init ran once");
        assert_eq!(host.drops.load(Ordering::SeqCst), 0, "nothing was dropped");
    });
}

#[gpui::test]
fn a_changed_id_yields_fresh_state_and_drops_the_old(cx: &mut TestAppContext) {
    let (host, cx) = host(cx);
    let first = host.read_with(cx, |host, _| host.seen).expect("drew once");

    host.update(cx, |host, _| host.key = "second");
    redraw(&host, cx);
    let second = host.read_with(cx, |host, _| host.seen).expect("drew again");
    assert_ne!(second, first, "a new id builds new state");

    // The old state is only released once a frame that never touches it
    // has been drawn, so give the window a few frames.
    for _ in 0..3 {
        redraw(&host, cx);
    }
    host.read_with(cx, |host, _| {
        assert_eq!(host.created.load(Ordering::SeqCst), 2);
        assert_eq!(host.drops.load(Ordering::SeqCst), 1, "old state dropped");
        assert_eq!(host.seen, Some(second), "new state stays stable");
    });

    // Going back to the first id does not resurrect the dropped state.
    host.update(cx, |host, _| host.key = "first");
    redraw(&host, cx);
    let third = host.read_with(cx, |host, _| host.seen).expect("drew again");
    assert_ne!(third, first);
    assert_ne!(third, second);
}
