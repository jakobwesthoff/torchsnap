// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The progress card in each state of a job.

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, View, ui};
use ui::Size;

use super::*;
use crate::testing;
use crate::{Gadget, StartContext};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Retry,
}

fn status_of(phase: Phase, done: u64, total: Option<u64>, detail: Option<&str>) -> JobStatus {
    JobStatus {
        phase,
        progress: Progress {
            done,
            total,
            detail: detail.map(str::to_owned),
        },
        attempts: 0,
        started_at_ms: 1_000,
        updated_at_ms: 2_000,
    }
}

fn card(status: &JobStatus) -> ui::Primitive<Msg> {
    progress_card(status, Msg::Retry)
}

fn count_of(tree: &ui::Primitive<Msg>, kind: ui::PrimitiveKind) -> usize {
    let mut count = 0;
    tree.walk(&mut |node| count += usize::from(node.kind() == kind));
    count
}

/// The share of the track that the card's bar fills, `None` for a bar
/// that slides because it has no share to show.
fn fill_of(tree: &ui::Primitive<Msg>) -> Option<f32> {
    if count_of(tree, ui::PrimitiveKind::Animate) > 0 {
        return None;
    }
    let mut fills = Vec::new();
    tree.walk(&mut |node| {
        if let ui::Primitive::Div(div) = node
            && let (Size::Fraction(width), Size::Fraction(1.0)) =
                (div.sizing.size.width, div.sizing.size.height)
        {
            fills.push(width);
        }
    });
    assert!(fills.len() <= 1, "one bar has one fill: {fills:?}");
    fills.pop()
}

fn slides(tree: &ui::Primitive<Msg>) -> bool {
    count_of(tree, ui::PrimitiveKind::Animate) == 1
}

/// The command of the card's one button, if it has one.
fn retry_command(tree: &ui::Primitive<Msg>) -> Option<Msg> {
    let mut command = None;
    tree.walk(&mut |node| {
        if let ui::Primitive::Actionable(actionable) = node {
            command = actionable
                .actions
                .primary
                .as_ref()
                .map(|action| action.command.clone());
        }
    });
    command
}

thread_local! {
    /// The card the fixture view shows.
    static CARD: std::cell::RefCell<Option<ui::Primitive<Msg>>> =
        const { std::cell::RefCell::new(None) };
}

struct CardGadget;

impl Gadget for CardGadget {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((CardGadget, Cmd::none()))
    }
}

struct CardView;

impl View for CardView {
    const NAME: &'static str = "card";
    type Context = CardGadget;
    type Msg = Msg;

    fn open(_: &CardGadget, _: OpenRequest) -> Result<(Self, Cmd<Msg>), String> {
        Ok((CardView, Cmd::none()))
    }

    fn update(&mut self, _: &CardGadget, _: Event<Msg>) -> Cmd<Msg> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<Msg> {
        CARD.with(|card| card.borrow().clone().expect("a test set the card"))
    }
}

crate::wire_gadget!(CardWiring for CardGadget, views: [CardView]);

/// Show `tree` in a view of the launcher, where the host checks it as it
/// does a gadget's own views. An inline view's content is display-only and
/// refuses the Retry button, so the card is no inline view.
fn validated(tree: ui::Primitive<Msg>) {
    CARD.with(|card| *card.borrow_mut() = Some(tree));
    let gadget = testing::start::<CardGadget>().expect("starts");
    testing::open::<CardView>(&gadget, OpenRequest::new("")).expect("the host accepts the card");
}

#[test]
fn a_running_job_with_a_total_shows_a_bar_filled_to_its_share() {
    let tree = card(&status_of(
        Phase::Running,
        30,
        Some(120),
        Some("30 of 120 entries"),
    ));

    assert_eq!(fill_of(&tree), Some(0.25));
    assert_eq!(testing::texts(&tree), ["30 of 120 entries"]);
    assert!(retry_command(&tree).is_none());
    validated(tree);
}

#[test]
fn a_running_job_without_a_total_shows_a_bar_with_no_fraction() {
    let tree = card(&status_of(Phase::Running, 30, None, Some("30 entries")));

    assert_eq!(fill_of(&tree), None, "no fill has a share");
    assert!(slides(&tree));
    assert_eq!(testing::texts(&tree), ["30 entries"]);
    validated(tree);
}

#[test]
fn a_total_of_zero_shows_no_progress_instead_of_a_broken_bar() {
    let tree = card(&status_of(Phase::Running, 0, Some(0), None));

    assert_eq!(fill_of(&tree), Some(0.0));
    validated(tree);
}

