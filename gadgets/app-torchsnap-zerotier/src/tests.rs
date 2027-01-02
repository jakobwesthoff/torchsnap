// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// ----- the gadget against the fakes ----------------------

use std::time::Duration;

use torchsnap_gadget_sdk::filesystem::FsError;
use torchsnap_gadget_sdk::http::{HttpError, HttpMethod, HttpResponse};
use torchsnap_gadget_sdk::logging::Level;
use torchsnap_gadget_sdk::testing::{self, Fakes, RequestKind};

const STATUS_URL: &str = "http://localhost:9993/status";
const NETWORK_URL: &str = "http://localhost:9993/network";
const JOINED_ID: &str = "8056c2e21c000001";
const OTHER_ID: &str = "8056c2e21c000002";
const STATUS_BODY: &str = r#"{"address":"abcdef1234","online":true}"#;

type Started = testing::TestGadget<ZeroTierGadget>;

fn answer(status: u16, body: &str) -> Result<HttpResponse, HttpError> {
    Ok(HttpResponse::new(status, body))
}

fn joined_networks() -> String {
    format!(r#"[{{"id":"{JOINED_ID}","name":"home","status":"OK"}}]"#)
}

fn answer_status(gadget: &mut Started, outcome: Result<HttpResponse, HttpError>) -> Cmd<Command> {
    testing::answer_http(gadget, STATUS_URL, outcome)
}

fn answer_networks(gadget: &mut Started, outcome: Result<HttpResponse, HttpError>) -> Cmd<Command> {
    testing::answer_http(gadget, NETWORK_URL, outcome)
}

/// The URLs of the requests the gadget waits on, oldest first.
fn waiting_urls() -> Vec<String> {
    testing::pending()
        .into_iter()
        .map(|request| request.target)
        .collect()
}

/// A gadget with a manual token: its start asks the daemon for the
/// status and for the networks, and nobody has answered yet.
fn start_with_token() -> Started {
    testing::start_with::<ZeroTierGadget>(|fakes| {
        fakes.set_setting("manual_token", "\"secret\"");
    })
    .expect("zerotier starts")
}

/// A daemon that accepts the manual token and knows one network.
fn start_validated() -> Started {
    let mut gadget = start_with_token();
    let _ = answer_status(&mut gadget, answer(200, STATUS_BODY));
    let _ = answer_networks(&mut gadget, answer(200, &joined_networks()));
    gadget
}

fn start_without_token() -> Started {
    testing::start::<ZeroTierGadget>().expect("zerotier starts")
}

fn auth_state_of(gadget: &mut Started) -> AuthState {
    testing::with_gadget(gadget, |zerotier| zerotier.runtime.auth_state)
}

/// Make the list of networks `by` older than it is.
fn age_networks(gadget: &mut Started, by: Duration) {
    testing::with_gadget(gadget, |zerotier| {
        let (at, _) = zerotier
            .runtime
            .networks
            .latest
            .as_mut()
            .expect("a list was polled");
        *at = at
            .checked_sub(by)
            .expect("the clock has run for longer than the age");
    });
}

fn titles(gadget: &Started, query: &str) -> Vec<String> {
    let (response, _) = testing::query(gadget, query);
    response
        .rows()
        .iter()
        .map(|row| row.item.title_text().to_owned())
        .collect()
}

fn errors() -> Vec<String> {
    Fakes::current().take_messages(Level::Error)
}

// ----- start and the token check --------------------------

#[test]
fn without_a_token_the_gadget_starts_unconfigured_and_warns_only_about_zerotier_queries() {
    let mut gadget = start_without_token();
    assert_eq!(auth_state_of(&mut gadget), AuthState::Unconfigured);
    assert_eq!(
        titles(&gadget, "zerotier"),
        ["ZeroTier token not configured"]
    );
    assert!(titles(&gadget, "firefox").is_empty());
    assert!(
        Fakes::current().http_requests().is_empty(),
        "no daemon call without a token"
    );
    assert!(testing::pending().is_empty());
}

#[test]
fn starting_with_a_token_asks_the_daemon_for_its_status_and_its_networks() {
    let mut gadget = start_with_token();

    assert_eq!(waiting_urls(), [STATUS_URL, NETWORK_URL]);
    assert_eq!(
        auth_state_of(&mut gadget),
        AuthState::Checking,
        "the check has not answered yet"
    );
}

#[test]
fn while_the_token_is_checked_no_failure_entry_shows() {
    let gadget = start_with_token();
    assert!(titles(&gadget, "zerotier").is_empty());
}

#[test]
fn a_token_the_daemon_accepts_validates() {
    let mut gadget = start_with_token();

    let cmd = answer_status(&mut gadget, answer(200, STATUS_BODY));

    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    assert_eq!(auth_state_of(&mut gadget), AuthState::Validated);
    let _ = answer_networks(&mut gadget, answer(200, &joined_networks()));
    assert_eq!(
        titles(&gadget, "home"),
        ["home · Disconnect ZeroTier Network"]
    );
}

#[test]
fn a_token_the_daemon_rejects_is_reported() {
    let mut gadget = start_with_token();

    let cmd = answer_status(&mut gadget, answer(401, ""));

    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    assert_eq!(auth_state_of(&mut gadget), AuthState::Rejected);
    assert_eq!(
        titles(&gadget, "zerotier"),
        ["ZeroTier authentication failed"]
    );
}

#[test]
fn a_daemon_that_does_not_answer_is_reported_as_not_running() {
    let mut gadget = start_with_token();

    let _ = answer_status(
        &mut gadget,
        Err(HttpError::ConnectionRefused("refused".into())),
    );

    assert_eq!(auth_state_of(&mut gadget), AuthState::DaemonUnreachable);
    assert_eq!(titles(&gadget, "zerotier"), ["ZeroTier daemon not running"]);
}

#[test]
fn a_status_answer_that_is_no_json_is_reported_as_not_running() {
    let mut gadget = start_with_token();

    let _ = answer_status(&mut gadget, answer(200, "<html>another program</html>"));

    assert_eq!(auth_state_of(&mut gadget), AuthState::DaemonUnreachable);
    assert_eq!(titles(&gadget, "zerotier"), ["ZeroTier daemon not running"]);
}

#[test]
fn a_request_the_host_refuses_leaves_the_daemon_unreachable() {
    let mut gadget = start_with_token();

    let _ = answer_status(&mut gadget, Err(HttpError::Denied("origin".into())));

    assert_eq!(auth_state_of(&mut gadget), AuthState::DaemonUnreachable);
}

#[test]
fn pasting_a_token_validates_it_without_a_restart() {
    let mut gadget = start_without_token();
    Fakes::current().set_setting("manual_token", "\"secret\"");

    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "manual_token".into(),
            value: serde_json::json!("secret"),
        },
    );

    assert!(cmd.effects().is_empty());
    assert_eq!(auth_state_of(&mut gadget), AuthState::Checking);
    let checked = answer_status(&mut gadget, answer(200, STATUS_BODY));
    assert_eq!(checked.effects(), [Effect::RerunQuery]);
    assert_eq!(auth_state_of(&mut gadget), AuthState::Validated);
}

