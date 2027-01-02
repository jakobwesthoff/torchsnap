// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use super::super::command::TARGET as COMMAND_TARGET;
use super::super::http::TARGET as HTTP_TARGET;
use super::*;
use crate::bindings::torchsnap::host::command::{CommandOptions, Host as CommandHost};
use crate::bindings::torchsnap::host::http::{
    Host as HttpHost, HttpMethod as WitMethod, HttpRequest,
};
use crate::runtime::clock::FakeClock;
use crate::runtime::requests::RequestAccess;
use torchsnap_base::console::{Collector, FileRecord, Level, ThreadKey, ThreadKind};
use torchsnap_gadget_services::caps::{CommandCap, HttpCap};
use torchsnap_gadget_services::gadget_source::argv_matcher::{
    CompiledArgvConstraint, CompiledCommandRule,
};

/// A state allowed to start requests whose console is off and whose
/// log file collects what the host writes. The collector must outlive
/// the state.
fn state_with_file_mirror(collector: &Collector) -> (GadgetState, Arc<Mutex<Vec<FileRecord>>>) {
    let seen: Arc<Mutex<Vec<FileRecord>>> = Arc::default();
    let sink = Arc::clone(&seen);
    assert!(collector.set_file_mirror(move |record| {
        sink.lock().expect("never poisoned").push(record.clone());
    }));
    let mut state = GadgetState {
        console: collector.log().for_gadget("test-gadget"),
        request_access: RequestAccess {
            start: true,
            take: true,
            cancel: true,
        },
        current_owner: Some(RequestOwner::Gadget),
        requests: Arc::new(RequestTable::new(
            Arc::new(AtomicU64::new(0)),
            FakeClock::new(),
            |_| {},
        )),
        ..GadgetState::default_for_test()
    };
    super::super::test_support::edit_caps(&mut state, |caps| {
        caps.http = Some(Arc::new(HttpCap::new(vec!["https://granted.test".into()])));
        caps.command = Some(Arc::new(CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: "/bin/echo".into(),
                argv: vec![CompiledArgvConstraint::AnyString],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            }],
            std::env::temp_dir(),
        )));
    });
    (state, seen)
}

fn field<'a>(record: &'a FileRecord, key: &str) -> &'a str {
    record
        .fields
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
        .unwrap_or_else(|| panic!("no field {key} in {:?}", record.fields))
}

#[test]
fn a_denied_command_start_reaches_the_log_file_while_the_console_is_off() {
    let collector = Collector::new(false);
    let (mut state, seen) = state_with_file_mirror(&collector);

    let error = CommandHost::start(
        &mut state,
        "/bin/ls".into(),
        CommandOptions {
            args: vec!["--secret-argument".into()],
            cwd: None,
            env: vec![],
            stdin: None,
            timeout_ms: None,
            max_output_bytes: None,
        },
    )
    .expect_err("no rule accepts /bin/ls");

    assert!(
        matches!(&error, StartError::Denied(text) if text.contains("/bin/ls")),
        "{error:?}"
    );
    let records = seen.lock().expect("never poisoned").clone();
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, Level::Warn);
    assert_eq!(records[0].target, COMMAND_TARGET);
    assert_eq!(field(&records[0], "status"), "denied");
    assert!(
        field(&records[0], "argv").contains("--secret-argument"),
        "{records:?}"
    );
}

#[test]
fn a_denied_http_start_reaches_the_log_file_while_the_console_is_off() {
    let collector = Collector::new(false);
    let (mut state, seen) = state_with_file_mirror(&collector);

    let error = HttpHost::start(
        &mut state,
        HttpRequest {
            url: "https://other.test/page".into(),
            method: WitMethod::Get,
            headers: vec![],
            body: None,
            timeout_ms: None,
            max_body_bytes: None,
            insecure_tls: false,
        },
    )
    .expect_err("the origin is not granted");

    assert!(
        matches!(&error, StartError::Denied(text) if text.contains("other.test")),
        "{error:?}"
    );
    let records = seen.lock().expect("never poisoned").clone();
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, Level::Warn);
    assert_eq!(records[0].target, HTTP_TARGET);
    assert!(
        records[0].message.contains("Could not complete http start"),
        "{:?}",
        records[0]
    );
}

