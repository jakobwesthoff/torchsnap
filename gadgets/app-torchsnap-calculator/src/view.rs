// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The calculator view, the entry view on top of it and what they share
//! with the inline view.

use crate::eval::{Calculation, ResultKind, evaluate};
use crate::history::{
    HISTORY_PAGE, HistoryRow, delete_history_row, load_history_row, read_history,
};
use crate::{CalculatorGadget, copy_method, history_enabled};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::Arc;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::ui::primitives::{
    ActionableProps, DivProps, IconProps, Layout, TabgroupProps, TextProps,
};
use torchsnap_gadget_sdk::ui::tokens::{Align, Axis, Color, IconSize, Step, TextSize, Weight};

/// The key of the current result, in the inline view and in the views.
/// History rows are keyed by their ULID, so it never names one of them.
pub(crate) const RESULT_KEY: &str = "result";

/// Enter and Cmd+C copy a result, wherever it stands.
pub(crate) fn copy_actions<M: Clone>(copy: M) -> Actions<M> {
    Actions::new()
        .primary("Copy to Clipboard", copy.clone())
        .copy(copy)
}

/// The result large over the expression, the answer of
/// the inline view and of the entry view. A comparison's `true` or
/// `false` stands in the accent colour, so it does not read as a number.
pub(crate) fn result_content<M>(calculation: &Calculation) -> ui::Primitive<M> {
    let value_colour = match calculation.kind {
        ResultKind::Boolean => Color::Accent(Step::of(11)),
        ResultKind::Number => Color::Text,
    };
    ui::column(ui::Column {
        gap: 4.0,
        ..ui::Column::new(vec![
            text(
                &calculation.result,
                TextSize::ThreeXl,
                Weight::Semibold,
                value_colour,
            ),
            text(
                &calculation.expression,
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            ),
        ])
    })
}

/// A text the kit has no component for: the answer's lines, the hint and
/// the error.
pub(crate) fn text<M>(
    content: &str,
    size: TextSize,
    weight: Weight,
    color: Color,
) -> ui::Primitive<M> {
    ui::Primitive::from(TextProps {
        text: ui::Block::sanitized(content),
        size,
        weight,
        color,
        ..TextProps::default()
    })
}

// =========================================================
// The calculator view, behind `=`
// =========================================================

/// The messages of both views. A history row's actions mean nothing
/// outside a view, so they are apart from the gadget's `Command`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum CalcMsg {
    Copy(Calculation),
    /// Open one history entry on top of this view.
    ShowEntry(String),
    Remove(String),
    /// Sent with `notify` when the history table changed under a view.
    HistoryChanged,
}

/// Copies and records like the inline in `query`; Enter in a view is the
/// user's, so the launcher closes.
pub(crate) fn copy_from_view(calculation: &Calculation) -> Cmd<CalcMsg> {
    match copy_method(calculation) {
        Ok(()) => Cmd::dismiss(),
        Err(failure) => Cmd::fail(format!("Could not copy the result: {failure}")),
    }
}

pub(crate) struct CalcView {
    pub(crate) query: String,
    /// `None` while the query is empty.
    pub(crate) outcome: Option<Result<Calculation, String>>,
    /// Shared with the list's row source, which builds the rows of the
    /// excerpt from it.
    pub(crate) history: Arc<[ShownRow]>,
    /// The history was on at the last reload; the empty list says why it
    /// is empty.
    pub(crate) history_enabled: bool,
}

impl CalcView {
    /// The SQL query is local and synchronous: it blocks only this
    /// gadget's lane, never the launcher.
    pub(crate) fn reload_history(&mut self) -> Cmd<CalcMsg> {
        self.history_enabled = history_enabled();
        if !self.history_enabled {
            self.history = Arc::default();
            return Cmd::none();
        }
        match read_history(&sql_storage::connection(), HISTORY_PAGE) {
            Ok(rows) => {
                self.history = rows.into_iter().map(ShownRow::of).collect();
                Cmd::none()
            }
            Err(failure) => Cmd::fail(format!("Could not show the history: {failure}")),
        }
    }

