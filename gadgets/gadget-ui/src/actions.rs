// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

/// One action on a row.
///
/// Fields can be added, so build one with [`Action::new`] or
/// [`Action::labeled`]; a struct literal outside this crate does not
/// compile:
///
/// ```compile_fail
/// use torchsnap_gadget_ui::Action;
///
/// let _ = Action {
///     label: None,
///     command: 1,
///     destructive: false,
/// };
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Action<C> {
    /// What the launcher shows. `None` shows the slot's default label,
    /// which exists for every slot but `primary` and `secondary`.
    pub label: Option<String>,
    /// What running the action does.
    pub command: C,
    /// The action cannot be undone. On a result row or a view's stop the
    /// launcher asks the user to confirm it first, when they turned that on
    /// in Settings; a search's inline view drops the flag.
    pub destructive: bool,
}

impl<C> Action<C> {
    /// An action shown with its slot's default label.
    pub fn new(command: C) -> Self {
        Self {
            label: None,
            command,
            destructive: false,
        }
    }

    /// An action with its own label.
    pub fn labeled(label: impl Into<String>, command: C) -> Self {
        Self {
            label: Some(label.into()),
            command,
            destructive: false,
        }
    }

    /// Ask the host for a confirmation before the action runs, for an
    /// action that deletes or cannot be undone.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
}

// A bare message is an action with the slot's default label.
impl<C> From<C> for Action<C> {
    fn from(command: C) -> Self {
        Action::new(command)
    }
}

/// The slots of [`Actions`], in the order the launcher lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Slot {
    Primary,
    Secondary,
    Copy,
    Reveal,
    Delete,
    OpenSettings,
}

/// The actions of a row, one optional field per slot. A second call for
/// the same slot replaces the first.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Actions<C> {
    pub primary: Option<Action<C>>,
    pub secondary: Option<Action<C>>,
    pub copy: Option<Action<C>>,
    pub reveal: Option<Action<C>>,
    pub delete: Option<Action<C>>,
    pub open_settings: Option<Action<C>>,
}

// Written out instead of derived: the derive would require
// `C: Default`, and an empty slot set needs no command at all.
impl<C> Default for Actions<C> {
    fn default() -> Self {
        Self {
            primary: None,
            secondary: None,
            copy: None,
            reveal: None,
            delete: None,
            open_settings: None,
        }
    }
}

impl<C> Actions<C> {
    pub fn new() -> Self {
        Self::default()
    }

    /// The Enter action. The launcher has no default label for it.
    pub fn primary(mut self, label: impl Into<String>, command: C) -> Self {
        self.primary = Some(Action::labeled(label, command));
        self
    }

    /// The Cmd+Enter action. The launcher has no default label for it.
    pub fn secondary(mut self, label: impl Into<String>, command: C) -> Self {
        self.secondary = Some(Action::labeled(label, command));
        self
    }

    pub fn copy(mut self, action: impl Into<Action<C>>) -> Self {
        self.copy = Some(action.into());
        self
    }

    pub fn reveal(mut self, action: impl Into<Action<C>>) -> Self {
        self.reveal = Some(action.into());
        self
    }

    pub fn delete(mut self, action: impl Into<Action<C>>) -> Self {
        self.delete = Some(action.into());
        self
    }

    pub fn open_settings(mut self, action: impl Into<Action<C>>) -> Self {
        self.open_settings = Some(action.into());
        self
    }

    /// The filled slots, in [`Slot`] order.
    pub fn iter(&self) -> impl Iterator<Item = (Slot, &Action<C>)> {
        [
            (Slot::Primary, &self.primary),
            (Slot::Secondary, &self.secondary),
            (Slot::Copy, &self.copy),
            (Slot::Reveal, &self.reveal),
            (Slot::Delete, &self.delete),
            (Slot::OpenSettings, &self.open_settings),
        ]
        .into_iter()
        .filter_map(|(slot, action)| action.as_ref().map(|action| (slot, action)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_message_is_an_action_with_the_default_label() {
        let action: Action<&str> = "copy-url".into();
        assert_eq!(action, Action::new("copy-url"));
        assert_eq!(action.label, None);
    }

    #[test]
    fn labeled_sets_the_label() {
        assert_eq!(
            Action::labeled("Copy URL", 1).label.as_deref(),
            Some("Copy URL")
        );
    }

    #[test]
    fn iter_lists_filled_slots_in_slot_order() {
        let actions = Actions::new()
            .open_settings(5)
            .copy(Action::labeled("Copy", 3))
            .primary("Open", 1)
            .delete(4)
            .secondary("More", 2)
            .reveal(Action::new(6));
        let slots: Vec<(Slot, i32)> = actions
            .iter()
            .map(|(slot, action)| (slot, action.command))
            .collect();
        assert_eq!(
            slots,
            [
                (Slot::Primary, 1),
                (Slot::Secondary, 2),
                (Slot::Copy, 3),
                (Slot::Reveal, 6),
                (Slot::Delete, 4),
                (Slot::OpenSettings, 5),
            ]
        );
    }

    #[test]
    fn a_second_call_replaces_the_first() {
        let actions = Actions::new().primary("A", 1).primary("B", 2);
        assert_eq!(actions.primary, Some(Action::labeled("B", 2)));
    }

    #[test]
    fn an_empty_set_needs_no_default_command() {
        struct NoDefault;
        let actions: Actions<NoDefault> = Actions::new();
        assert_eq!(actions.iter().count(), 0);
    }
}
