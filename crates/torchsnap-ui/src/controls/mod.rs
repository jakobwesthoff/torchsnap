// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Controls, one file per control, each re-exported here by its owner.
//!
//! TODO: F3a, F3b and each control's owner fills this module.

pub mod badge;
pub mod button;
pub mod checkbox;
pub mod confirm_button;
pub mod copy_button;
pub mod disclosure;
pub mod drop_zone;
pub mod error_details;
pub mod filter_pill;
mod interaction;
pub(crate) use interaction::Ring;
pub mod key_cap;
pub mod progress_bar;
pub mod segmented_control;
pub mod select;
pub mod shortcut_combo;
pub mod shortcut_keys;
pub mod shortcut_recorder;
pub mod slider;
pub mod switch;
pub mod tag;
#[cfg(test)]
pub(crate) mod testing;
pub mod time_label;

pub use badge::{Badge, Tone};
pub use button::{Button, ButtonVariant};
pub use checkbox::Checkbox;
pub use confirm_button::ConfirmButton;
pub use copy_button::CopyButton;
pub use error_details::ErrorDetails;
pub use filter_pill::FilterPill;
pub use key_cap::KeyCap;
pub use progress_bar::ProgressBar;
pub use segmented_control::{SegmentOption, SegmentedControl};
pub use select::{Select, SelectOption};
pub use shortcut_keys::ShortcutKeys;
pub use slider::Slider;
pub use switch::Switch;
pub use tag::Tag;