    pub(crate) fn take_query(&mut self, query: String) {
        self.outcome = (!query.trim().is_empty()).then(|| evaluate(&query));
        self.query = query;
    }
}

impl View for CalcView {
    const NAME: &'static str = "calc";
    const TITLE: Option<&'static str> = Some("Calculator");
    /// The host reads this through `ui.describe` after `start`, and from
    /// then on routes every query starting with `=` here.
    const PREFIX: Option<&'static str> = Some("=");

    type Context = CalculatorGadget;
    type Msg = CalcMsg;

    /// The host opens the view when `=` is typed, when "Open in
    /// Calculator" asks for it, and again when the user comes back from
    /// the entry view, with the query the field held then.
    fn open(_: &CalculatorGadget, request: OpenRequest) -> Result<(Self, Cmd<CalcMsg>), String> {
        let mut view = CalcView {
            query: String::new(),
            outcome: None,
            history: Arc::default(),
            history_enabled: true,
        };
        view.take_query(request.query);
        let cmd = view.reload_history();
        Ok((view, cmd))
    }

    fn update(&mut self, _: &CalculatorGadget, event: Event<CalcMsg>) -> Cmd<CalcMsg> {
        match event {
            // The history is matched against the query as `view` builds
            // the list, so only the result is computed here.
            Event::Query(query) => {
                self.take_query(query);
                Cmd::none()
            }
            Event::Msg(CalcMsg::Copy(calculation)) => copy_from_view(&calculation),
            // The host remembers this view, its query and the selected
            // row, and opens the entry view on top.
            Event::Msg(CalcMsg::ShowEntry(id)) => {
                Cmd::open_view(ViewRequest::new::<EntryView>().argument(id))
            }
            Event::Msg(CalcMsg::HistoryChanged) => self.reload_history(),
            Event::SettingChanged { key, .. } if key == "history_enabled" => self.reload_history(),
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<CalcMsg> {
        let mut parts = Vec::with_capacity(2);
        // The current result is the first row of the list, so it is
        // selected first and the search field's Return copies it. The
        // hint and an error stand above the list as text, not as stops.
        let mut result_row = None;
        match &self.outcome {
            None => parts.push(hint()),
            Some(Ok(calculation)) => result_row = Some(result_entry(calculation)),
            Some(Err(message)) => parts.push(error_notice(message, &self.query)),
        }

        // The best match first; a blank query keeps the newest first. The
        // matcher reads the whole history; the list's source builds and
        // lights the rows of the matches the excerpt sends.
        let matcher = Arc::new(ui::Matcher::new(&self.query));
        let found: Arc<[ui::Hit]> = matcher
            .rank(&self.history, |shown| {
                matcher.score(&[&shown.expression, &shown.result])
            })
            .into();
        let no_matches = found.is_empty() && !self.history.is_empty();
        let lead = usize::from(result_row.is_some());
        let total = lead + found.len();

        parts.push(if total > 0 {
            let history = Arc::clone(&self.history);
            let rows = ui::RowSource::new(total, move |range: Range<usize>| {
                range
                    .map(|index| match (&result_row, index) {
                        (Some(result), 0) => result.clone(),
                        _ => history_entry(&history[found[index - lead].index], &matcher),
                    })
                    .collect()
            });
            ui::list(ui::List::new("history", "History", rows))
        } else if no_matches {
            ui::empty_state(empty_state("No matches found", None))
        } else {
            ui::empty_state(history_empty(self.history_enabled))
        });
        // The column takes the view's height, so the list at its end takes
        // the room the parts above it leave.
        ui::column(ui::Column {
            fill: true,
            ..ui::Column::new(parts)
        })
    }

    fn subscriptions(&self) -> Vec<Sub<CalcMsg>> {
        vec![Sub::setting("history_enabled")]
    }
}

/// What the view shows behind a bare `=`.
pub(crate) fn hint() -> ui::Primitive<CalcMsg> {
    ui::column(ui::Column {
        padding: ui::Edges::symmetric(16.0, 12.0),
        ..ui::Column::new(vec![text(
            "Type a math expression, such as 2 + 3 * 4 or sqrt(144)",
            TextSize::Sm,
            Weight::Regular,
            Color::TextSecondary,
        )])
    })
}

/// Why `expression` has no value: the evaluator's message over the
/// expression, beside the danger icon.
pub(crate) fn error_notice(message: &str, expression: &str) -> ui::Primitive<CalcMsg> {
    let icon = ui::Primitive::from(IconProps {
        icon: Icon::Hero("exclamation-circle".into()),
        size: IconSize::Md,
        color: Color::Danger(Step::of(9)),
        color_in: Default::default(),
        label: None,
    });
    let texts = ui::column(ui::Column {
        gap: 2.0,
        ..ui::Column::new(vec![
            text(message, TextSize::Base, Weight::Regular, Color::Text),
            text(
                expression,
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            ),
        ])
    });
    ui::Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Start,
            gap: ui::Space::Points(10.0),
            padding: ui::Edges::symmetric(16.0, 12.0).map(ui::Space::Points),
            ..Layout::default()
        },
        children: vec![icon, texts],
        ..DivProps::default()
    })
}

