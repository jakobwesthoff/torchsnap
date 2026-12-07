// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Controls, one file per control, each re-exported here.

pub mod badge;
pub mod button;
mod check_box;
pub mod confirm_button;
pub mod copy_button;
pub mod disclosure;
pub mod drop_zone;
pub mod error_details;
mod field_box;
pub mod field_frame;
pub mod filter_pill;
pub(crate) mod interaction;
pub(crate) use interaction::Ring;
pub mod key_cap;
pub mod link_button;
pub mod progress_bar;
pub mod segmented_control;
pub mod select;
pub mod shortcut_combo;
pub mod shortcut_keys;
pub mod shortcut_recorder;
pub mod slider;
pub mod switch;
#[cfg(test)]
pub(crate) mod testing;

pub use badge::Badge;
pub use button::Button;
pub use confirm_button::ConfirmButton;
pub use copy_button::CopyButton;
pub use error_details::ErrorDetails;
pub use field_frame::FieldFrame;
pub use filter_pill::FilterPill;
pub use key_cap::KeyCap;
pub use link_button::LinkButton;
pub use progress_bar::ProgressBar;
pub use segmented_control::{SegmentOption, SegmentedControl};
pub use select::{Select, SelectOption};
pub use shortcut_keys::ShortcutKeys;
pub use slider::Slider;
pub use switch::Switch;