#[test]
fn a_search_about_zerotier_retries_auth_once_the_interval_has_passed() {
    let mut gadget = start_with_token();
    let down = || Err(HttpError::ConnectionRefused("down".into()));
    let _ = answer_status(&mut gadget, down());
    let _ = answer_networks(&mut gadget, down());
    assert_eq!(auth_state_of(&mut gadget), AuthState::DaemonUnreachable);

    // A query inside the interval does not ask the daemon again.
    let _ = titles(&gadget, "zerotier");
    assert!(
        !waiting_urls().contains(&STATUS_URL.to_owned()),
        "{:?}",
        waiting_urls()
    );

    testing::with_gadget(&mut gadget, |zerotier| {
        let past = Instant::now()
            .checked_sub(AUTH_RETRY_INTERVAL * 2)
            .expect("the clock has run for more than the interval");
        zerotier.runtime.last_auth_attempt = Some(past);
    });
    let _ = titles(&gadget, "zerotier");
    assert!(waiting_urls().contains(&STATUS_URL.to_owned()));
    assert_eq!(
        auth_state_of(&mut gadget),
        AuthState::Checking,
        "no failure entry while the retry runs"
    );

    // A second query while the retry runs does not start another.
    let _ = titles(&gadget, "zerotier");
    let status_requests = waiting_urls()
        .iter()
        .filter(|url| url.as_str() == STATUS_URL)
        .count();
    assert_eq!(status_requests, 1);

    let cmd = answer_status(&mut gadget, answer(200, STATUS_BODY));
    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    assert_eq!(auth_state_of(&mut gadget), AuthState::Validated);
    assert!(titles(&gadget, "zerotier").is_empty());
    let _ = answer_networks(&mut gadget, answer(200, &joined_networks()));
    assert_eq!(
        titles(&gadget, "home"),
        ["home · Disconnect ZeroTier Network"]
    );
}