#[test]
fn a_started_http_request_sends_the_headers_and_body_of_the_wit_request() {
    use std::sync::mpsc;
    use std::time::Duration;

    let server = httpmock::MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(httpmock::Method::POST)
            .path("/submit")
            .header("x-torchsnap-test", "yes")
            .body("payload");
        then.status(202);
    });
    let (ready, completions) = mpsc::channel();
    let ready = Mutex::new(ready);
    let mut state = GadgetState {
        request_access: RequestAccess {
            start: true,
            take: true,
            cancel: true,
        },
        current_owner: Some(RequestOwner::Gadget),
        requests: Arc::new(RequestTable::new(
            Arc::new(AtomicU64::new(0)),
            FakeClock::new(),
            move |completion| {
                ready
                    .lock()
                    .expect("the sender lock is never poisoned")
                    .send(completion)
                    .expect("the test listens");
            },
        )),
        ..GadgetState::default_for_test()
    };
    super::super::test_support::edit_caps(&mut state, |caps| {
        caps.http = Some(Arc::new(HttpCap::new(vec![server.base_url()])));
    });

    let id = HttpHost::start(
        &mut state,
        HttpRequest {
            url: server.url("/submit"),
            method: WitMethod::Post,
            headers: vec![("x-torchsnap-test".into(), "yes".into())],
            body: Some(b"payload".to_vec()),
            timeout_ms: None,
            max_body_bytes: None,
            insecure_tls: false,
        },
    )
    .expect("the origin is granted");
    completions
        .recv_timeout(Duration::from_secs(10))
        .expect("the request completes");

    mock.assert();
    let response = HttpHost::take(&mut state, id)
        .expect("the outcome is ready")
        .expect("the server answers");
    assert_eq!(response.status, 202);
}

// ----- the record of an outcome -----

/// An HTTP record as the tests compare it, with the id of the request.
type Finished = (Level, String, Vec<(String, String)>, Vec<ThreadKey>, u64);

