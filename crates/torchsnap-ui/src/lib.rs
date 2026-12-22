// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Torchsnap's GPUI components and theme. Imports no other Torchsnap
//! crate but the Markdown parser `torchsnap_markdown` and
//! `torchsnap_ui_kit`, the gadget UI it draws (ADR 0033).
//! Components are controlled, take every user-facing string as a
//! parameter and read colours and sizes from the theme.

pub mod a11y;
pub mod a11y_text;
pub mod actions;
pub mod assets;
pub mod controls;
pub mod flex;
pub mod focus_ring;
pub mod icon;
pub mod image;
pub mod key_table;
pub mod keys;
pub mod layout;
pub mod loading;
pub mod markdown;
pub mod motion;
pub mod overlay;
pub mod prelude;
pub mod primitive;
pub mod released;
pub(crate) mod roving;
pub mod scroll;
mod svg_policy;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod text;
pub mod theme;
pub mod traits;