/// The current result above the history: the value over the expression.
pub(crate) fn result_entry(calculation: &Calculation) -> ui::Primitive<CalcMsg> {
    ui::list_entry(ui::ListEntry {
        icon: Some(Icon::Hero("calculator".into())),
        subtitle: Some(ui::Subtitle::Text(calculation.expression.as_str().into())),
        actions: copy_actions(CalcMsg::Copy(calculation.clone())),
        ..ui::ListEntry::new(RESULT_KEY, calculation.result.as_str())
    })
}

/// A history row as the list shows it: the lines the entry draws, which
/// the matcher scores and lights.
pub(crate) struct ShownRow {
    pub(crate) row: HistoryRow,
    pub(crate) expression: ui::Line,
    pub(crate) result: ui::Line,
}

impl ShownRow {
    pub(crate) fn of(row: HistoryRow) -> Self {
        ShownRow {
            expression: ui::Line::sanitized(&row.calculation.expression),
            result: ui::Line::sanitized(&row.calculation.result),
            row,
        }
    }
}

/// Enter and Cmd+C copy a history row; Cmd+Enter opens its entry view.
/// The expression and the result each light the query where it matches
/// them on their own.
pub(crate) fn history_entry(shown: &ShownRow, matcher: &ui::Matcher) -> ui::Primitive<CalcMsg> {
    let row = &shown.row;
    ui::list_entry(ui::ListEntry {
        icon: Some(Icon::Hero("clock".into())),
        subtitle: Some(ui::Subtitle::Text(shown.result.clone())),
        accessories: vec![ui::Accessory::Time {
            unix_seconds: row.computed_at_unix_seconds,
        }],
        actions: copy_actions(CalcMsg::Copy(row.calculation.clone()))
            .secondary("Show Details", CalcMsg::ShowEntry(row.id.clone())),
        title_highlights: matcher.highlights(shown.expression.as_str()),
        subtitle_highlights: matcher.highlights(shown.result.as_str()),
        // Moving onto a row puts its expression in the search field, where
        // it can be edited and calculated again.
        query_preview: Some(shown.expression.clone()),
        ..ui::ListEntry::new(row.id.as_str(), shown.expression.clone())
    })
}

/// An empty state without an icon or an action: text in the list's
/// place.
pub(crate) fn empty_state(title: &str, description: Option<&str>) -> ui::EmptyState<CalcMsg> {
    ui::EmptyState {
        description: description.map(Into::into),
        ..ui::EmptyState::new(title)
    }
}