/// Starts a GET of `url` under a grant of `origin` and returns the HTTP
/// records it left once it finished.
async fn outcome_records(origin: String, url: String) -> Vec<Finished> {
    let collector = Collector::new(true);
    let (mut state, _) = state_with_file_mirror(&collector);
    super::super::test_support::edit_caps(&mut state, |caps| {
        caps.http = Some(Arc::new(HttpCap::new(vec![origin])));
    });
    let id = HttpHost::start(&mut state, http_get(&url, WitMethod::Get)).expect("granted");

    for _ in 0..400 {
        let found: Vec<_> = collector
            .records()
            .iter()
            .filter(|record| record.target == "gadget.cap.http")
            .map(|record| {
                let fields = record
                    .fields
                    .iter()
                    .filter(|(key, _)| key != "took")
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect();
                (
                    record.level,
                    record.message.to_string(),
                    fields,
                    record.threads.to_vec(),
                    id,
                )
            })
            .collect();
        if !found.is_empty() {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no record of the request arrived");
}

fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
    of.iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answered_request_is_recorded_with_its_status_and_no_query() {
    let server = httpmock::MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.path("/p");
            then.status(500);
        })
        .await;
    let bare = server.url("/p");

    let records = outcome_records(server.base_url(), format!("{bare}?key=secret")).await;

    let (level, message, fields, threads, id) = &records[0];
    assert_eq!(records.len(), 1);
    assert_eq!(
        (*level, message.as_str()),
        (
            Level::Debug,
            format!("Received status 500 for GET {bare}").as_str()
        )
    );
    assert_eq!(
        *fields,
        pairs(&[("method", "GET"), ("url", &bare), ("status", "500")])
    );
    assert_eq!(*threads, [ThreadKey::new(ThreadKind::Request, *id)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_fails_is_recorded_with_its_reason_and_no_query() {
    // Nothing listens on the port a listener just gave up.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("binds")
        .local_addr()
        .expect("has an address")
        .port();
    let origin = format!("http://127.0.0.1:{port}");

    let records = outcome_records(origin.clone(), format!("{origin}/p?key=secret")).await;

    let (level, message, fields, ..) = &records[0];
    assert_eq!(*level, Level::Debug);
    assert!(
        message.starts_with(&format!("Could not complete GET {origin}/p: ")),
        "{message}"
    );
    assert!(
        !format!("{message}{fields:?}").contains("secret"),
        "{records:?}"
    );
    assert_eq!(fields.last().map(|(key, _)| key.as_str()), Some("reason"));
}

// ----- a start refusal arrives typed -----

fn http_get(url: &str, method: WitMethod) -> HttpRequest {
    HttpRequest {
        url: url.into(),
        method,
        headers: vec![],
        body: None,
        timeout_ms: None,
        max_body_bytes: None,
        insecure_tls: false,
    }
}

fn echo_options(args: &[&str]) -> CommandOptions {
    CommandOptions {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: None,
        env: vec![],
        stdin: None,
        timeout_ms: None,
        max_output_bytes: None,
    }
}

#[test]
fn a_start_refusal_arrives_typed_for_an_origin_off_the_list() {
    let collector = Collector::new(true);
    let (mut state, _) = state_with_file_mirror(&collector);
    let error = HttpHost::start(&mut state, http_get("https://other.test/", WitMethod::Get))
        .expect_err("not granted");
    assert!(matches!(error, StartError::Denied(_)), "{error:?}");
}

#[test]
fn a_start_refusal_arrives_typed_for_a_private_address_under_the_wildcard() {
    let collector = Collector::new(true);
    let (mut state, _) = state_with_file_mirror(&collector);
    super::super::test_support::edit_caps(&mut state, |caps| {
        caps.http = Some(Arc::new(HttpCap::new(vec!["*".into()])));
    });

    let error = HttpHost::start(
        &mut state,
        http_get("http://169.254.169.254/latest", WitMethod::Get),
    )
    .expect_err("a private address is refused at the start under the wildcard");

    assert!(
        matches!(&error, StartError::Denied(text) if text.contains("is a private address")),
        "{error:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_past_the_network_cap_arrives_as_busy_with_the_caps_text() {
    let collector = Collector::new(true);
    let (mut state, _) = state_with_file_mirror(&collector);
    let table = Arc::clone(&state.requests);
    // 4 run and 32 wait; none of them ever finishes.
    for n in 0..36 {
        let work = Work::new(Kind::Http, std::future::pending(), Stop::Drop);
        table
            .start(work, None, RequestOwner::Gadget)
            .unwrap_or_else(|refusal| panic!("request {n} is refused: {refusal}"));
    }

    let error = HttpHost::start(
        &mut state,
        http_get("https://granted.test/", WitMethod::Get),
    )
    .expect_err("the gadget has the most requests it may have");

    assert!(
        matches!(&error, StartError::Busy(text) if text == &StartRefusal::TooManyRequests.to_string()),
        "{error:?}"
    );
}

#[test]
fn a_start_refusal_arrives_typed_for_a_url_that_does_not_parse() {
    let collector = Collector::new(true);
    let (mut state, _) = state_with_file_mirror(&collector);
    let error = HttpHost::start(&mut state, http_get("::", WitMethod::Get)).expect_err("no URL");
    assert!(matches!(error, StartError::InvalidArgument(_)), "{error:?}");
}

#[test]
fn a_start_refusal_arrives_typed_for_a_method_that_does_not_parse() {
    let collector = Collector::new(true);
    let (mut state, _) = state_with_file_mirror(&collector);
    let error = HttpHost::start(
        &mut state,
        http_get(
            "https://granted.test/",
            WitMethod::Other("NOT A METHOD".into()),
        ),
    )
    .expect_err("no method");
    assert!(matches!(error, StartError::InvalidArgument(_)), "{error:?}");
}

#[test]
fn a_start_refusal_arrives_typed_for_stdin_over_the_rules_bound() {
    let collector = Collector::new(true);
    let (mut state, _) = state_with_file_mirror(&collector);
    super::super::test_support::edit_caps(&mut state, |caps| {
        caps.command = Some(Arc::new(CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: "/bin/cat".into(),
                argv: vec![],
                cwd: None,
                env: vec![],
                bounds: torchsnap_gadget_services::gadget_source::argv_matcher::RuleBounds {
                    max_stdin_bytes: Some(4),
                    ..Default::default()
                },
            }],
            std::env::temp_dir(),
        )));
    });
    let mut options = echo_options(&[]);
    options.stdin = Some(vec![0; 5]);
    let error = CommandHost::start(&mut state, "/bin/cat".into(), options).expect_err("too much");
    assert!(matches!(error, StartError::Denied(_)), "{error:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_refusal_arrives_typed_when_the_owner_has_the_most_sleeps() {
    let (mut state, _table) = state_for(Some(RequestOwner::Gadget));
    for _ in 0..16 {
        state.start_sleep(60_000).expect("within the cap");
    }
    let error = state.start_sleep(60_000).expect_err("the seventeenth");
    assert!(
        matches!(&error, StartError::Busy(text) if text.contains("too many sleeps")),
        "{error:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_refusal_arrives_typed_when_the_gadget_is_turning_off() {
    let (mut state, table) = state_for(Some(RequestOwner::Gadget));
    table.cancel_all();
    let error = state.start_sleep(100).expect_err("turning off");
    assert!(
        matches!(&error, StartError::Busy(text) if text == "the gadget is being turned off"),
        "{error:?}"
    );
}

// ----- the thread of a request -----

/// Polls until the console holds the audit record of a command that ran,
/// which the command's own task writes some time after the start.
async fn command_audit_records(collector: &Collector) -> Vec<Arc<torchsnap_base::console::Record>> {
    for _ in 0..400 {
        let found: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == COMMAND_TARGET)
            .collect();
        if !found.is_empty() {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no audit record of the command arrived");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_audit_record_of_a_command_that_ran_is_in_the_thread_of_its_request() {
    let collector = Collector::new(true);
    let (mut state, _) = state_with_file_mirror(&collector);

    let id = CommandHost::start(&mut state, "/bin/echo".into(), echo_options(&["hi"]))
        .expect("the rule accepts it");

    let records = command_audit_records(&collector).await;
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].threads,
        [ThreadKey::new(ThreadKind::Request, id)]
    );
}

#[test]
fn the_audit_record_of_a_command_the_rules_refuse_is_in_no_thread() {
    let collector = Collector::new(true);
    let (mut state, _) = state_with_file_mirror(&collector);

    CommandHost::start(&mut state, "/bin/cat".into(), echo_options(&[]))
        .expect_err("no rule names /bin/cat");

    let records: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == COMMAND_TARGET)
        .collect();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].threads, []);
}