// ----- the list of networks as a task ---------------------

#[test]
fn the_answer_to_the_first_poll_shows_the_live_network_and_asks_for_a_new_search() {
    let mut gadget = start_with_token();
    let _ = answer_status(&mut gadget, answer(200, STATUS_BODY));

    let cmd = answer_networks(&mut gadget, answer(200, &joined_networks()));

    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    let (response, _) = testing::query(&gadget, "home");
    assert_eq!(response.rows().len(), 1);
    assert_eq!(
        response.rows()[0].item.title_text(),
        "home · Disconnect ZeroTier Network"
    );
}

#[test]
fn a_poll_records_the_networks_it_saw_in_the_history() {
    let _gadget = start_validated();

    let remembered = history::list_all(&history::connection()).expect("history reads");

    let row = remembered
        .iter()
        .find(|row| row.id == JOINED_ID)
        .expect("the polled network is remembered");
    assert_eq!(row.name, "home");
}

#[test]
fn a_search_with_a_fresh_list_starts_no_poll() {
    let gadget = start_validated();

    let _ = titles(&gadget, "home");

    assert!(testing::pending().is_empty());
}

#[test]
fn a_search_with_a_stale_list_starts_one_poll_and_keeps_showing_the_old_list() {
    let mut gadget = start_validated();
    age_networks(&mut gadget, DEFAULT_TTL);

    assert_eq!(
        titles(&gadget, "home"),
        ["home · Disconnect ZeroTier Network"]
    );
    let _ = titles(&gadget, "home");

    assert_eq!(
        waiting_urls(),
        [NETWORK_URL],
        "one poll, not one per search"
    );
}

#[test]
fn a_poll_that_changes_nothing_asks_for_no_new_search_and_one_that_does_asks() {
    let mut gadget = start_validated();
    age_networks(&mut gadget, DEFAULT_TTL);
    let _ = titles(&gadget, "home");
    let same = answer_networks(&mut gadget, answer(200, &joined_networks()));
    assert!(same.effects().is_empty());

    age_networks(&mut gadget, DEFAULT_TTL);
    let _ = titles(&gadget, "home");
    let left = answer_networks(&mut gadget, answer(200, "[]"));

    assert_eq!(left.effects(), [Effect::RerunQuery]);
    assert_eq!(
        titles(&gadget, "home"),
        ["home · Connect to ZeroTier Network"],
        "the network is only remembered now"
    );
}

#[test]
fn a_poll_that_fails_shows_the_remembered_networks_and_asks_for_a_search_once() {
    let mut gadget = start_validated();
    age_networks(&mut gadget, DEFAULT_TTL);
    let _ = titles(&gadget, "home");

    let failed = answer_networks(&mut gadget, Err(HttpError::TimedOut));
    assert_eq!(failed.effects(), [Effect::RerunQuery]);
    age_networks(&mut gadget, DEFAULT_TTL);
    let _ = titles(&gadget, "home");
    let again = answer_networks(&mut gadget, Err(HttpError::TimedOut));

    assert!(again.effects().is_empty(), "the same failure is no news");
    assert_eq!(
        titles(&gadget, "home"),
        ["home · Connect to ZeroTier Network"],
        "a failed list shows the remembered network"
    );
}

/// Lets the list of a running gadget grow old and answers the poll of the
/// next search with `outcome`.
fn poll_again(gadget: &mut Started, outcome: Result<HttpResponse, HttpError>) -> Cmd<Command> {
    age_networks(gadget, DEFAULT_TTL);
    let _ = titles(gadget, "zerotier");
    answer_networks(gadget, outcome)
}

