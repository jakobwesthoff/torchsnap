// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card a gadget's own view shows for a job.

use torchsnap_gadget_ui::ui;

use super::{EndReason, JobStatus, Phase, Progress};

/// A card for `status`: the kit's progress bar and a line of text, and on a
/// failed or interrupted job the reason and a Retry button that sends
/// `retry`.
///
/// - A running job shows the bar filled to `done` of `total` when the total
///   is known, and a bar that slides when it is not, with its detail as
///   the line.
/// - A job being undone shows a sliding bar and the cause.
/// - A finished job shows a full bar and its detail, or "Done".
/// - A cancelled job shows "Cancelled" alone.
///
/// The card is a tree of the kit's components, so it fits any view that
/// has room for a column.
pub fn progress_card<A>(status: &JobStatus, retry: A) -> ui::Primitive<A> {
    let progress = &status.progress;
    let (bar, line, retry_button) = match &status.phase {
        Phase::Running => (Some(running_bar(progress)), running_line(progress), false),
        Phase::CleaningUp(reason) => (
            Some(ui::progress(None, None)),
            match reason {
                EndReason::Cancelled => "Cancelling".to_owned(),
                EndReason::Failed(_) => "Cleaning up after a failure".to_owned(),
                EndReason::Interrupted { .. } => "Cleaning up after an interruption".to_owned(),
            },
            false,
        ),
        Phase::Done => (
            Some(ui::progress(None, Some(1.0))),
            progress.detail.clone().unwrap_or_else(|| "Done".to_owned()),
            false,
        ),
        Phase::Ended(EndReason::Cancelled) => (None, "Cancelled".to_owned(), false),
        Phase::Ended(EndReason::Failed(reason)) => (None, format!("Failed: {reason}"), true),
        Phase::Ended(EndReason::Interrupted { attempts }) => {
            (None, format!("Interrupted after {attempts} attempts"), true)
        }
    };
    let mut children: Vec<ui::Primitive<A>> = bar.into_iter().collect();
    children.push(ui::status_line(ui::Line::sanitized(&line)));
    if retry_button {
        children.push(ui::button(ui::Button::new(
            "retry",
            "Retry",
            ui::Actions::new().primary("Retry", retry),
        )));
    }
    ui::column(ui::Column {
        gap: 8.0,
        ..ui::Column::new(children)
    })
}

/// The bar of a running job: a share when the total is known.
fn running_bar<A>(progress: &Progress) -> ui::Primitive<A> {
    // A total of 0 divides to NaN, which the kit shows as nothing done.
    let fraction = progress
        .total
        .map(|total| progress.done as f32 / total as f32);
    ui::progress(None, fraction)
}

/// What a running job says: its detail, else its count.
fn running_line(progress: &Progress) -> String {
    if let Some(detail) = &progress.detail {
        return detail.clone();
    }
    match (progress.done, progress.total) {
        (done, Some(total)) => format!("{done} of {total}"),
        (0, None) => "Working".to_owned(),
        (done, None) => done.to_string(),
    }
}