// ----- taking what a start began -----

#[tokio::test(flavor = "multi_thread")]
async fn a_command_outcome_is_taken_once_by_its_own_interface() {
    let (sender, completions) = std::sync::mpsc::channel();
    let sender = Mutex::new(sender);
    let table = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        FakeClock::new(),
        move |completion| {
            sender
                .lock()
                .expect("never poisoned")
                .send(completion)
                .expect("listens");
        },
    ));
    let mut state = GadgetState {
        request_access: RequestAccess {
            start: true,
            take: true,
            cancel: true,
        },
        current_owner: Some(RequestOwner::Gadget),
        requests: table,
        ..GadgetState::default_for_test()
    };
    super::super::test_support::edit_caps(&mut state, |caps| {
        caps.command = Some(Arc::new(CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: "/bin/echo".into(),
                argv: vec![CompiledArgvConstraint::AnyString],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            }],
            std::env::temp_dir(),
        )));
    });

    let id = CommandHost::start(&mut state, "/bin/echo".into(), echo_options(&["hi"]))
        .expect("the rule accepts it");
    completions
        .recv_timeout(Duration::from_secs(10))
        .expect("the command completes");

    assert!(
        HttpHost::take(&mut state, id).is_none(),
        "an http take does not read a command's outcome"
    );
    let result = CommandHost::take(&mut state, id)
        .expect("the outcome is ready")
        .expect("the command ran");
    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.stdout, b"hi\n");
    assert!(CommandHost::take(&mut state, id).is_none(), "taken once");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_outcome_is_taken_by_take_fetch_and_by_no_other_take() {
    use crate::bindings::torchsnap::host::website_metadata::{
        Host as MetadataHost, LookupResult as WitLookup,
    };

    let (sender, completions) = std::sync::mpsc::channel();
    let sender = Mutex::new(sender);
    let table = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        FakeClock::new(),
        move |completion| {
            sender
                .lock()
                .expect("never poisoned")
                .send(completion)
                .expect("listens");
        },
    ));
    let mut state = GadgetState {
        request_access: RequestAccess {
            start: true,
            take: true,
            cancel: true,
        },
        current_owner: Some(RequestOwner::Gadget),
        requests: Arc::clone(&table),
        ..GadgetState::default_for_test()
    };
    let id = table
        .start(
            Work::new(
                Kind::Metadata,
                async { Outcome::Metadata(Ok(WitLookup::Unreachable)) },
                Stop::RunsOn,
            ),
            None,
            RequestOwner::Gadget,
        )
        .expect("the table takes it");
    completions
        .recv_timeout(Duration::from_secs(10))
        .expect("the fetch completes");

    assert!(HttpHost::take(&mut state, id).is_none());
    assert!(
        matches!(
            MetadataHost::take_fetch(&mut state, id),
            Some(Ok(WitLookup::Unreachable))
        ),
        "the fetch outcome"
    );
    assert!(
        MetadataHost::take_fetch(&mut state, id).is_none(),
        "taken once"
    );
}

