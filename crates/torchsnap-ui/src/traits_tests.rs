// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::controls::{
    Button, ConfirmButton, CopyButton, FieldFrame, FilterPill, SegmentedControl, Select, Slider,
    Switch,
};
use crate::layout::row::Row;
use crate::layout::sidebar::SidebarItem;

#[derive(Debug, Default, PartialEq)]
struct Probe {
    size: ButtonSize,
}

impl Sizable for Probe {
    fn with_size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
}

#[test]
fn the_default_size_is_regular() {
    assert_eq!(ButtonSize::default(), ButtonSize::Regular);
}

#[test]
fn the_shortcuts_set_their_size() {
    assert_eq!(Probe::default().small().size, ButtonSize::Small);
    assert_eq!(Probe::default().small().regular().size, ButtonSize::Regular);
    assert_eq!(
        Probe::default().with_size(ButtonSize::Small),
        Probe::default().small()
    );
}

/// Compile-time lists: a control that stops implementing its trait
/// stops compiling this test.
fn disableable<T: Disableable>() {}
fn selectable<T: Selectable>() {}
fn sizable<T: Sizable>() {}

#[test]
fn the_controls_implement_the_traits_they_are_listed_for() {
    disableable::<Button>();
    disableable::<ConfirmButton>();
    disableable::<CopyButton>();
    disableable::<crate::controls::drop_zone::DropZone>();
    disableable::<FilterPill>();
    disableable::<SegmentedControl>();
    disableable::<Select>();
    disableable::<Slider>();
    disableable::<Switch>();
    disableable::<Row>();
    selectable::<SidebarItem>();
    sizable::<Button>();
    sizable::<ConfirmButton>();
    sizable::<CopyButton>();
    sizable::<Select>();
    sizable::<FieldFrame>();
}