#[test]
fn a_daemon_that_stops_after_its_token_was_accepted_is_reported() {
    let mut gadget = start_validated();

    let refused = poll_again(
        &mut gadget,
        Err(HttpError::ConnectionRefused("refused".into())),
    );

    assert_eq!(refused.effects(), [Effect::RerunQuery]);
    assert_eq!(titles(&gadget, "zerotier"), ["ZeroTier daemon not running"]);
}

#[test]
fn a_token_the_daemon_rejects_after_it_was_accepted_is_reported() {
    let mut gadget = start_validated();

    let rejected = poll_again(&mut gadget, answer(401, ""));

    assert_eq!(rejected.effects(), [Effect::RerunQuery]);
    assert_eq!(
        titles(&gadget, "zerotier"),
        ["ZeroTier authentication failed"]
    );
}

#[test]
fn a_slow_or_broken_answer_to_a_poll_is_no_failure_of_the_daemon() {
    let mut gadget = start_validated();

    for outcome in [Err(HttpError::TimedOut), answer(500, "")] {
        let _ = poll_again(&mut gadget, outcome);

        assert!(titles(&gadget, "zerotier").is_empty());
        assert_eq!(auth_state_of(&mut gadget), AuthState::Validated);
    }
}

#[test]
fn without_a_client_a_search_polls_nothing() {
    let gadget = start_without_token();
    let _ = titles(&gadget, "zerotier");
    assert!(testing::pending().is_empty());
}

// ----- actions as tasks -----------------------------------

/// The command behind the Forget action of the first row `query` finds.
fn forget_command_of(gadget: &Started, query: &str) -> Command {
    let (response, _) = testing::query(gadget, query);
    response
        .rows()
        .iter()
        .find_map(|row| {
            row.item
                .actions()
                .delete
                .as_ref()
                .map(|a| a.command.clone())
        })
        .expect("a row with a Forget action")
}

/// Run an action that needs the daemon. It dismisses at once and
/// reads the networks anew before it changes anything.
fn run_action(gadget: &mut Started, command: Command) {
    let cmd = testing::update(gadget, GadgetEvent::Msg(command));
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
}

#[test]
fn forgetting_a_joined_network_from_its_row_leaves_it_and_drops_the_history_row() {
    let mut gadget = start_validated();
    let command = forget_command_of(&gadget, "home");
    assert_eq!(command, Command::Forget(JOINED_ID.into()));
    let remembered = history::list_all(&history::connection()).expect("history reads");
    assert!(remembered.iter().any(|row| row.id == JOINED_ID));

    run_action(&mut gadget, command);
    assert_eq!(waiting_urls(), [NETWORK_URL], "the list is read anew first");
    let _ = answer_networks(&mut gadget, answer(200, &joined_networks()));
    let leave_url = format!("{NETWORK_URL}/{JOINED_ID}");
    assert_eq!(waiting_urls(), std::slice::from_ref(&leave_url));
    let finished = testing::answer_http(&mut gadget, leave_url.as_str(), answer(200, ""));

    assert!(finished.effects().is_empty());
    let requests = Fakes::current().http_requests();
    let leave = requests
        .iter()
        .find(|request| request.url == leave_url)
        .expect("the leave request");
    assert!(matches!(leave.method, HttpMethod::Delete), "{leave:?}");
    let remembered = history::list_all(&history::connection()).expect("history reads");
    assert!(remembered.iter().all(|row| row.id != JOINED_ID));
    assert_eq!(
        waiting_urls(),
        [NETWORK_URL],
        "one poll refreshes the list afterwards"
    );
}

#[test]
fn forgetting_a_network_that_is_not_joined_only_drops_the_history_row() {
    let mut gadget = start_validated();
    let db = history::connection();
    db.execute(
        "INSERT INTO networks (id, name) VALUES ('8056c2e21c000002', 'old')",
        &[],
    )
    .expect("inserts");

    run_action(&mut gadget, Command::Forget(OTHER_ID.into()));
    let _ = answer_networks(&mut gadget, answer(200, &joined_networks()));

    let remembered = history::list_all(&history::connection()).expect("history reads");
    assert!(remembered.iter().all(|row| row.id != OTHER_ID));
    assert!(
        Fakes::current()
            .http_requests()
            .iter()
            .all(|request| !matches!(request.method, HttpMethod::Delete)),
        "no leave request for a network the daemon does not list"
    );
}