#[test]
fn work_past_the_total_fills_the_bar_and_no_more() {
    let tree = card(&status_of(Phase::Running, 130, Some(120), None));

    assert_eq!(fill_of(&tree), Some(1.0));
    validated(tree);
}

#[test]
fn without_a_detail_the_line_counts_the_work() {
    let with_total = card(&status_of(Phase::Running, 30, Some(120), None));
    let without_total = card(&status_of(Phase::Running, 30, None, None));
    let nothing_yet = card(&status_of(Phase::Running, 0, None, None));

    assert_eq!(testing::texts(&with_total), ["30 of 120"]);
    assert_eq!(testing::texts(&without_total), ["30"]);
    assert_eq!(testing::texts(&nothing_yet), ["Working"]);
}

#[test]
fn a_clean_up_shows_a_bar_with_no_fraction_and_names_its_cause() {
    let cancelled = card(&status_of(
        Phase::CleaningUp(EndReason::Cancelled),
        30,
        Some(120),
        None,
    ));
    let failed = card(&status_of(
        Phase::CleaningUp(EndReason::Failed("boom".into())),
        30,
        Some(120),
        None,
    ));
    let interrupted = card(&status_of(
        Phase::CleaningUp(EndReason::Interrupted { attempts: 2 }),
        30,
        Some(120),
        None,
    ));

    for tree in [&cancelled, &failed, &interrupted] {
        assert_eq!(fill_of(tree), None);
        assert!(slides(tree));
        assert!(retry_command(tree).is_none());
    }
    assert_eq!(testing::texts(&cancelled), ["Cancelling"]);
    assert_eq!(testing::texts(&failed), ["Cleaning up after a failure"]);
    assert_eq!(
        testing::texts(&interrupted),
        ["Cleaning up after an interruption"]
    );
    validated(cancelled);
    validated(failed);
    validated(interrupted);
}

#[test]
fn a_finished_job_shows_a_full_bar_and_its_detail() {
    let with_detail = card(&status_of(Phase::Done, 120, Some(120), Some("120 entries")));
    let without_detail = card(&status_of(Phase::Done, 120, Some(120), None));

    assert_eq!(
        fill_of(&with_detail),
        Some(1.0),
        "the fill is as wide as the track"
    );
    assert_eq!(testing::texts(&with_detail), ["120 entries"]);
    assert_eq!(testing::texts(&without_detail), ["Done"]);
    validated(with_detail);
}

#[test]
fn a_cancelled_job_says_so_and_offers_nothing() {
    let tree = card(&status_of(
        Phase::Ended(EndReason::Cancelled),
        30,
        Some(120),
        None,
    ));

    assert_eq!(testing::texts(&tree), ["Cancelled"]);
    assert_eq!(fill_of(&tree), None);
    assert!(!slides(&tree), "no bar at all");
    assert!(retry_command(&tree).is_none());
    validated(tree);
}

#[test]
fn a_failed_job_shows_the_reason_and_a_retry_button() {
    let tree = card(&status_of(
        Phase::Ended(EndReason::Failed("the file is not a gzip".into())),
        30,
        Some(120),
        None,
    ));

    assert_eq!(
        testing::texts(&tree),
        ["Failed: the file is not a gzip", "Retry"]
    );
    assert_eq!(
        retry_command(&tree),
        Some(Msg::Retry),
        "the button sends the author's message"
    );
    validated(tree);
}

#[test]
fn an_interrupted_job_counts_its_attempts_and_offers_a_retry() {
    let tree = card(&status_of(
        Phase::Ended(EndReason::Interrupted { attempts: 2 }),
        30,
        Some(120),
        None,
    ));

    assert_eq!(
        testing::texts(&tree),
        ["Interrupted after 2 attempts", "Retry"]
    );
    assert_eq!(retry_command(&tree), Some(Msg::Retry));
    validated(tree);
}

#[test]
fn a_reason_that_is_no_clean_line_is_cleaned_before_it_is_shown() {
    let tree = card(&status_of(
        Phase::Ended(EndReason::Failed("first line\nsecond\tline".into())),
        0,
        None,
        None,
    ));

    validated(tree);
}

#[test]
fn a_detail_that_is_no_clean_line_is_cleaned_before_it_is_shown() {
    let tree = card(&status_of(Phase::Running, 1, None, Some("one\ntwo")));

    validated(tree);
}
