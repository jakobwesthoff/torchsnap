// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::launchables::LaunchablesError;
use torchsnap_gadget_sdk::testing::{self, Fakes, Opened, RequestKind, TestSession};
use torchsnap_gadget_sdk::{Effect, LaunchableIcon, OpenRequest, Surface};

type Started = testing::TestGadget<AppLauncher>;

fn application(id: &str, name: &str) -> Launchable {
    Launchable {
        id: id.to_owned(),
        name: name.to_owned(),
        keywords: Vec::new(),
        path: Some(format!("/apps/{name}")),
        icon: LaunchableIcon::new(format!("icon-{id}")),
    }
}

/// The gadget right after its start, with the first list under way.
fn starting() -> Started {
    testing::start::<AppLauncher>().expect("the gadget starts")
}

/// The gadget after its first list held `applications`.
fn started_with(applications: Vec<Launchable>) -> Started {
    let mut gadget = starting();
    drop(answer(&mut gadget, Ok(applications)));
    gadget
}

fn answer(gadget: &mut Started, outcome: Result<Vec<Launchable>, LaunchablesError>) -> Cmd<Msg> {
    testing::answer_launchables(gadget, "application", outcome)
}

fn failure() -> Result<Vec<Launchable>, LaunchablesError> {
    Err(LaunchablesError::Other("no folders".to_owned()))
}

/// How many lists are under way.
fn lists() -> usize {
    testing::pending()
        .iter()
        .filter(|request| request.kind == RequestKind::Launchables)
        .count()
}

fn search(gadget: &mut Started) {
    let (rows, _) = testing::query(gadget, "notes");
    assert_eq!(rows, QueryResponse::nothing());
}

fn pass(duration: Duration) {
    Fakes::current().advance_clock(duration);
}

fn rescan(gadget: &mut Started) -> Cmd<Msg> {
    testing::update(gadget, GadgetEvent::SettingsAction("rescan".to_owned()))
}

fn run(gadget: &mut Started, message: Msg) -> Cmd<Msg> {
    testing::update(gadget, GadgetEvent::Msg(message))
}

fn titles(gadget: &Started) -> Vec<String> {
    testing::catalog(gadget)
        .iter()
        .map(|item| item.title_text().to_owned())
        .collect()
}

fn found(gadget: &Started) -> TestSession<FoundView> {
    testing::open::<FoundView>(gadget, OpenRequest::new("").with_surface(Surface::Settings))
        .expect("the view opens")
}

// =========================================================
// The rows and what they run
// =========================================================

#[test]
fn a_start_lists_the_applications() {
    let _gadget = starting();

    let pending = testing::pending();

    let [list] = pending.as_slice() else {
        panic!("one request: {pending:?}");
    };
    assert_eq!(list.kind, RequestKind::Launchables);
    assert_eq!(list.target, "application");
}

/// The launcher's history counts uses by the key, and the user knows the
/// texts and actions.
#[test]
fn each_application_is_an_entry_that_opens_and_reveals_it() {
    let mut notes = application("a1", "Notes");
    notes.keywords = vec!["Notizen".to_owned()];
    let gadget = started_with(vec![notes, application("b2", "Safari")]);

    let entries = testing::catalog(&gadget);

    let [first, second] = entries.as_slice() else {
        panic!("two entries, got {}", entries.len());
    };
    assert_eq!(first.key(), "a1");
    assert_eq!(first.title_text(), "Notes");
    assert_eq!(first.subtitle_text(), Some("/apps/Notes"));
    assert_eq!(
        first.icon_ref(),
        Some(&Icon::Launchable(LaunchableIcon::new("icon-a1")))
    );
    let keywords: Vec<_> = first
        .keyword_list()
        .iter()
        .map(|word| word.as_str())
        .collect();
    assert_eq!(keywords, ["Notizen"]);
    let open = first.actions().primary.clone().expect("Enter opens");
    assert_eq!(open.label.as_deref(), Some("Open"));
    assert_eq!(open.command, Msg::Open("a1".to_owned()));
    let reveal = first.actions().secondary.clone().expect("a second action");
    assert_eq!(reveal.label.as_deref(), Some("Reveal in Finder"));
    assert_eq!(reveal.command, Msg::Reveal("/apps/Notes".to_owned()));
    assert_eq!(first.actions().iter().count(), 2);
    assert_eq!(second.key(), "b2");
}

#[test]
fn an_application_without_a_file_has_nothing_to_reveal() {
    let mut fileless = application("a1", "Notes");
    fileless.path = None;
    let gadget = started_with(vec![fileless]);

    let entries = testing::catalog(&gadget);

    assert_eq!(entries[0].subtitle_text(), None);
    assert_eq!(entries[0].actions().iter().count(), 1);
}

#[test]
fn running_an_entry_opens_its_application_and_closes_the_launcher() {
    let mut gadget = started_with(vec![application("a1", "Notes")]);

    let ran = run(&mut gadget, Msg::Open("a1".to_owned()));

    assert_eq!(ran.effects(), [Effect::Dismiss]);
    assert_eq!(
        Fakes::current().opened(),
        [Opened::Launchable {
            kind: LaunchableKind::Application,
            id: "a1".to_owned()
        }]
    );
}

#[test]
fn the_second_action_reveals_the_file_and_closes_the_launcher() {
    let mut gadget = started_with(vec![application("a1", "Notes")]);

    let ran = run(&mut gadget, Msg::Reveal("/apps/Notes".to_owned()));

    assert_eq!(ran.effects(), [Effect::Dismiss]);
    assert_eq!(
        Fakes::current().opened(),
        [Opened::Reveal("/apps/Notes".to_owned())]
    );
}