#[test]
fn toggling_a_joined_network_leaves_it() {
    let mut gadget = start_validated();

    run_action(&mut gadget, Command::Toggle(JOINED_ID.into()));
    let _ = answer_networks(&mut gadget, answer(200, &joined_networks()));
    let leave_url = format!("{NETWORK_URL}/{JOINED_ID}");
    let _ = testing::answer_http(&mut gadget, leave_url.as_str(), answer(200, ""));

    let requests = Fakes::current().http_requests();
    let leave = requests
        .iter()
        .find(|request| request.url == leave_url)
        .expect("the leave request");
    assert!(matches!(leave.method, HttpMethod::Delete), "{leave:?}");
    assert!(
        leave
            .headers
            .contains(&("X-ZT1-Auth".to_owned(), "secret".to_owned())),
        "{leave:?}"
    );
}

#[test]
fn toggling_a_network_that_is_not_joined_joins_it_and_records_a_placeholder() {
    let mut gadget = start_validated();

    run_action(&mut gadget, Command::Toggle(OTHER_ID.into()));
    let _ = answer_networks(&mut gadget, answer(200, &joined_networks()));
    let join_url = format!("{NETWORK_URL}/{OTHER_ID}");
    let _ = testing::answer_http(&mut gadget, join_url.as_str(), answer(200, "{}"));

    let requests = Fakes::current().http_requests();
    let join = requests
        .iter()
        .find(|request| request.url == join_url)
        .expect("the join request");
    assert!(matches!(join.method, HttpMethod::Post), "{join:?}");
    assert_eq!(join.body.as_deref(), Some(b"{}".as_slice()));
    assert!(
        join.headers
            .contains(&("Content-Type".to_owned(), "application/json".to_owned())),
        "{join:?}"
    );
    assert!(
        join.headers
            .contains(&("X-ZT1-Auth".to_owned(), "secret".to_owned())),
        "{join:?}"
    );
    let rows = history::list_all(&history::connection()).expect("history reads");
    let row = rows
        .iter()
        .find(|row| row.id == OTHER_ID)
        .expect("placeholder row");
    assert_eq!(row.name, "", "the daemon has not named it yet");
}

#[test]
fn a_toggle_decides_from_the_list_it_reads_when_it_runs() {
    let mut gadget = start_validated();

    run_action(&mut gadget, Command::Toggle(OTHER_ID.into()));
    let fresh = format!(r#"[{{"id":"{OTHER_ID}","name":"fresh","status":"OK"}}]"#);
    let _ = answer_networks(&mut gadget, answer(200, &fresh));

    let leave_url = format!("{NETWORK_URL}/{OTHER_ID}");
    assert_eq!(
        waiting_urls(),
        [leave_url],
        "the daemon lists it as joined, so the toggle leaves it"
    );
}

#[test]
fn a_toggle_that_cannot_read_the_list_joins_as_for_a_network_that_is_not_listed() {
    let mut gadget = start_validated();

    run_action(&mut gadget, Command::Toggle(JOINED_ID.into()));
    let _ = answer_networks(&mut gadget, Err(HttpError::TimedOut));

    assert_eq!(waiting_urls(), [format!("{NETWORK_URL}/{JOINED_ID}")]);
    let join = Fakes::current()
        .http_requests()
        .into_iter()
        .find(|request| request.url == format!("{NETWORK_URL}/{JOINED_ID}"))
        .expect("a request for the network");
    assert!(matches!(join.method, HttpMethod::Post), "{join:?}");
}

#[test]
fn a_failed_join_is_an_error_record_naming_the_network_and_a_poll_follows() {
    let mut gadget = start_validated();
    run_action(&mut gadget, Command::Toggle(OTHER_ID.into()));
    let _ = answer_networks(&mut gadget, answer(200, &joined_networks()));
    let join_url = format!("{NETWORK_URL}/{OTHER_ID}");

    let finished = testing::answer_http(
        &mut gadget,
        join_url.as_str(),
        Err(HttpError::ConnectionRefused("down".into())),
    );

    assert!(finished.effects().is_empty());
    let logged = errors();
    assert!(
        logged
            .iter()
            .any(|m| m.contains(OTHER_ID) && m.contains("not reachable")),
        "{logged:?}"
    );
    assert_eq!(waiting_urls(), [NETWORK_URL]);
    let rows = history::list_all(&history::connection()).expect("history reads");
    assert!(rows.iter().all(|row| row.id != OTHER_ID), "no placeholder");
}

#[test]
fn an_action_cancels_a_poll_that_still_runs() {
    let mut gadget = start_validated();
    age_networks(&mut gadget, DEFAULT_TTL);
    let _ = titles(&gadget, "home");
    let poll = testing::pending()[0].id;

    run_action(&mut gadget, Command::Toggle(JOINED_ID.into()));

    assert!(Fakes::current().cancelled_requests().contains(&poll));
    let kinds: Vec<_> = testing::pending().into_iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        [RequestKind::Http],
        "only the action's own list read"
    );
}

