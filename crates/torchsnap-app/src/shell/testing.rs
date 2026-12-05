// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checks every window's tests share (architecture section 9.1, items 3
//! to 5): bindings have handlers, a closed window leaks nothing, and Tab
//! walks the controls in order.

use gpui::{FocusHandle, KeyBinding, TestAppContext, VisualTestContext, WeakEntity, Window};

use super::registry;
use super::spec::{OpenRequest, WindowSpec};

/// Every binding in `bindings` has a handler on the path from `focus` to
/// the window root. A binding that needs a state key (such as a filled
/// slot) is checked after the caller put the view in that state.
pub fn assert_bindings_have_handlers(
    window: &Window,
    focus: &FocusHandle,
    bindings: &[KeyBinding],
) {
    for binding in bindings {
        assert!(
            window.is_action_available_in(binding.action(), focus),
            "{} has no handler",
            binding.action().name()
        );
    }
}

/// Opens `W` for `request`, closes it through the registry and asserts
/// that its root view is released. `window_models` runs after the close
/// and asserts the same for each model that lives as long as the window.
pub fn assert_released_after_close<W: WindowSpec>(
    request: OpenRequest,
    cx: &mut TestAppContext,
    window_models: impl FnOnce(),
) {
    let root: WeakEntity<W> = cx.update(|cx| {
        registry::register::<W>(cx);
        registry::open(request, cx).expect("the window opens");
        let handle = registry::window_handle::<W>(cx).expect("the window is open");
        handle
            .entity(cx)
            .expect("the window has a root")
            .downgrade()
    });
    assert!(
        cx.update(|cx| registry::close(W::ID, cx)),
        "the window refused to close"
    );
    cx.run_until_parked();
    root.assert_released();
    window_models();
}

/// The focus handles Tab reaches from the window's current focus: each
/// stop once, until the walk returns to where it began.
pub fn tab_order(window: &mut VisualTestContext, forward: bool) -> Vec<FocusHandle> {
    let mut order = Vec::new();
    loop {
        let focused = window.update(|window, cx| {
            if forward {
                window.focus_next(cx);
            } else {
                window.focus_prev(cx);
            }
            window.focused(cx)
        });
        match focused {
            Some(handle) if !order.contains(&handle) => order.push(handle),
            _ => return order,
        }
    }
}

#[cfg(test)]
mod tests {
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

    #[gpui::test]
    fn a_closed_window_releases_its_root(cx: &mut TestAppContext) {
        let mut checked = false;
        assert_released_after_close::<TwoStops>(OpenRequest::Console, cx, || checked = true);
        assert!(checked);
    }

    #[gpui::test]
    fn tab_walks_the_stops_in_order_and_shift_tab_walks_back(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|window, cx| TwoStops::build((), window, cx));
        let (first, second) =
            view.read_with(cx, |view, _| (view.first.clone(), view.second.clone()));
        assert_eq!(tab_order(cx, true), [first.clone(), second.clone()]);
        assert_eq!(tab_order(cx, false), [second, first]);
    }

    #[gpui::test]
    fn an_action_without_a_handler_is_found(cx: &mut TestAppContext) {
        gpui::actions!(testing, [Unhandled]);
        let (view, cx) = cx.add_window_view(|window, cx| TwoStops::build((), window, cx));
        let focus = view.read_with(cx, |view, _| view.first.clone());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cx.update(|window, _| {
                assert_bindings_have_handlers(
                    window,
                    &focus,
                    &[KeyBinding::new("cmd-j", Unhandled, None)],
                );
            });
        }));
        assert!(result.is_err());
    }
}
