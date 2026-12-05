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
/// use torchsnap_ui_kit::Action;
///
/// let _ = Action {
///     label: None,
///     command: 1,
///     destructive: false,
/// };
/// ```
///
/// A field it does not know refuses the action, in a row as in an
/// actionable: a misspelt `destructive` would drop the confirmation.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(
        serialize = "C: serde::Serialize",
        deserialize = "C: serde::Deserialize<'de>"
    )
)]
#[non_exhaustive]
pub struct Action<C> {
    /// What the launcher shows. `None` shows the slot's default label,
    /// which exists for every slot but `primary` and `secondary`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What running the action does.
    pub command: C,
    /// The action cannot be undone. On a result row or a view's stop the
    /// launcher asks the user to confirm it first, when they turned that on
    /// in Settings; a search's inline view drops the flag.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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

    /// An action with its own label, cleaned and cut to a line as
    /// [`Line::sanitized`](crate::text::Line::sanitized) does. A label that
    /// shows nothing is still refused by the host.
    pub fn labeled(label: impl Into<String>, command: C) -> Self {
        Self {
            label: Some(crate::text::Line::sanitized(&label.into()).into_string()),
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

    /// The action with its command turned into another by `convert`.
    pub fn try_map<D, E>(
        &self,
        convert: &mut dyn FnMut(&C) -> Result<D, E>,
    ) -> Result<Action<D>, E> {
        Ok(Action {
            label: self.label.clone(),
            command: convert(&self.command)?,
            destructive: self.destructive,
        })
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

impl Slot {
    /// The slot's name on the wire: the key of its field in [`Actions`].
    pub fn wire_name(self) -> &'static str {
        match self {
            Slot::Primary => "primary",
            Slot::Secondary => "secondary",
            Slot::Copy => "copy",
            Slot::Reveal => "reveal",
            Slot::Delete => "delete",
            Slot::OpenSettings => "open_settings",
        }
    }
}

/// The actions of a row, one optional field per slot. A second call for
/// the same slot replaces the first. A slot it does not know refuses the
/// set, in a row as in an actionable: a misspelt slot would drop its
/// action.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(
        serialize = "C: serde::Serialize",
        deserialize = "C: serde::Deserialize<'de>"
    )
)]
#[non_exhaustive]
pub struct Actions<C> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<Action<C>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary: Option<Action<C>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<Action<C>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal: Option<Action<C>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete: Option<Action<C>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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

    /// The actions with every command turned into another by `convert`.
    /// A command that does not convert fails the whole set and names its
    /// slot.
    pub fn try_map<D, E>(
        &self,
        convert: &mut dyn FnMut(&C) -> Result<D, E>,
    ) -> Result<Actions<D>, (Slot, E)> {
        let mut mapped = Actions::new();
        for (slot, action) in self.iter() {
            let action = action.try_map(convert).map_err(|error| (slot, error))?;
            match slot {
                Slot::Primary => mapped.primary = Some(action),
                Slot::Secondary => mapped.secondary = Some(action),
                Slot::Copy => mapped.copy = Some(action),
                Slot::Reveal => mapped.reveal = Some(action),
                Slot::Delete => mapped.delete = Some(action),
                Slot::OpenSettings => mapped.open_settings = Some(action),
            }
        }
        Ok(mapped)
    }

    /// No slot is filled.
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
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
#[path = "actions_tests.rs"]
mod tests;
