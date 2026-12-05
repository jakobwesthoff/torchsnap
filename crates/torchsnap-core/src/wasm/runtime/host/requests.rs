// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Requests host import
//
// A gadget starts a request, which the grant of its manifest is
// checked against before an id exists, and takes the outcome later.
// The work runs in the instance's request table. What a call may do
// with requests depends on the export it runs in (`RequestAccess`).
// =========================================================

use std::sync::Arc;
use std::time::Duration;

use crate::caps::{
    CommandCapError, CommandOptions as NativeCommandOptions, HttpRequest as NativeHttpRequest,
};
use crate::wasm::bindings::torchsnap::host::command_types::{
    CommandError, CommandOptions, CommandResult,
};
use crate::wasm::bindings::torchsnap::host::http_types::{HttpError, HttpRequest, HttpResponse};
use crate::wasm::bindings::torchsnap::host::requests::{Host, RequestId};
use crate::wasm::bindings::torchsnap::host::website_metadata::{
    LookupResult, WebsiteMetadataError,
};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, RequestOwner, RequestTable, Stop, Work};
use super::command::{NO_RULES, TARGET as COMMAND_TARGET, emit_command_audit};
use super::website_metadata::{NOT_DECLARED, TARGET as METADATA_TARGET};

const HTTP_TARGET: &str = "gadget.cap.http";

/// What the gadget and the record say when the manifest declares no
/// origins.
const NO_ORIGINS: &str = "gadget manifest declares no permissions.http origins";

/// The shortest sleep: a timer below it would only add load.
const SHORTEST_SLEEP_MS: u32 = 50;

impl GadgetState {
    /// The table and the owner of the request, when the running call may
    /// start one.
    fn table_for_start(&self) -> Result<(Arc<RequestTable>, RequestOwner), String> {
        const REFUSED: &str = "a request can only start from a call made for the gadget";
        let (true, Some(owner)) = (self.request_access.start, self.current_owner) else {
            return Err(REFUSED.to_owned());
        };
        let table = self
            .requests
            .clone()
            .ok_or_else(|| "requests are not available for this gadget".to_owned())?;
        Ok((table, owner))
    }

    fn table_for_take(&self) -> Option<&Arc<RequestTable>> {
        self.request_access
            .take
            .then_some(self.requests.as_ref())
            .flatten()
    }
}

impl Host for GadgetState {
    fn start_http(&mut self, request: HttpRequest) -> Result<RequestId, String> {
        let (table, owner) = self.table_for_start()?;
        let Some(http) = self.caps.http.clone() else {
            self.log_cap_error(HTTP_TARGET, "start", &NO_ORIGINS);
            return Err(NO_ORIGINS.to_owned());
        };
        let native: NativeHttpRequest = request.into();
        let started = http.start(native);
        let future = match self.logged(HTTP_TARGET, "start", started) {
            Ok(future) => future,
            Err(error) => return Err(error.guest_message()),
        };
        let work = Work {
            kind: Kind::Http,
            future: Box::pin(async move {
                Outcome::Http(future.await.map(Into::into).map_err(HttpError::from))
            }),
            stop: Stop::Drop,
        };
        table.start(work, self.call_stamp, owner)
    }

    fn start_command(
        &mut self,
        binary: String,
        options: CommandOptions,
    ) -> Result<RequestId, String> {
        let (table, owner) = self.table_for_start()?;
        let Some(command) = self.caps.command.clone() else {
            self.log_cap_error(COMMAND_TARGET, "start", &NO_RULES);
            return Err(NO_RULES.to_owned());
        };
        let argv = options.args.clone();
        let native: NativeCommandOptions = options.into();
        let console = self.console.with_op(self.current_op);
        let began = std::time::Instant::now();
        // A refusal gets the audit record of a command that ran, so the log
        // file shows it with the arguments hidden.
        let (future, kill) = match command.start(&binary, native) {
            Ok(started) => started,
            Err(error) => {
                let chain = error.log_text();
                let message = error.guest_message();
                let wit: Result<CommandResult, CommandError> = Err(error.into());
                emit_command_audit(&console, &binary, &argv, &wit, Some(chain), false, began);
                return Err(message);
            }
        };
        let work = Work {
            kind: Kind::Command,
            future: Box::pin(async move {
                let outcome = future.await;
                let chain = outcome.as_ref().err().map(CommandCapError::log_text);
                let output_incomplete = outcome.as_ref().is_ok_and(|done| done.output_incomplete);
                let wit: Result<CommandResult, CommandError> =
                    outcome.map(Into::into).map_err(Into::into);
                emit_command_audit(
                    &console,
                    &binary,
                    &argv,
                    &wit,
                    chain,
                    output_incomplete,
                    began,
                );
                Outcome::Command(wit)
            }),
            stop: Stop::Kill(kill),
        };
        table.start(work, self.call_stamp, owner)
    }

