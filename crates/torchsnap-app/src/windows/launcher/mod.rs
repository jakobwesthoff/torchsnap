// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher: the window that takes what the user types and shows what
//! answers it. [`view`] holds the view. This file holds the sizes of the
//! card and its window and what several files of the folder share.

use std::sync::Arc;

use gpui::{App, WeakEntity};
use torchsnap_ui::layout::SearchRow;

use crate::components::ResultRow;
use crate::ports::launcher::InlineView;
use crate::windows::launcher::components::LauncherFooter;
use results::PAGE_SIZE;

mod announce;
mod components;
mod confirm;
mod escape;
mod gadget_effects;
mod gadget_view;
mod icon_cache;
mod keys;
pub mod lifecycle;
mod mascot_lifecycle;
pub mod placement;
pub mod results;
mod run_action;
#[cfg(test)]
mod screenshots;
pub mod slots;
mod snow;
mod view;
mod window;

pub use gadget_effects::carry_out as carry_out_requests;
pub use gadget_view::stack::show_with_view;
pub(crate) use keys::DETAIL_OVERFLOW;
pub use keys::bindings;
pub use lifecycle::init;
pub use view::Launcher;

// =========================================================
// Geometry
// =========================================================

pub const CARD_WIDTH: f32 = 680.0;

/// Room beside and below the card for its shadow.
const SHADOW_PADDING: f32 = 64.0;

pub const WINDOW_WIDTH: f32 = CARD_WIDTH + 2.0 * SHADOW_PADDING;

/// Headroom above the card for the 192 px mascot whose feet reach 10.1 px
/// into the card, and 16 px of air above it for the snow on its head.
pub const CARD_TOP_OFFSET: f32 = 192.0 - 10.1 + 16.0;

/// A card with `rows` result rows, a footer and a notice of `notice`
/// points. The footer is one line high whatever its hints.
fn full_page_card(notice: f32, rows: usize) -> f32 {
    SearchRow::HEIGHT + notice + 1.0 + rows as f32 * ResultRow::HEIGHT + LauncherFooter::HEIGHT
}

/// The window's height before it is placed on a screen: room for a card
/// with a full page of rows, which is the size of ADR 11.
fn unplaced_window_height() -> f32 {
    CARD_TOP_OFFSET + full_page_card(0.0, PAGE_SIZE) + SHADOW_PADDING
}

// =========================================================
// State
// =========================================================

/// What the footer says when a key press meant for a row or an inline
/// view that changed under the selection was dropped.
const CHANGED_NOTICE: &str = "Changed, press again";

/// How long a row or inline view that changed under the selection is not
/// run. A key press that was meant for what was there before lands
/// within this time.
const CHANGE_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// The inline view on screen. A new query keeps the previous query's view
/// until the new search names its own or ends, so typing does not flash
/// the frame away; until then the view is `stale` and cannot be selected
/// or run.
struct ShownInline {
    view: Arc<InlineView>,
    /// What the renderer draws of the view (`inline_view::tree`), built
    /// once and shared with each frame, so drawing does not copy the
    /// content.
    tree: Arc<torchsnap_ui_kit::Primitive<String>>,
    /// The picture icons of the content with the sides they are drawn at,
    /// walked once for the frames that draw it.
    icons: Arc<[(torchsnap_ui_kit::Icon, f32)]>,
    stale: bool,
}

/// Where the selection is: on the inline view, or on the row
/// `ListState::selected` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Inline,
    Row,
}

/// How the footer's line asks for attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FooterLevel {
    /// Something did not work.
    Error,
    /// The user has to do something again.
    Warning,
}

/// The line the footer shows in place of the hints, until the next key.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FooterLine {
    level: FooterLevel,
    text: String,
}

impl FooterLine {
    fn error(text: impl Into<String>) -> Self {
        Self {
            level: FooterLevel::Error,
            text: text.into(),
        }
    }

    fn warning(text: impl Into<String>) -> Self {
        Self {
            level: FooterLevel::Warning,
            text: text.into(),
        }
    }

    /// A gadget's trouble or message, headed by the gadget's `name`.
    fn from_gadget(name: &str, text: &str) -> Self {
        Self::error(format!("{name}: {text}"))
    }
}

/// Redraws the launcher once the frame being drawn is over. GPUI drops a
/// notify made during a draw.
fn notify_after_draw(launcher: WeakEntity<Launcher>, cx: &mut App) {
    cx.defer(move |cx| {
        torchsnap_ui::released::ignore_released(launcher.update(cx, |_, cx| cx.notify()));
    });
}
