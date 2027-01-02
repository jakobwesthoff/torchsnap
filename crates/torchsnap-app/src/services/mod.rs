// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the app's windows and models use that no window redraws for: state
//! a window observes is a model, in [`crate::models`].
//!
//! [`launcher_jobs`] and [`opener_jobs`] run calls that may block or panic
//! on a pool, and [`app_pool`] hands out the app's pool for blocking calls.
//! [`icons`] decodes result icons, [`gadget_icon`] gadgets' icon
//! files, and [`decode_job`] bounds the wait for a picture. [`interaction`]
//! counts the user's interactions, [`location`] tells roughly where the user
//! is, [`key_source`] feeds the shortcut recorder and [`unseen_messages`]
//! records what a gadget said too late for a window to show.

pub mod app_pool;
pub mod decode_job;
pub mod gadget_icon;
pub mod icons;
pub mod interaction;
pub mod key_source;
pub mod launcher_jobs;
pub mod location;
pub mod opener_jobs;
pub mod unseen_messages;