    fn start_metadata(&mut self, domain: String) -> Result<RequestId, String> {
        let (table, owner) = self.table_for_start()?;
        let Some(cap) = self.caps.website_metadata.clone() else {
            self.log_cap_error(METADATA_TARGET, "start", &NOT_DECLARED);
            return Err(NOT_DECLARED.to_owned());
        };
        let started = cap.fetch_async(&domain);
        let future = match self.logged(METADATA_TARGET, "start", started) {
            Ok(future) => future,
            Err(error) => return Err(error.to_string()),
        };
        let work = Work {
            kind: Kind::Metadata,
            future: Box::pin(async move {
                Outcome::Metadata(
                    future
                        .await
                        .map(Into::into)
                        .map_err(WebsiteMetadataError::from),
                )
            }),
            stop: Stop::RunsOn,
        };
        table.start(work, self.call_stamp, owner)
    }

    fn start_sleep(&mut self, milliseconds: u32) -> Result<RequestId, String> {
        let (table, owner) = self.table_for_start()?;
        let wait = Duration::from_millis(u64::from(milliseconds.max(SHORTEST_SLEEP_MS)));
        let work = Work {
            kind: Kind::Sleep,
            future: Box::pin(async move {
                tokio::time::sleep(wait).await;
                Outcome::Slept
            }),
            stop: Stop::Drop,
        };
        table.start(work, self.call_stamp, owner)
    }

    fn cancel(&mut self, request: RequestId) {
        if !self.request_access.cancel {
            return;
        }
        if let Some(table) = &self.requests {
            table.cancel(request);
        }
    }

    fn take_http(&mut self, request: RequestId) -> Option<Result<HttpResponse, HttpError>> {
        match self.table_for_take()?.take(request, Kind::Http)? {
            Outcome::Http(result) => Some(result),
            _ => None,
        }
    }

    fn take_command(&mut self, request: RequestId) -> Option<Result<CommandResult, CommandError>> {
        match self.table_for_take()?.take(request, Kind::Command)? {
            Outcome::Command(result) => Some(result),
            _ => None,
        }
    }

    fn take_metadata(
        &mut self,
        request: RequestId,
    ) -> Option<Result<LookupResult, WebsiteMetadataError>> {
        match self.table_for_take()?.take(request, Kind::Metadata)? {
            Outcome::Metadata(result) => Some(result),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU64;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::caps::{CommandCap, HttpCap};
    use crate::console::{Collector, FileRecord, Level};
    use crate::wasm::argv_matcher::{CompiledArgvConstraint, CompiledCommandRule};
    use crate::wasm::bindings::torchsnap::host::http_types::HttpMethod as WitMethod;
    use crate::wasm::runtime::clock::FakeClock;
    use crate::wasm::runtime::requests::RequestAccess;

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
            requests: Some(Arc::new(RequestTable::new(
                Arc::new(AtomicU64::new(0)),
                FakeClock::new(),
                |_| {},
            ))),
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

        let error = state
            .start_command(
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

        assert!(error.contains("/bin/ls"), "{error}");
        let records = seen.lock().expect("never poisoned").clone();
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].level, Level::Warn);
        assert_eq!(records[0].target, COMMAND_TARGET);
        assert_eq!(field(&records[0], "status"), "permission-denied");
        assert_eq!(field(&records[0], "argv"), "<hidden>");
        assert!(
            !format!("{records:?}").contains("--secret-argument"),
            "{records:?}"
        );
    }