/// What the empty history list says: where copied results go, or, with
/// the history switched off, why none show and where to turn it on.
pub(crate) fn history_empty(history_enabled: bool) -> ui::EmptyState<CalcMsg> {
    if history_enabled {
        empty_state("No calculations yet", Some("Copied results show up here"))
    } else {
        empty_state(
            "History is off",
            Some("Turn it on in the calculator's settings to keep copied results."),
        )
    }
}

// =========================================================
// The entry view, on top of the calculator view
// =========================================================

/// One past calculation. Escape on an empty field goes back to the
/// calculator view, which the host opens again with its query and
/// selects this entry's row.
pub(crate) struct EntryView {
    /// `None` when the row was deleted between the list and this view.
    pub(crate) entry: Option<HistoryRow>,
}

impl View for EntryView {
    const NAME: &'static str = "entry";

    type Context = CalculatorGadget;
    type Msg = CalcMsg;

    fn open(_: &CalculatorGadget, request: OpenRequest) -> Result<(Self, Cmd<CalcMsg>), String> {
        let id = request.argument.ok_or("no history entry named")?;
        let entry = load_history_row(&sql_storage::connection(), &id)?;
        Ok((EntryView { entry }, Cmd::none()))
    }

    // The field filters nothing here, so `Event::Query` does nothing.
    fn update(&mut self, _: &CalculatorGadget, event: Event<CalcMsg>) -> Cmd<CalcMsg> {
        match event {
            Event::Msg(CalcMsg::Copy(calculation)) => copy_from_view(&calculation),
            // Back to the calculator view, which reads the history again
            // when the host opens it once more. One entry can be copied
            // again, so removing it asks for no confirmation.
            Event::Msg(CalcMsg::Remove(id)) => {
                match delete_history_row(&sql_storage::connection(), &id) {
                    Ok(()) => Cmd::close_view(),
                    Err(failure) => Cmd::fail(format!("Could not remove the entry: {failure}")),
                }
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<CalcMsg> {
        let Some(row) = &self.entry else {
            return ui::empty_state(empty_state(
                "This calculation is no longer in the history",
                None,
            ));
        };
        let calculation = &row.calculation;
        let kind = match calculation.kind {
            ResultKind::Boolean => "Boolean",
            ResultKind::Number => "Number",
        };
        // The result in the card the inline view above the results is
        // drawn in. A lone actionable never takes the search field's
        // Return, the tabgroup around it does, so Enter copies.
        let result = ui::Primitive::from(ActionableProps {
            key: RESULT_KEY.into(),
            label: calculation.result.as_str().into(),
            actions: copy_actions(CalcMsg::Copy(calculation.clone())).delete(Action::labeled(
                "Remove from History",
                CalcMsg::Remove(row.id.clone()),
            )),
            disabled: false,
            query_preview: None,
            child: ui::card(result_content(calculation)),
        });
        let stop = ui::Primitive::from(TabgroupProps {
            key: "entry".into(),
            active: true,
            initial: None,
            child: result,
        });
        let fact = |label: &str, value: ui::FactValue| ui::Fact {
            label: label.into(),
            value,
        };
        let facts = ui::facts(ui::Facts::new(vec![
            fact(
                "Expression",
                ui::FactValue::Text(calculation.expression.as_str().into()),
            ),
            fact("Type", ui::FactValue::Text(kind.into())),
            fact(
                "Calculated",
                ui::FactValue::Time {
                    unix_seconds: row.computed_at_unix_seconds,
                },
            ),
        ]));
        ui::column(ui::Column {
            gap: 12.0,
            ..ui::Column::new(vec![
                stop,
                ui::column(ui::Column {
                    padding: ui::Edges::symmetric(16.0, 0.0),
                    ..ui::Column::new(vec![facts])
                }),
            ])
        })
    }
}
