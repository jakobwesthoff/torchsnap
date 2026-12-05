// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
        field_differs: false,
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
            field_differs: false,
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

/// The field shows a preview, or holds a preview the user started editing
/// without a search: Escape puts the user's query back, in every mode and
/// for every way the view came about, and only the next press does what the
/// mode says.
#[test]
fn a_field_that_differs_from_the_search_restores_it_before_the_mode_decides() {
    for mode in EscapeMode::ALL {
        for activation in [Activation::Plain, prefix(), Activation::Action] {
            let state = EscapeState {
                overlay_open: false,
                focus_in_surface: false,
                field_empty: false,
                query_after_prefix: "12*7",
                field_differs: true,
                activation: &activation,
                mode,
            };
            assert_eq!(
                escape_outcome(&state),
                EscapeOutcome::RestoreQuery,
                "{activation:?} in {mode:?}"
            );
        }
    }
}

#[test]
fn an_open_overlay_and_focus_in_the_content_still_come_before_a_restore() {
    let state = |overlay_open, focus_in_surface| EscapeState {
        overlay_open,
        focus_in_surface,
        field_empty: false,
        query_after_prefix: "12*7",
        field_differs: true,
        activation: &Activation::Plain,
        mode: EscapeMode::Prefix,
    };
    assert_eq!(
        escape_outcome(&state(true, false)),
        EscapeOutcome::CloseOverlay
    );
    assert_eq!(
        escape_outcome(&state(false, true)),
        EscapeOutcome::FocusQuery
    );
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
        EscapeOutcome::RestoreQuery,
    ];
    let hints: std::collections::HashSet<&str> = outcomes.into_iter().map(hint).collect();
    assert_eq!(hints.len(), outcomes.len());
}
