// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    App, Context, InteractiveElement, IntoElement, ParentElement, Render, WindowOptions, div,
};

use super::*;
use crate::shell::spec::{Presentation, WindowId};

/// A window with two tab stops.
struct TwoStops {
    first: FocusHandle,
    second: FocusHandle,
}

impl Render for TwoStops {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(div().id("first").track_focus(&self.first))
            .child(div().id("second").track_focus(&self.second))
    }
}

impl WindowSpec for TwoStops {
    const ID: WindowId = WindowId::Console;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Console).then_some(())
    }
    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }
    fn build((): Self::Params, _: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            first: cx.focus_handle().tab_index(1).tab_stop(true),
            second: cx.focus_handle().tab_index(2).tab_stop(true),
        }
    }
    fn reopen(&mut self, (): Self::Params, _: &mut Window, _: &mut Context<Self>) {}
    fn snapshot(&self, _: &App) -> serde_json::Value {
        serde_json::Value::Null
    }
}

thread_local! {
    static TASK_RAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A window whose build leaves a task for a later turn.
struct WithTask;

impl Render for WithTask {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl WindowSpec for WithTask {
    const ID: WindowId = WindowId::Update;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Update).then_some(())
    }
    fn options(_: &Self::Params, _: &App) -> WindowOptions {
        WindowOptions::default()
    }
    fn build((): Self::Params, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.spawn(async |_, _| TASK_RAN.with(|ran| ran.set(true)))
            .detach();
        Self
    }
    fn reopen(&mut self, (): Self::Params, _: &mut Window, _: &mut Context<Self>) {}
    fn snapshot(&self, _: &App) -> serde_json::Value {
        serde_json::Value::Null
    }
}

#[gpui::test]
fn open_returns_with_the_window_open_and_its_tasks_run(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(crate::shell::surface::Surface::gpui());
        registry::register::<WithTask>(cx);
    });
    TASK_RAN.with(|ran| ran.set(false));

    open(OpenRequest::Update, cx).expect("the window opens");

    assert!(cx.update(|cx| registry::is_open(WindowId::Update, cx)));
    assert!(TASK_RAN.with(std::cell::Cell::get));
}

#[gpui::test]
fn a_closed_window_releases_its_root(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    let mut checked = false;
    assert_released_after_close::<TwoStops>(OpenRequest::Console, cx, || checked = true);
    assert!(checked);
}

#[gpui::test]
fn tab_walks_the_stops_in_order_and_shift_tab_walks_back(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| TwoStops::build((), window, cx));
    let (first, second) = view.read_with(cx, |view, _| (view.first.clone(), view.second.clone()));
    assert_eq!(tab_order(cx, true), [first.clone(), second.clone()]);
    assert_eq!(tab_order(cx, false), [second, first]);
}

#[gpui::test]
fn an_action_without_a_handler_is_found(cx: &mut TestAppContext) {
    gpui::actions!(testing, [Unhandled]);
    let (view, cx) = cx.add_window_view(|window, cx| TwoStops::build((), window, cx));
    let focus = view.read_with(cx, |view, _| view.first.clone());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        cx.update(|window, cx| {
            assert_bindings_have_handlers(
                window,
                &focus,
                &[KeyBinding::new("cmd-j", Unhandled, None)],
                cx,
            );
        });
    }));
    assert!(result.is_err());
}
