// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::launchables::LaunchablesError;
use torchsnap_gadget_sdk::testing::{self, Fakes, Opened, RequestKind, TestSession};
use torchsnap_gadget_sdk::{Effect, OpenRequest, Surface};

type Started = testing::TestGadget<SystemSettings>;

fn pane(id: &str, name: &str) -> Launchable {
    Launchable {
        id: id.to_owned(),
        name: name.to_owned(),
        keywords: Vec::new(),
        path: None,
        icon: LaunchableIcon::new(format!("icon-{id}")),
    }
}

/// The gadget right after its start, with the first list under way.
fn starting() -> Started {
    testing::start::<SystemSettings>().expect("the gadget starts")
}

/// The gadget after its first list held `panes`.
fn started_with(panes: Vec<Launchable>) -> Started {
    let mut gadget = starting();
    drop(testing::answer_launchables(
        &mut gadget,
        "settings-pane",
        Ok(panes),
    ));
    gadget
}

/// How many lists are under way.
fn lists() -> usize {
    testing::pending()
        .iter()
        .filter(|request| request.kind == RequestKind::Launchables)
        .count()
}

fn rescan(gadget: &mut Started) -> Cmd<Msg> {
    testing::update(gadget, GadgetEvent::SettingsAction("rescan".to_owned()))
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

#[test]
fn a_start_lists_the_settings_pages() {
    let _gadget = starting();

    let pending = testing::pending();

    let [list] = pending.as_slice() else {
        panic!("one request: {pending:?}");
    };
    assert_eq!(list.kind, RequestKind::Launchables);
    assert_eq!(list.target, "settings-pane");
}

#[test]
fn each_page_is_an_entry_that_opens_it() {
    let mut displays = pane("a1", "Displays");
    displays.keywords = vec!["Bildschirm".to_owned(), "Monitor".to_owned()];
    let gadget = started_with(vec![displays, pane("b2", "Sound")]);

    let entries = testing::catalog(&gadget);

    let [first, second] = entries.as_slice() else {
        panic!("two entries, got {}", entries.len());
    };
    assert_eq!(first.key(), "a1");
    assert_eq!(first.title_text(), "Displays");
    assert_eq!(first.subtitle_text(), Some("Settings"));
    assert_eq!(
        first.icon_ref(),
        Some(&Icon::Launchable(LaunchableIcon::new("icon-a1")))
    );
    let keywords: Vec<_> = first
        .keyword_list()
        .iter()
        .map(|word| word.as_str())
        .collect();
    assert_eq!(
        keywords,
        ["Bildschirm", "Monitor", "settings", "preferences", "system"]
    );
    let open = first.actions().primary.clone().expect("Enter opens");
    assert_eq!(open.label.as_deref(), Some("Open"));
    assert_eq!(open.command, Msg::Open("a1".to_owned()));
    assert_eq!(first.actions().iter().count(), 1);
    assert_eq!(second.key(), "b2");
}

#[test]
fn running_an_entry_opens_its_page_and_closes_the_launcher() {
    let mut gadget = started_with(vec![pane("a1", "Displays")]);

    let ran = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Open("a1".to_owned())));

    assert_eq!(ran.effects(), [Effect::Dismiss]);
    assert_eq!(
        Fakes::current().opened(),
        [Opened::Launchable {
            kind: LaunchableKind::SettingsPane,
            id: "a1".to_owned()
        }]
    );
}

#[test]
fn a_page_that_does_not_open_says_why() {
    let mut gadget = started_with(vec![pane("a1", "Displays")]);
    Fakes::current().fail_opener(true);

    let ran = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Open("a1".to_owned())));

    let [Effect::ShowMessage(why)] = &ran.effects()[..] else {
        panic!("one message: {:?}", ran.effects());
    };
    assert!(
        why.starts_with("Opening the settings page failed: "),
        "{why}"
    );
}

#[test]
fn rescan_lists_again_and_replaces_the_entries() {
    let mut gadget = started_with(vec![pane("a1", "Displays")]);

    drop(rescan(&mut gadget));
    assert_eq!(lists(), 1);
    assert_eq!(titles(&gadget), ["Displays"], "the old rows stay meanwhile");
    drop(testing::answer_launchables(
        &mut gadget,
        "settings-pane",
        Ok(vec![pane("b2", "Sound")]),
    ));

    assert_eq!(titles(&gadget), ["Sound"]);
}

#[test]
fn rescan_during_a_list_does_nothing() {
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

#[test]
fn a_failed_list_shows_on_the_card_until_one_succeeds() {
    let mut gadget = started_with(vec![pane("a1", "Displays")]);
    drop(rescan(&mut gadget));

    let failed = testing::answer_launchables(
        &mut gadget,
        "settings-pane",
        Err(LaunchablesError::Other("no folders".to_owned())),
    );

    assert_eq!(
        failed.effects(),
        [Effect::ReportProblem(
            "Listing the settings pages failed: no folders".to_owned()
        )]
    );
    assert_eq!(titles(&gadget), ["Displays"]);

    drop(rescan(&mut gadget));
    let listed = testing::answer_launchables(&mut gadget, "settings-pane", Ok(Vec::new()));

    assert_eq!(listed.effects(), [Effect::ClearProblem]);
}

#[test]
fn the_settings_page_shows_a_spinner_while_listing_and_then_the_count() {
    let mut gadget = starting();
    let mut view = found(&gadget);
    assert_eq!(view.texts(), ["Scanning…"]);

    drop(testing::answer_launchables(
        &mut gadget,
        "settings-pane",
        Ok(vec![pane("a1", "Displays"), pane("b2", "Sound")]),
    ));
    drop(view.notify(&Changed));
    assert_eq!(view.texts(), ["2 settings pages"]);

    drop(rescan(&mut gadget));
    drop(view.notify(&Changed));
    assert_eq!(view.texts(), ["Scanning…"]);
}

#[test]
fn one_page_is_counted_in_the_singular() {
    let gadget = started_with(vec![pane("a1", "Displays")]);

    assert_eq!(found(&gadget).texts(), ["1 settings page"]);
}

/// A list that starts or ends tells an open settings page to look again.
#[test]
fn the_start_and_the_end_of_a_list_notify_the_view() {
    let mut gadget = started_with(Vec::new());
    let before = Fakes::current().notified().len();

    drop(rescan(&mut gadget));
    assert_eq!(Fakes::current().notified().len(), before + 1);
    drop(testing::answer_launchables(
        &mut gadget,
        "settings-pane",
        Ok(Vec::new()),
    ));

    assert_eq!(Fakes::current().notified().len(), before + 2);
}
