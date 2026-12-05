// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The owner of a tree that only shows. See [`TreeElement::inert`](super::TreeElement::inert).

use std::sync::Arc;

use gpui::{App, Pixels, Point, Window};
use torchsnap_markdown::Document;
use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::text::Block;
use torchsnap_ui_kit::{Action, Icon, Slot};

use super::{ActionableState, Picture, TreeOwner};
use crate::controls::time_label::{Now, SystemClock, TimeSource as _};

/// A tree owner that runs, selects, loads and opens nothing.
pub(super) struct Inert;

impl<A> TreeOwner<A> for Inert {
    fn run(&self, _: &str, _: Slot, _: &Action<A>, _: &mut Window, _: &mut App) {}

    fn dismiss(&self, _: &str, _: &A, _: &mut Window, _: &mut App) {}

    fn actionable_state(&self, _: &str) -> ActionableState {
        ActionableState::default()
    }

    fn selected_index(&self, _: &str) -> Option<u32> {
        None
    }

    // The owner loads no pictures, so each one in the tree stays away.
    fn image(&self, _: &str, _: &ImageSource) -> Picture {
        Picture::Failed
    }

    fn icon_image(&self, _: &Icon, _: f32) -> Picture {
        Picture::Failed
    }

    // A tree that comes without its markdown parsed gets it parsed here,
    // so its text shows.
    fn document(&self, _: &str, source: &Block) -> Option<Arc<Document>> {
        Some(Arc::new(torchsnap_markdown::parse(source)))
    }

    fn open_link(&self, _: &str, _: usize, _: &str, _: &mut Window, _: &mut App) {}

    fn pointed(&self, _: &str, _: Point<Pixels>, _: &mut Window, _: &mut App) {}

    fn now(&self) -> Now {
        SystemClock.now()
    }
}

#[cfg(test)]
#[path = "inert_tests.rs"]
mod tests;
