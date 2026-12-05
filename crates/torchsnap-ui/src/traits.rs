// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The states several controls share, each spelled one way on every
//! control that has it. The controls offer these builders only through
//! the traits, which the crate's `prelude` brings into scope.
//!
//! The method names and signatures follow `component_traits.rs` and
//! `sizing.rs` of `gpui-base` and `gpui-component` 0.8.1 (Apache-2.0, see
//! `THIRD-PARTY-NOTICES`). The documentation text and the type set are
//! original.

/// A control that can be disabled. A disabled control takes no focus and
/// runs no handler, and tells assistive technology so.
pub trait Disableable: Sized {
    #[must_use]
    fn disabled(self, disabled: bool) -> Self;
}

/// An item that is the current choice of its list: the open page of a
/// sidebar, the highlighted row of a result list.
pub trait Selectable: Sized {
    #[must_use]
    fn selected(self, selected: bool) -> Self;

    fn is_selected(&self) -> bool;
}

/// The size classes of a control. A control draws each class at a fixed
/// size of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlSize {
    #[default]
    Regular,
    Small,
}

/// A control that comes in the sizes of [`ControlSize`].
pub trait Sizable: Sized {
    #[must_use]
    fn with_size(self, size: ControlSize) -> Self;

    #[must_use]
    fn regular(self) -> Self {
        self.with_size(ControlSize::Regular)
    }

    #[must_use]
    fn small(self) -> Self {
        self.with_size(ControlSize::Small)
    }
}

#[cfg(test)]
#[path = "traits_tests.rs"]
mod tests;