    #[test]
    fn a_denied_http_start_reaches_the_log_file_while_the_console_is_off() {
        let collector = Collector::new(false);
        let (mut state, seen) = state_with_file_mirror(&collector);

        let error = state
            .start_http(HttpRequest {
                url: "https://other.test/page".into(),
                method: WitMethod::Get,
                headers: vec![],
                body: None,
                timeout_ms: None,
                max_body_size: None,
                insecure_tls: false,
            })
            .expect_err("the origin is not granted");

        assert!(error.contains("other.test"), "{error}");
        let records = seen.lock().expect("never poisoned").clone();
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].level, Level::Warn);
        assert_eq!(records[0].target, HTTP_TARGET);
        assert!(
            records[0].message.contains("start failed"),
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
            requests: Some(Arc::new(RequestTable::new(
                Arc::new(AtomicU64::new(0)),
                FakeClock::new(),
                move |completion| {
                    ready
                        .lock()
                        .expect("the sender lock is never poisoned")
                        .send(completion)
                        .expect("the test listens");
                },
            ))),
            ..GadgetState::default_for_test()
        };
        super::super::test_support::edit_caps(&mut state, |caps| {
            caps.http = Some(Arc::new(HttpCap::new(vec![server.base_url()])));
        });

        let id = state
            .start_http(HttpRequest {
                url: server.url("/submit"),
                method: WitMethod::Post,
                headers: vec![("x-torchsnap-test".into(), "yes".into())],
                body: Some(b"payload".to_vec()),
                timeout_ms: None,
                max_body_size: None,
                insecure_tls: false,
            })
            .expect("the origin is granted");
        completions
            .recv_timeout(Duration::from_secs(10))
            .expect("the request completes");

        mock.assert();
        let response = state
            .take_http(id)
            .expect("the outcome is ready")
            .expect("the server answers");
        assert_eq!(response.status, 202);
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
            requests: Some(Arc::clone(&table)),
            ..GadgetState::default_for_test()
        };
        (state, table)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_start_in_a_session_call_belongs_to_the_session() {
        let session = crate::views::SessionId(1);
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

        table.close_owner(crate::views::SessionId(1));

        assert_eq!(table.open_requests(), 1);
    }

    #[test]
    fn a_start_in_a_call_with_no_owner_is_refused() {
        let (mut state, table) = state_for(None);

        let refused = state.start_sleep(100).expect_err("no owner, no start");

        assert!(refused.contains("a call made for the gadget"), "{refused}");
        assert_eq!(table.open_requests(), 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_start_for_a_session_that_ended_is_refused_with_its_reason() {
        let session = crate::views::SessionId(1);
        let (mut state, table) = state_for(Some(RequestOwner::Session(session)));
        table.close_owner(session);

        let refused = state.start_sleep(100).expect_err("the view is closed");

        assert_eq!(refused, "the view is closed");
        assert_eq!(table.open_requests(), 0);
    }

    /// An id by value is only a number: one another table minted, whose
    /// counter started far past every id the caller's table holds, is not
    /// in the caller's table, so it answers as a made-up one does.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_foreign_request_id_behaves_like_a_made_up_one() {
        let (mut state, table) = state_for(Some(RequestOwner::Session(crate::views::SessionId(1))));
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
                Work {
                    kind: Kind::Sleep,
                    future: Box::pin(async {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        Outcome::Slept
                    }),
                    stop: Stop::Drop,
                },
                None,
                RequestOwner::Gadget,
            )
            .expect("the other table starts it");
        assert!(foreign > 1_000);

        let made_up = foreign + 1;
        state.cancel(foreign);
        state.cancel(made_up);
        assert!(state.take_http(foreign).is_none());
        assert!(state.take_http(made_up).is_none());

        assert_eq!(other.open_requests(), 1, "the other table's request stays");
        assert_eq!(table.open_requests(), 1, "so does the caller's own");
    }
}