// ----- whose request a start is -----

fn state_for(owner: Option<RequestOwner>) -> (GadgetState, Arc<RequestTable>) {
    let table = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        FakeClock::new(),
        |_| {},
    ));
    let state = GadgetState {
        request_access: RequestAccess {
            start: true,
            take: true,
            cancel: true,
        },
        current_owner: owner,
        requests: Arc::clone(&table),
        ..GadgetState::default_for_test()
    };
    (state, table)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_in_a_session_call_belongs_to_the_session() {
    let session = torchsnap_gadget_services::host_api::views::SessionId(1);
    let (mut state, table) = state_for(Some(RequestOwner::Session(session)));
    state.start_sleep(60_000).expect("the session may sleep");
    assert_eq!(table.open_requests(), 1);

    table.close_owner(session);

    assert_eq!(table.open_requests(), 0, "it was the session's");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_in_a_gadget_call_survives_the_close_of_a_session() {
    let (mut state, table) = state_for(Some(RequestOwner::Gadget));
    state.start_sleep(60_000).expect("the gadget may sleep");

    table.close_owner(torchsnap_gadget_services::host_api::views::SessionId(1));

    assert_eq!(table.open_requests(), 1);
}

#[test]
fn a_start_in_a_call_with_no_owner_is_refused() {
    let (mut state, table) = state_for(None);

    let refused = state.start_sleep(100).expect_err("no owner, no start");

    assert!(matches!(refused, StartError::NotInCall), "{refused:?}");
    assert_eq!(table.open_requests(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_for_a_session_that_ended_is_refused_with_its_reason() {
    let session = torchsnap_gadget_services::host_api::views::SessionId(1);
    let (mut state, table) = state_for(Some(RequestOwner::Session(session)));
    table.close_owner(session);

    let refused = state.start_sleep(100).expect_err("the view is closed");

    assert!(
        matches!(&refused, StartError::Busy(text) if text == "the view is closed"),
        "{refused:?}"
    );
    assert_eq!(table.open_requests(), 0);
}

/// An id by value is only a number: one another table minted, whose
/// counter started far past every id the caller's table holds, is not
/// in the caller's table, so it answers as a made-up one does.
#[tokio::test(flavor = "multi_thread")]
async fn a_foreign_request_id_behaves_like_a_made_up_one() {
    let (mut state, table) = state_for(Some(RequestOwner::Session(
        torchsnap_gadget_services::host_api::views::SessionId(1),
    )));
    state.start_sleep(60_000).expect("starts");
    let (other, _completions) = {
        let (sender, receiver) = std::sync::mpsc::channel();
        let sender = Mutex::new(sender);
        let table = RequestTable::new(
            Arc::new(AtomicU64::new(1_000)),
            FakeClock::new(),
            move |completion| {
                sender
                    .lock()
                    .expect("never poisoned")
                    .send(completion)
                    .expect("listens");
            },
        );
        (table, receiver)
    };
    let foreign = other
        .start(
            Work::new(
                Kind::Sleep,
                async {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    Outcome::Slept
                },
                Stop::Drop,
            ),
            None,
            RequestOwner::Gadget,
        )
        .expect("the other table starts it");
    assert!(foreign > 1_000);

    let made_up = foreign + 1;
    state.cancel(foreign);
    state.cancel(made_up);
    assert!(HttpHost::take(&mut state, foreign).is_none());
    assert!(HttpHost::take(&mut state, made_up).is_none());

    assert_eq!(other.open_requests(), 1, "the other table's request stays");
    assert_eq!(table.open_requests(), 1, "so does the caller's own");
}

#[test]
fn a_start_refused_for_a_failed_spawn_arrives_as_other_and_is_recorded() {
    let collector = Collector::new(false);
    let (mut state, seen) = state_with_file_mirror(&collector);
    let blocker = tempfile::NamedTempFile::new().expect("create a file");
    // A rule root below a regular file cannot be created.
    super::super::test_support::edit_caps(&mut state, |caps| {
        caps.command = Some(Arc::new(CommandCap::from_compiled_rules(
            vec![CompiledCommandRule {
                binary: "/bin/echo".into(),
                argv: vec![CompiledArgvConstraint::AnyString],
                cwd: Some(blocker.path().join("root")),
                env: vec![],
                bounds: Default::default(),
            }],
            std::path::PathBuf::from("/nonexistent-app-data"),
        )));
    });

    let error = CommandHost::start(&mut state, "/bin/echo".into(), echo_options(&["hi"]))
        .expect_err("the rule's directory cannot be prepared");

    assert!(
        matches!(&error, StartError::Other(text) if text.contains("prepare the rule's cwd")),
        "{error:?}"
    );
    let records = seen.lock().expect("never poisoned").clone();
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, Level::Warn);
    assert_eq!(field(&records[0], "status"), "spawn-failed");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_of_a_call_that_may_not_cancel_leaves_the_request_running() {
    let (mut state, table) = state_for(Some(RequestOwner::Gadget));
    let id = state.start_sleep(60_000).expect("the gadget may sleep");
    state.request_access.cancel = false;

    state.cancel(id);
    assert_eq!(table.open_requests(), 1, "the request was cancelled");

    state.request_access.cancel = true;
    state.cancel(id);
    assert_eq!(table.open_requests(), 0, "the allowed cancel did nothing");
}