#[test]
fn an_open_or_a_reveal_that_fails_says_why() {
    let mut gadget = started_with(vec![application("a1", "Notes")]);
    Fakes::current().fail_opener(true);

    for (message, start) in [
        (
            Msg::Open("a1".to_owned()),
            "Opening the application failed: ",
        ),
        (
            Msg::Reveal("/apps/Notes".to_owned()),
            "Revealing the application failed: ",
        ),
    ] {
        let ran = run(&mut gadget, message);

        let [Effect::ShowMessage(why)] = &ran.effects()[..] else {
            panic!("one message: {:?}", ran.effects());
        };
        assert!(why.starts_with(start), "{why}");
    }
}

// =========================================================
// When the list is read again
// =========================================================

#[test]
fn a_search_asks_for_a_new_list_once_the_last_is_five_minutes_old() {
    let mut gadget = started_with(vec![application("a1", "Notes")]);

    pass(Duration::from_secs(299));
    search(&mut gadget);
    assert_eq!(lists(), 0);

    pass(Duration::from_secs(1));
    search(&mut gadget);
    search(&mut gadget);
    assert_eq!(lists(), 1);
    assert_eq!(titles(&gadget), ["Notes"], "the old rows stay meanwhile");

    drop(answer(&mut gadget, Ok(vec![application("b2", "Safari")])));
    assert_eq!(titles(&gadget), ["Safari"]);
}

#[test]
fn a_search_during_a_list_that_takes_long_asks_for_no_second_one() {
    let mut gadget = starting();

    pass(Duration::from_secs(600));
    search(&mut gadget);

    assert_eq!(lists(), 1);
}

#[test]
fn a_search_asks_again_thirty_seconds_after_a_failed_list() {
    let mut gadget = starting();
    drop(answer(&mut gadget, failure()));

    pass(Duration::from_secs(29));
    search(&mut gadget);
    assert_eq!(lists(), 0);

    pass(Duration::from_secs(1));
    search(&mut gadget);
    assert_eq!(lists(), 1);
}

#[test]
fn a_failed_list_shows_on_the_card_until_one_succeeds() {
    let mut gadget = started_with(vec![application("a1", "Notes")]);
    drop(rescan(&mut gadget));

    let failed = answer(&mut gadget, failure());

    assert_eq!(
        failed.effects(),
        [Effect::ReportProblem(
            "Listing the applications failed: no folders".to_owned()
        )]
    );
    assert_eq!(titles(&gadget), ["Notes"]);

    drop(rescan(&mut gadget));
    let listed = answer(&mut gadget, Ok(Vec::new()));

    assert_eq!(listed.effects(), [Effect::ClearProblem]);
}

#[test]
fn rescan_lists_at_once_and_starts_the_five_minutes_again() {
    let mut gadget = started_with(Vec::new());
    pass(Duration::from_secs(200));

    drop(rescan(&mut gadget));
    assert_eq!(lists(), 1);
    drop(answer(&mut gadget, Ok(vec![application("a1", "Notes")])));

    assert_eq!(titles(&gadget), ["Notes"]);
    pass(Duration::from_secs(299));
    search(&mut gadget);
    assert_eq!(lists(), 0);
}

#[test]
fn rescan_does_not_wait_for_the_thirty_seconds_after_a_failure() {
    let mut gadget = starting();
    drop(answer(&mut gadget, failure()));

    drop(rescan(&mut gadget));

    assert_eq!(lists(), 1);
}

#[test]
fn rescan_during_the_first_list_does_nothing() {
    let mut gadget = starting();

    let pressed = rescan(&mut gadget);

    assert!(pressed.effects().is_empty());
    assert_eq!(lists(), 1);
}

#[test]
fn an_unknown_settings_action_lists_nothing() {
    let mut gadget = started_with(Vec::new());

    drop(testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("clear-history".to_owned()),
    ));

    assert_eq!(lists(), 0);
}

// =========================================================
// The line below the button
// =========================================================

#[test]
fn the_settings_page_shows_a_spinner_while_listing_and_then_the_count() {
    let mut gadget = starting();
    let mut view = found(&gadget);
    assert_eq!(view.texts(), ["Scanning…"]);

    drop(answer(
        &mut gadget,
        Ok(vec![
            application("a1", "Notes"),
            application("b2", "Safari"),
        ]),
    ));
    drop(view.notify(&Changed));
    assert_eq!(view.texts(), ["2 applications"]);

    drop(rescan(&mut gadget));
    drop(view.notify(&Changed));
    assert_eq!(view.texts(), ["Scanning…"]);
}

#[test]
fn one_application_is_counted_in_the_singular() {
    let gadget = started_with(vec![application("a1", "Notes")]);

    assert_eq!(found(&gadget).texts(), ["1 application"]);
}

/// A list that starts or ends tells an open settings page to look again.
#[test]
fn the_start_and_the_end_of_a_list_notify_the_view() {
    let mut gadget = started_with(Vec::new());
    let before = Fakes::current().notified().len();

    drop(rescan(&mut gadget));
    assert_eq!(Fakes::current().notified().len(), before + 1);
    drop(answer(&mut gadget, Ok(Vec::new())));

    assert_eq!(Fakes::current().notified().len(), before + 2);
}
