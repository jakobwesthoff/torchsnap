// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checks every window's tests share (architecture section 9.1, items 3
//! to 5): bindings have handlers, a closed window leaks nothing, and Tab
//! walks the controls in order.

use gpui::{App, FocusHandle, KeyBinding, TestAppContext, VisualTestContext, WeakEntity, Window};

use super::registry;
use super::spec::{OpenRequest, ShellError, WindowSpec};

/// Every binding in `bindings` has a handler on the path from `focus` to
/// the window root. A binding that needs a state key (such as a filled
/// slot) is checked after the caller put the view in that state.
pub fn assert_bindings_have_handlers(
    window: &Window,
    focus: &FocusHandle,
    bindings: &[KeyBinding],
    cx: &App,
) {
    for binding in bindings {
        assert!(
            window.is_action_available_in(binding.action(), focus, cx),
            "{} has no handler",
            binding.action().name()
        );
    }
}

/// Opens the window `request` names through [`registry::open`] and runs
/// the executor until it is parked, so the window exists and its show has
/// run when the test goes on. Returns what `registry::open` returned.
pub fn open(request: OpenRequest, cx: &mut TestAppContext) -> Result<(), ShellError> {
    let result = cx.update(|cx| registry::open(request, cx));
    cx.run_until_parked();
    result
}

/// Opens `W` for `request`, closes it through the registry and asserts
/// that its root view is released. `window_models` runs after the close
/// and asserts the same for each model that lives as long as the window.
pub fn assert_released_after_close<W: WindowSpec>(
    request: OpenRequest,
    cx: &mut TestAppContext,
    window_models: impl FnOnce(),
) {
    cx.update(registry::register::<W>);
    open(request, cx).expect("the window opens");
    let root: WeakEntity<W> = cx.update(|cx| {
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
#[path = "testing_tests.rs"]
mod tests;