#[test]
fn a_search_during_an_action_polls_and_the_poll_after_the_action_has_the_last_word() {
    let mut gadget = start_validated();
    run_action(&mut gadget, Command::Toggle(OTHER_ID.into()));

    let _ = titles(&gadget, "home");

    assert_eq!(
        waiting_urls(),
        [NETWORK_URL.to_owned(), NETWORK_URL.to_owned()],
        "the action's list read and the search's poll"
    );
}

#[test]
fn without_a_client_an_action_fails_with_that_message_and_no_record_of_its_own() {
    let mut gadget = start_without_token();
    for command in [
        Command::Toggle(JOINED_ID.into()),
        Command::Forget(JOINED_ID.into()),
    ] {
        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(command));
        assert_eq!(
            cmd.effects(),
            [Effect::Fail(
                "Could not change the network: no ZeroTier token is configured".into()
            )]
        );
    }
    assert!(errors().is_empty());
    assert!(testing::pending().is_empty());
}

#[test]
fn the_messages_of_the_tasks_survive_the_json_the_host_carries_them_in() {
    let network: Network = serde_json::from_str(
        r#"{"id":"8056c2e21c000001","name":"home","status":"OK","type":"PRIVATE",
                "assignedAddresses":["10.0.0.2/24"],"routes":[{"target":"10.0.0.0/24"}]}"#,
    )
    .expect("a daemon answer");
    for message in [
        Command::AuthChecked(AuthState::Validated),
        Command::Polled(Ok(vec![network])),
        Command::Polled(Err(PollFailure {
            reason: "list the networks: down".into(),
            auth_state: Some(AuthState::DaemonUnreachable),
        })),
        Command::Changed(Ok(())),
        Command::Changed(Err("join: down".into())),
    ] {
        let text = serde_json::to_string(&message).expect("encodes");
        let back: Command = serde_json::from_str(&text).expect("decodes");
        assert_eq!(back, message);
    }
}

#[test]
fn merging_the_saved_networks_needs_a_path_variable() {
    let _gadget = start_without_token();
    let error = merge_saved_networks().expect_err("no path variable");
    assert_eq!(
        error,
        "resolve saved_networks path: unknown variable `xdg-config`"
    );
}

#[test]
fn a_missing_file_of_saved_networks_is_named_in_words() {
    let _gadget = start_without_token();
    Fakes::current().set_path_variable("xdg-config", "/config");

    let error = merge_saved_networks().expect_err("no file");

    assert_eq!(error, "read the saved networks: not found");
}

#[test]
fn a_file_outside_the_granted_token_paths_is_not_readable() {
    let _gadget = start_without_token();
    Fakes::current().put_file("/etc/hosts", b"127.0.0.1 localhost");
    assert!(matches!(
        torchsnap_gadget_sdk::filesystem::read("/etc/hosts"),
        Err(FsError::Denied(_))
    ));
}

#[test]
fn copying_an_id_writes_the_clipboard_and_a_failing_clipboard_shows_the_error() {
    let mut gadget = start_without_token();
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::CopyId(JOINED_ID.into())),
    );
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(testing::clipboard_text().as_deref(), Some(JOINED_ID));

    Fakes::current().fail_clipboard(true);
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::CopyId(JOINED_ID.into())),
    );
    match cmd.effects().as_slice() {
        [Effect::Fail(text)] => assert!(
            text.starts_with("Could not copy the network id: "),
            "{text}"
        ),
        other => panic!("expected the failure message, got {other:?}"),
    }
}

