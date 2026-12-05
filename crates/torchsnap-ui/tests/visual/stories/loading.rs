// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the loading component. A story cannot move the clock, so each
//! one counts its wait as already as old as it names.

use std::time::Duration;

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use super::Story;
use torchsnap_ui::loading::Loading;

pub const STORIES: &[Story] = &[
    Story::new("Loading", "block before the debounce", block_waiting).sized(240.0, 160.0),
    Story::new("Loading", "block shimmering", block_shimmering).sized(240.0, 160.0),
    Story::new("Loading", "ghost before the debounce", ghost_waiting).sized(320.0, 260.0),
    Story::new("Loading", "ghost shimmering", ghost_shimmering).sized(320.0, 260.0),
];

/// 600 ms into the shimmer, past the debounce, so the band shows inside
/// the box.
const MID_SWEEP: Duration = Duration::from_millis(750);

fn framed(content: Loading) -> AnyElement {
    div()
        .w(px(200.))
        .h(px(120.))
        .child(content)
        .into_any_element()
}

fn block_waiting(_: &mut Window, _: &mut App) -> AnyElement {
    framed(Loading::block("story-block-waiting"))
}

fn block_shimmering(_: &mut Window, _: &mut App) -> AnyElement {
    framed(Loading::block("story-block-shimmering").elapsed(MID_SWEEP))
}

fn ghost_waiting(_: &mut Window, _: &mut App) -> AnyElement {
    ghost_frame(Loading::ghost("story-ghost-waiting"))
}

fn ghost_shimmering(_: &mut Window, _: &mut App) -> AnyElement {
    ghost_frame(Loading::ghost("story-ghost-shimmering").elapsed(MID_SWEEP))
}

/// The ghost as a pane has it, inside the pane's padding.
fn ghost_frame(content: Loading) -> AnyElement {
    div()
        .w(px(280.))
        .h(px(220.))
        .p(px(16.))
        .child(content)
        .into_any_element()
}
