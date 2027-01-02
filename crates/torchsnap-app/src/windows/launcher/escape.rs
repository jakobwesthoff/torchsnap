// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What Escape does. One function decides, and the footer's Escape hint
//! comes from the same function, so the hint always says what the key
//! will do. A gadget never hears Escape. A dialog it draws takes the key
//! first, so a gadget that draws its dialog in every tree keeps Escape at
//! "close the dialog"; a click outside the card and the launcher's
//! shortcut still close the launcher. The user's Escape setting picks one
//! of three tables.

pub(super) use torchsnap_base::settings::keys::EscapeMode;

/// How what the launcher shows came about, which decides where Escape
/// leads once the query is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Activation {
    /// The plain result list.
    Plain,
    /// A typed prefix: the rows of a gadget's search or a gadget's view.
    Prefix { prefix: String },
    /// A view an action of the result list opened.
    Action,
    /// A view a global shortcut opened.
    Shortcut,
    /// A view another view opened.
    FromView,
}

/// What Escape looks at.
#[derive(Debug, Clone, Copy)]
pub(super) struct EscapeState<'a> {
    /// A host overlay is open in the well, such as a confirmation.
    pub(super) overlay_open: bool,
    /// Focus is inside the gadget's content rather than in the field.
    pub(super) focus_in_surface: bool,
    /// The field holds no text, a prefix included.
    pub(super) field_empty: bool,
    /// The field's text after the prefix, or all of it without one.
    pub(super) query_after_prefix: &'a str,
    /// The field shows a preview of the selected entry, or holds a preview
    /// the user began to edit, so its text is not the search the view
    /// shows.
    pub(super) field_differs: bool,
    pub(super) activation: &'a Activation,
    pub(super) mode: EscapeMode,
}

/// What Escape does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EscapeOutcome {
    CloseOverlay,
    FocusQuery,
    ClearQuery,
    Dismiss,
    RemovePrefix,
    /// One level back on the view stack.
    Back,
    /// The field shows the user's own query again.
    RestoreQuery,
}

/// The first of these that applies: an open overlay closes, focus inside
/// the content goes back to the field, a field that differs from the
/// search gets it back, then the mode's table decides.
/// [`EscapeOutcome::ClearQuery`] keeps a prefix only in
/// [`EscapeMode::Prefix`].
pub(super) fn escape_outcome(state: &EscapeState<'_>) -> EscapeOutcome {
    if state.overlay_open {
        return EscapeOutcome::CloseOverlay;
    }
    // Focus inside gadget content first goes home, so the next press means
    // the same wherever the user started.
    if state.focus_in_surface {
        return EscapeOutcome::FocusQuery;
    }
    // The user's search comes back before the mode's steps start.
    if state.field_differs {
        return EscapeOutcome::RestoreQuery;
    }
    match state.mode {
        EscapeMode::Close => EscapeOutcome::Dismiss,
        EscapeMode::Clear if !state.field_empty => EscapeOutcome::ClearQuery,
        EscapeMode::Clear => back_or_dismiss(state.activation),
        EscapeMode::Prefix if !state.query_after_prefix.is_empty() => EscapeOutcome::ClearQuery,
        EscapeMode::Prefix => match state.activation {
            Activation::Prefix { .. } => EscapeOutcome::RemovePrefix,
            other => back_or_dismiss(other),
        },
    }
}

/// An empty field: a view on the stack goes one level down, where an
/// action-opened view finds the result list and a view-opened view the
/// view that opened it; anything else closes the launcher.
fn back_or_dismiss(activation: &Activation) -> EscapeOutcome {
    match activation {
        Activation::Action | Activation::FromView => EscapeOutcome::Back,
        Activation::Plain | Activation::Prefix { .. } | Activation::Shortcut => {
            EscapeOutcome::Dismiss
        }
    }
}

/// The footer's words for Escape.
pub(super) fn hint(outcome: EscapeOutcome) -> &'static str {
    match outcome {
        EscapeOutcome::CloseOverlay => "Cancel",
        EscapeOutcome::FocusQuery => "Back to search",
        EscapeOutcome::ClearQuery => "Clear",
        EscapeOutcome::Dismiss => "Close",
        EscapeOutcome::RemovePrefix => "Remove prefix",
        EscapeOutcome::Back => "Back",
        EscapeOutcome::RestoreQuery => "Show search",
    }
}

#[cfg(test)]
#[path = "escape_tests.rs"]
mod tests;