#[test]
fn the_settings_entry_opens_the_settings() {
    let mut gadget = start_without_token();
    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Command::OpenSettings));
    assert_eq!(cmd.effects(), [Effect::OpenSettings]);
}

fn runtime_with(state: AuthState) -> Runtime {
    let mut runtime = Runtime::new();
    runtime.auth_state = state;
    runtime
}

const FAILING_STATES: [AuthState; 3] = [
    AuthState::Unconfigured,
    AuthState::Rejected,
    AuthState::DaemonUnreachable,
];

fn id_intent() -> Intent {
    Intent::JoinById("abcdef0123456789".into())
}

fn remembered(name: &str) -> NetworkRow {
    NetworkRow {
        id: "aaaa000000000001".into(),
        name: name.into(),
        state: NetworkState::KnownOnly,
        assigned_addresses: vec![],
    }
}

// ---- failure_entry ---------------------------------------

#[test]
fn unrelated_query_shows_no_failure_entry() {
    let known = [remembered("starling-lab")];
    for state in FAILING_STATES {
        let runtime = runtime_with(state);
        let intent = Intent::Match("firefox".into());
        assert!(
            failure_entry(&runtime, &intent, &known).is_none(),
            "{state:?}"
        );
    }
}

#[test]
fn empty_query_shows_no_failure_entry() {
    for state in FAILING_STATES {
        let runtime = runtime_with(state);
        assert!(
            failure_entry(&runtime, &Intent::None, &[]).is_none(),
            "{state:?}"
        );
    }
}

#[test]
fn zerotier_queries_show_the_failure_entry() {
    let known = [remembered("starling-lab")];
    let intents = [
        id_intent(),
        Intent::Match("zerotier".into()),
        Intent::Match("starling".into()),
    ];
    for state in FAILING_STATES {
        let runtime = runtime_with(state);
        for intent in &intents {
            assert!(
                failure_entry(&runtime, intent, &known).is_some(),
                "{state:?} {intent:?}"
            );
        }
    }
}

#[test]
fn validated_or_checked_auth_shows_no_failure_entry() {
    for state in [AuthState::Validated, AuthState::Checking] {
        let runtime = runtime_with(state);
        assert!(
            failure_entry(&runtime, &id_intent(), &[]).is_none(),
            "{state:?}"
        );
    }
}

#[test]
fn network_actions_toggle_copy_and_forget_the_network() {
    let row = with_network_actions(ui::item("k", "t"), "8056c2e21c000001", "Disconnect", true);
    let actions = row.actions();
    assert_eq!(
        actions.primary,
        Some(Action::labeled(
            "Disconnect",
            Command::Toggle("8056c2e21c000001".into())
        ))
    );
    assert_eq!(
        actions.copy,
        Some(Action::labeled(
            "Copy network id",
            Command::CopyId("8056c2e21c000001".into())
        ))
    );
    assert_eq!(
        actions.delete,
        Some(Action::labeled(
            "Forget",
            Command::Forget("8056c2e21c000001".into())
        ))
    );
    assert_eq!(actions.iter().count(), 3);
}

#[test]
fn synthetic_join_entry_cannot_be_forgotten() {
    let entry = synthetic_connect_entry("8056c2e21c000001");
    assert_eq!(entry.item.key(), query::entry_id("8056c2e21c000001"));
    assert_eq!(entry.score, query::SYNTHETIC_CONNECT_SCORE);
    assert_eq!(
        entry.item.actions().primary.as_ref().map(|a| &a.command),
        Some(&Command::Toggle("8056c2e21c000001".into()))
    );
    assert!(entry.item.actions().copy.is_some());
    assert!(entry.item.actions().delete.is_none());
}

#[test]
fn daemon_unreachable_entry_has_no_action() {
    let runtime = runtime_with(AuthState::DaemonUnreachable);
    let entry = failure_entry(&runtime, &id_intent(), &[]).expect("an id query addresses ZeroTier");
    assert_eq!(entry.item.title_text(), "ZeroTier daemon not running");
    assert_eq!(entry.item.actions().iter().count(), 0);
}

