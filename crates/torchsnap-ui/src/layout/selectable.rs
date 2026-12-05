// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A wrapper that lets a test find an element by name.

use gpui::{InteractiveElement, IntoElement, ParentElement, div};

/// Wraps `element` in a box that tests find under `selector`
/// (`VisualTestContext::debug_bounds`). GPUI keeps debug selectors out of
/// builds that are not tests, so the wrapper costs a box and nothing else
/// in a shipped app, which is why it is not behind the `test-support`
/// feature.
pub fn selectable(selector: impl Into<String>, element: impl IntoElement) -> impl IntoElement {
    let selector = selector.into();
    div().debug_selector(move || selector).child(element)
}

#[cfg(test)]
#[path = "selectable_tests.rs"]
mod tests;
