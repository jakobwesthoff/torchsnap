// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What Escape does. One function decides, and the footer's Escape hint
//! comes from the same function, so the hint always says what the key
//! will do. A gadget never hears Escape and cannot hold it back. The
//! user's Escape setting picks one of three tables.

pub(super) use torchsnap_core::settings::keys::EscapeMode;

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
}

/// The first of these that applies: an open overlay closes, focus inside
/// the content goes back to the field, then the mode's table decides.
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(mode: EscapeMode, field: &str, activation: &Activation) -> EscapeOutcome {
        let after = match activation {
            Activation::Prefix { prefix } => field.strip_prefix(prefix.as_str()).unwrap_or(field),
            _ => field,
        };
        escape_outcome(&EscapeState {
            overlay_open: false,
            focus_in_surface: false,
            field_empty: field.is_empty(),
            query_after_prefix: after,
            activation,
            mode,
        })
    }

    fn prefix() -> Activation {
        Activation::Prefix { prefix: "=".into() }
    }

    /// One case per cell of each mode's table: a field with text after the
    /// prefix, a bare prefix where there is one, and an empty field.
    #[test]
    fn each_state_of_each_mode_does_what_its_cell_says() {
        use EscapeOutcome::{Back, ClearQuery, Dismiss, RemovePrefix};
        // (activation, field, Clear, Prefix, Close)
        let cells = [
            (Activation::Plain, "2+2", ClearQuery, ClearQuery, Dismiss),
            (Activation::Plain, "", Dismiss, Dismiss, Dismiss),
            (prefix(), "=2", ClearQuery, ClearQuery, Dismiss),
            (prefix(), "=", ClearQuery, RemovePrefix, Dismiss),
            (prefix(), "", Dismiss, RemovePrefix, Dismiss),
            (Activation::Action, "2", ClearQuery, ClearQuery, Dismiss),
            (Activation::Action, "", Back, Back, Dismiss),
            (Activation::Shortcut, "2", ClearQuery, ClearQuery, Dismiss),
            (Activation::Shortcut, "", Dismiss, Dismiss, Dismiss),
            (Activation::FromView, "2", ClearQuery, ClearQuery, Dismiss),
            (Activation::FromView, "", Back, Back, Dismiss),
        ];
        for (activation, field, clear, by_prefix, close) in cells {
            for (mode, expected) in [
                (EscapeMode::Clear, clear),
                (EscapeMode::Prefix, by_prefix),
                (EscapeMode::Close, close),
            ] {
                assert_eq!(
                    outcome(mode, field, &activation),
                    expected,
                    "{activation:?} with {field:?} in {mode:?}"
                );
            }
        }
    }

    #[test]
    fn an_open_overlay_closes_first_and_focus_in_the_content_goes_home_next_in_every_mode() {
        for mode in EscapeMode::ALL {
            let open = EscapeState {
                overlay_open: true,
                focus_in_surface: true,
                field_empty: false,
                query_after_prefix: "2",
                activation: &Activation::Plain,
                mode,
            };
            assert_eq!(escape_outcome(&open), EscapeOutcome::CloseOverlay);
            let focused = EscapeState {
                overlay_open: false,
                ..open
            };
            assert_eq!(escape_outcome(&focused), EscapeOutcome::FocusQuery);
        }
    }

    #[test]
    fn every_outcome_has_its_own_hint() {
        let outcomes = [
            EscapeOutcome::CloseOverlay,
            EscapeOutcome::FocusQuery,
            EscapeOutcome::ClearQuery,
            EscapeOutcome::Dismiss,
            EscapeOutcome::RemovePrefix,
            EscapeOutcome::Back,
        ];
        let hints: std::collections::HashSet<&str> = outcomes.into_iter().map(hint).collect();
        assert_eq!(hints.len(), outcomes.len());
    }
}