#[test]
fn token_problems_link_to_the_settings() {
    for (state, title) in [
        (AuthState::Unconfigured, "ZeroTier token not configured"),
        (AuthState::Rejected, "ZeroTier authentication failed"),
    ] {
        let runtime = runtime_with(state);
        let entry =
            failure_entry(&runtime, &id_intent(), &[]).expect("an id query addresses ZeroTier");
        assert_eq!(entry.item.title_text(), title);
        assert_eq!(
            entry.item.actions().primary,
            Some(Action::labeled("Open settings", Command::OpenSettings))
        );
        assert_eq!(entry.item.actions().iter().count(), 1);
    }
}

#[test]
fn open_settings_asks_the_host_to_open_the_settings() {
    let runtime = runtime_with(AuthState::Unconfigured);
    let entry = failure_entry(&runtime, &id_intent(), &[]).expect("an id query addresses ZeroTier");
    let command = entry
        .item
        .into_parts()
        .actions
        .primary
        .expect("settings action")
        .command;
    let mut gadget = start_without_token();
    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(command));
    assert_eq!(cmd.effects(), [Effect::OpenSettings]);
}

#[test]
fn failure_entry_ranks_below_every_network_result() {
    let runtime = runtime_with(AuthState::DaemonUnreachable);
    let entry = failure_entry(&runtime, &id_intent(), &[]).expect("an id query addresses ZeroTier");
    assert!(entry.score < query::SYNTHETIC_CONNECT_SCORE);
    assert!(entry.item.key().starts_with("failure:"));
}

// ---- auth_retry_due --------------------------------------

#[test]
fn failed_auth_is_retried_once_the_interval_has_passed() {
    let now = Instant::now();
    let recent = now
        .checked_sub(Duration::from_secs(1))
        .expect("process has run for longer than a second");
    let stale = now
        .checked_sub(AUTH_RETRY_INTERVAL)
        .expect("process has run for longer than the retry interval");

    assert!(!auth_retry_due(
        AuthState::DaemonUnreachable,
        Some(recent),
        now
    ));
    assert!(auth_retry_due(
        AuthState::DaemonUnreachable,
        Some(stale),
        now
    ));
    assert!(auth_retry_due(AuthState::Unconfigured, None, now));
}

#[test]
fn validated_auth_is_never_retried_and_one_under_check_waits_for_its_answer() {
    for state in [AuthState::Validated, AuthState::Checking] {
        assert!(!auth_retry_due(state, None, Instant::now()), "{state:?}");
    }
}

// ---- should_retry_auth -----------------------------------

#[test]
fn zerotier_query_retries_failed_auth() {
    let runtime = runtime_with(AuthState::DaemonUnreachable);
    let known = [remembered("starling-lab")];
    for intent in [
        id_intent(),
        Intent::Match("zero".into()),
        Intent::Match("starling".into()),
    ] {
        assert!(
            should_retry_auth(&runtime, &intent, &known, Instant::now()),
            "{intent:?}"
        );
    }
}

#[test]
fn unrelated_query_never_retries_auth() {
    let runtime = runtime_with(AuthState::DaemonUnreachable);
    let known = [remembered("starling-lab")];
    for intent in [Intent::None, Intent::Match("firefox".into())] {
        assert!(
            !should_retry_auth(&runtime, &intent, &known, Instant::now()),
            "{intent:?}"
        );
    }
}

#[test]
fn retry_respects_the_interval_after_an_attempt() {
    let now = Instant::now();
    let mut runtime = runtime_with(AuthState::DaemonUnreachable);
    runtime.last_auth_attempt = Some(now);
    assert!(!should_retry_auth(&runtime, &id_intent(), &[], now));
}

#[test]
fn validated_auth_is_not_retried_for_zerotier_queries() {
    let runtime = runtime_with(AuthState::Validated);
    assert!(!should_retry_auth(
        &runtime,
        &id_intent(),
        &[],
        Instant::now()
    ));
}

#[test]
fn a_network_row_lights_the_matched_name_at_the_start_of_its_title() {
    let row = NetworkRow {
        id: "1111111111111111".into(),
        name: "homenet".into(),
        state: NetworkState::Connected,
        assigned_addresses: vec![],
    };
    let matched = query::match_networks("home", &[row]);
    let entry = scored_match_to_entry(&matched[0]);
    assert_eq!(
        entry.item.title_text(),
        "homenet · Disconnect ZeroTier Network"
    );
    assert_eq!(entry.item.title_highlight_offsets(), [0, 1, 2, 3]);
}
