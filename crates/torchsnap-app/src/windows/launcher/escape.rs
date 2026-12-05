// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What Escape does. One function decides, and the footer's Escape hint
//! comes from the same function, so the hint always says what the key
//! will do. A gadget never hears Escape and cannot hold it back.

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
    /// The field's text after the prefix, or all of it without one.
    pub(super) query_after_prefix: &'a str,
    pub(super) activation: &'a Activation,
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
/// the content goes back to the field, a query clears, then the
/// activation decides.
pub(super) fn escape_outcome(state: &EscapeState<'_>) -> EscapeOutcome {
    if state.overlay_open {
        return EscapeOutcome::CloseOverlay;
    }
    // Focus inside gadget content first goes home, so the next press means
    // the same wherever the user started.
    if state.focus_in_surface {
        return EscapeOutcome::FocusQuery;
    }
    if !state.query_after_prefix.is_empty() {
        return EscapeOutcome::ClearQuery;
    }
    match state.activation {
        Activation::Plain | Activation::Shortcut => EscapeOutcome::Dismiss,
        Activation::Prefix { .. } => EscapeOutcome::RemovePrefix,
        // Both go one level down the stack: an action-opened view's level
        // below is the result list, a view-opened view's the view that
        // opened it.
        Activation::Action | Activation::FromView => EscapeOutcome::Back,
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

    fn outcome(query: &str, activation: &Activation) -> EscapeOutcome {
        escape_outcome(&EscapeState {
            overlay_open: false,
            focus_in_surface: false,
            query_after_prefix: query,
            activation,
        })
    }

    fn prefix() -> Activation {
        Activation::Prefix { prefix: "=".into() }
    }

    /// One case per cell of the table: each state with a query and
    /// without one.
    #[test]
    fn each_state_of_the_table_does_what_its_cell_says() {
        let cells = [
            (
                Activation::Plain,
                EscapeOutcome::ClearQuery,
                EscapeOutcome::Dismiss,
            ),
            (
                prefix(),
                EscapeOutcome::ClearQuery,
                EscapeOutcome::RemovePrefix,
            ),
            (
                Activation::Action,
                EscapeOutcome::ClearQuery,
                EscapeOutcome::Back,
            ),
            (
                Activation::Shortcut,
                EscapeOutcome::ClearQuery,
                EscapeOutcome::Dismiss,
            ),
            (
                Activation::FromView,
                EscapeOutcome::ClearQuery,
                EscapeOutcome::Back,
            ),
        ];
        for (activation, with_query, empty) in cells {
            assert_eq!(
                outcome("2+2", &activation),
                with_query,
                "{activation:?} with a query"
            );
            assert_eq!(
                outcome("", &activation),
                empty,
                "{activation:?} without one"
            );
        }
    }

    #[test]
    fn an_open_overlay_closes_first_and_focus_in_the_content_goes_home_next() {
        let open = EscapeState {
            overlay_open: true,
            focus_in_surface: true,
            query_after_prefix: "2",
            activation: &Activation::Plain,
        };
        assert_eq!(escape_outcome(&open), EscapeOutcome::CloseOverlay);
        let focused = EscapeState {
            overlay_open: false,
            ..open
        };
        assert_eq!(escape_outcome(&focused), EscapeOutcome::FocusQuery);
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
