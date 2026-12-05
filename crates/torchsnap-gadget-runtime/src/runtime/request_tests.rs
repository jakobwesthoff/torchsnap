// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The `requests` imports, end to end
//
// Drives the `async-gadget` fixture, which is built on the SDK, through a
// real runtime and a real request table. An action starts a task, the
// task starts a request, and the tests look at what the host did with it:
// the grant checks, the caps, the cancel, the stamp a completion carries.
// =========================================================

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use torchsnap_gadget_manifest::test_support::gid;

use crate::bindings::exports::torchsnap::gadget::gadget_events::GadgetUpdate;
use crate::bindings::torchsnap::gadget::ui_types::Effect;
use torchsnap_caps::{CommandCap, HttpCap, ProvisionedCaps, WebsiteMetadataCap};
use torchsnap_console::testing::quiet_console;
use torchsnap_gadget_source::argv_matcher::{CompiledArgvConstraint, CompiledCommandRule};

use super::WasmRuntime;
use super::clock::Clock;
use super::host::test_support::edit_caps;
use super::instance::WasmGadgetInstance;
use super::lane::{Event, Queued};
use super::requests::{Completion, RequestTable, Stamp};
use super::state::GadgetState;
use crate::runtime::clock::FakeClock;

const ASYNC_GADGET_WASM: &[u8] =
    include_bytes!("../../tests/fixtures/async-gadget/async_gadget.wasm");

const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

struct Rig {
    _runtime: Arc<WasmRuntime>,
    instance: WasmGadgetInstance,
    completions: mpsc::Receiver<Completion>,
    clock: Arc<FakeClock>,
}

/// The fixture enabled under capabilities `edit` changed from the test
/// defaults (an http cap that permits no origin, a command cap without a
/// rule, no lookup). A start that needs a grant the gate would have refused
/// at load, such as a lookup without the grant, is not reached here.
fn rig_with(edit: impl FnOnce(&mut ProvisionedCaps)) -> Rig {
    let runtime = WasmRuntime::new().expect("runtime construction succeeds");
    let component = runtime.compile_shared(ASYNC_GADGET_WASM);
    let mut state = GadgetState::default_for_test();
    edit_caps(&mut state, |caps| {
        caps.command = Some(Arc::new(CommandCap::from_compiled_rules(
            Vec::new(),
            std::env::temp_dir(),
        )));
    });
    edit_caps(&mut state, edit);
    let instance = runtime
        .instantiate(
            &gid("async-gadget"),
            &component,
            &quiet_console(),
            state.caps().clone(),
        )
        .expect("instantiate the async fixture");

    let clock = FakeClock::new();
    let (sender, completions) = mpsc::channel();
    let sender = Mutex::new(sender);
    let table = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        clock.clone(),
        move |completion| {
            sender
                .lock()
                .expect("the sender lock is never poisoned")
                .send(completion)
                .expect("the test listens");
        },
    ));
    instance.set_requests(table);
    instance.enable().expect("the fixture enables");
    // The first update hands over what `start` and the boot task asked for,
    // and the boot task's own completion has nothing left to tell.
    let first = instance
        .update(&[])
        .expect("the first call does not trap")
        .expect("the gadget answers its first update");
    assert!(matches!(
        first.effects.concat().as_slice(),
        [Effect::RerunQuery]
    ));
    while completions.try_recv().is_ok() {}
    Rig {
        _runtime: runtime,
        instance,
        completions,
        clock,
    }
}

fn rig() -> Rig {
    rig_with(|_| {})
}

fn queued(event: Event, stamp: Option<Stamp>) -> Queued {
    Queued { event, stamp }
}

impl Rig {
    fn update(&self, events: &[Queued]) -> GadgetUpdate {
        self.instance
            .update(events)
            .expect("the call does not trap")
            .expect("the gadget answers")
    }

    /// Runs the action `mode` with the stamp `stamp`.
    fn act_stamped(&self, mode: &str, stamp: Option<Stamp>) -> GadgetUpdate {
        let command = serde_json::json!({ "Do": mode }).to_string();
        self.update(&[queued(Event::Action(command), stamp)])
    }

    fn act(&self, mode: &str) -> GadgetUpdate {
        self.act_stamped(mode, None)
    }

    fn next_completion(&self) -> Completion {
        self.completions
            .recv_timeout(WAIT_TIMEOUT)
            .expect("a completion should arrive")
    }

    /// Tells the gadget of a completion, with the stamp it carried.
    fn deliver(&self, completion: Completion) -> GadgetUpdate {
        self.update(&[queued(Event::Completed(completion.id), completion.stamp)])
    }

    /// The lines the fixture logged, oldest first: the values of its stats
    /// facts, which a facts tree in rows lays out as label, value, label, …
    fn log(&self) -> Vec<String> {
        use torchsnap_gadget_ui_host::{Caps, FromWire, Root};
        let tree = self
            .instance
            .stats("log")
            .expect("the call does not trap")
            .expect("the gadget answers");
        let tree = torchsnap_ui_kit::Primitive::<String>::from_wire(
            &tree.into(),
            Root::Stats,
            &Caps::HOST,
        )
        .expect("the log is a facts tree");
        crate::test_trees::texts(&tree)
            .into_iter()
            .skip(1)
            .step_by(2)
            .collect()
    }

    /// The table the instance's requests live in.
    fn table(&self) -> Arc<RequestTable> {
        self.instance
            .with_state_mut(|state| state.requests.clone())
            .expect("the rig installs a table")
    }

    fn stamp(&self, value: u64) -> Stamp {
        Stamp {
            value,
            user_event_at: self.clock.now(),
        }
    }
}

fn rejected(log: &[String]) -> usize {
    log.iter().filter(|line| line.contains("rejected")).count()
}

// =========================================================
// gadget-events reaches the guest
// =========================================================

#[test]
fn the_fixture_describes_itself_through_gadget_events() {
    let rig = rig();

    let info = rig.instance.describe().expect("describe answers");

    assert_eq!(info.prefixes, ["as:"]);
}

#[test]
fn an_action_with_no_task_comes_back_with_no_effects() {
    let rig = rig();

    let update = rig.act("problem");

    assert_eq!(update.effects.len(), 1);
    assert!(
        matches!(update.effects[0].as_slice(), [Effect::ReportProblem(text)] if text == "it broke")
    );
}

// =========================================================
// Sleeps
// =========================================================

#[test]
fn a_sleep_completes_and_its_message_runs_in_the_call_that_is_told_of_it() {
    let rig = rig();

    let started = rig.act("sleep-dismiss");
    assert!(started.effects.is_empty(), "nothing yet");
    let completion = rig.next_completion();
    let update = rig.deliver(completion);

    assert!(matches!(
        update.effects.concat().as_slice(),
        [Effect::Dismiss]
    ));
    assert_eq!(rig.log(), vec!["slept".to_owned()]);
}

#[test]
fn a_completion_whose_request_was_cancelled_after_the_lane_looked_never_reaches_the_guest() {
    let rig = rig();
    rig.act("sleep-dismiss");
    let completion = rig.next_completion();
    // The lane looked at the table and queued the completion. The cancel
    // lands before the call holds the store.
    rig.table().cancel(completion.id);

    let update = rig.deliver(completion);

    assert!(update.effects.is_empty(), "{:?}", update.effects);
    assert!(rig.log().is_empty(), "the guest was told: {:?}", rig.log());
}

#[test]
fn a_cancelled_completion_does_not_hide_the_ones_told_with_it() {
    let rig = rig();
    rig.act("sleep-dismiss");
    let cancelled = rig.next_completion();
    rig.act("sleep-refresh");
    let alive = rig.next_completion();
    rig.table().cancel(cancelled.id);

    let update = rig.update(&[
        queued(Event::Completed(cancelled.id), None),
        queued(Event::Completed(alive.id), None),
    ]);

    assert!(matches!(
        update.effects.concat().as_slice(),
        [Effect::RerunQuery]
    ));
    assert_eq!(rig.log(), vec!["slept refresh".to_owned()]);
}

#[test]
fn a_sleep_cap_of_sixteen_refuses_the_seventeenth_start() {
    let rig = rig();

    rig.act("sleeps:20");

    assert_eq!(rejected(&rig.log()), 4);
}

#[test]
fn cancelling_a_task_frees_its_request_slot() {
    let rig = rig();
    rig.act("sleep-long");
    rig.act("sleeps:16");
    assert_eq!(rejected(&rig.log()), 1, "the long sleep holds one slot");

    let rig = self::rig();
    rig.act("sleep-long");
    rig.act("cancel-long");
    rig.act("sleeps:16");

    assert_eq!(
        rejected(&rig.log()),
        0,
        "the cancelled sleep gave its slot back"
    );
}

#[test]
fn a_start_with_no_table_is_refused() {
    let rig = rig();
    rig.instance.with_state_mut(|state| state.requests = None);

    rig.act("sleeps:2");

    assert_eq!(rejected(&rig.log()), 2);
}

#[test]
fn a_refused_start_does_not_stop_a_message_from_starting_another_task_in_the_same_call() {
    let rig = rig();

    rig.act("refused-then-task");
    // The first task asked a command no rule accepts. Its message started
    // a sleep in the same call, so only 15 more fit.
    rig.act("sleeps:16");

    let log = rig.log();
    assert!(log.contains(&"first rejected".to_owned()), "{log:?}");
    assert_eq!(rejected(&log) - 1, 1, "{log:?}");
}

// =========================================================
// Grants
// =========================================================

#[test]
fn an_http_start_for_an_origin_off_the_grant_is_rejected_and_makes_no_request() {
    let server = httpmock::MockServer::start();
    let page = server.mock(|when, then| {
        when.method(httpmock::Method::GET);
        then.status(200);
    });
    let rig = rig_with(|caps| {
        caps.http = Some(Arc::new(HttpCap::new(vec!["https://granted.test".into()])));
    });

    rig.act(&format!("http:{}", server.url("/page")));

    let log = rig.log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].starts_with("http error"), "{log:?}");
    assert!(log[0].contains("127.0.0.1"), "{log:?}");
    assert_eq!(page.calls(), 0, "the refused request reached the server");
}

#[test]
fn a_request_redirected_off_the_grant_fails_with_permission_denied() {
    let granted = httpmock::MockServer::start();
    let other = httpmock::MockServer::start();
    let _hop = granted.mock(|when, then| {
        when.method(httpmock::Method::GET).path("/start");
        then.status(302).header("location", other.url("/x"));
    });
    let target = other.mock(|when, then| {
        when.method(httpmock::Method::GET).path("/x");
        then.status(200);
    });
    let rig = rig_with(|caps| {
        caps.http = Some(Arc::new(HttpCap::new(vec![granted.base_url()])));
    });

    rig.act(&format!("http:{}", granted.url("/start")));
    rig.deliver(rig.next_completion());

    let log = rig.log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].starts_with("http error"), "{log:?}");
    // The SDK words the error: `not permitted: <origin>`.
    assert!(log[0].contains("not permitted"), "{log:?}");
    assert!(log[0].contains(&other.base_url()), "{log:?}");
    assert_eq!(target.calls(), 0, "the refused hop reached its server");
}

#[test]
fn a_granted_http_request_completes_and_its_status_reaches_the_gadget() {
    let server = httpmock::MockServer::start();
    let _page = server.mock(|when, then| {
        when.method(httpmock::Method::GET).path("/page");
        then.status(204);
    });
    let rig = rig_with(|caps| {
        caps.http = Some(Arc::new(HttpCap::new(vec![server.base_url()])));
    });

    rig.act(&format!("http:{}", server.url("/page")));
    rig.deliver(rig.next_completion());

    assert_eq!(rig.log(), vec!["http 204".to_owned()]);
}

#[test]
fn a_granted_command_runs_and_its_exit_code_reaches_the_gadget() {
    let rig = rig_with(|caps| {
        let rule = CompiledCommandRule {
            binary: "/bin/echo".into(),
            argv: vec![CompiledArgvConstraint::AnyString],
            cwd: None,
            env: vec![],
            bounds: Default::default(),
        };
        caps.command = Some(Arc::new(CommandCap::from_compiled_rules(
            vec![rule],
            std::env::temp_dir(),
        )));
    });

    rig.act("command:/bin/echo");
    rig.deliver(rig.next_completion());

    assert_eq!(rig.log(), vec!["command Some(0)".to_owned()]);
}

#[test]
fn a_granted_metadata_lookup_completes() {
    use torchsnap_network::website_metadata::WebsiteMetadataService;
    use torchsnap_settings::notifier::SettingsNotifier;

    let server = httpmock::MockServer::start();
    let _page = server.mock(|when, then| {
        when.method(httpmock::Method::GET).path("/example.test/");
        then.status(200)
            .header("content-type", "text/html")
            .body("<html><head><title>Example</title></head></html>");
    });
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let notifier = SettingsNotifier::new();
    let base = server.base_url();
    let service = WebsiteMetadataService::new(tmp.path().to_path_buf(), &notifier, 30)
        .expect("construct service")
        .with_url_builder(move |domain, path| format!("{base}/{domain}{path}"));
    let rig = rig_with(|caps| {
        caps.website_metadata = Some(Arc::new(WebsiteMetadataCap::new(Arc::new(service))));
    });

    rig.act("metadata:example.test");
    rig.deliver(rig.next_completion());

    assert_eq!(rig.log(), vec!["metadata answered".to_owned()]);
}

// =========================================================
// Stamps
// =========================================================

fn rig_with_open_http() -> Rig {
    rig_with(|caps| {
        caps.http = Some(Arc::new(HttpCap::open_to_private_addresses(vec![
            "*".into(),
        ])));
    })
}

#[test]
fn a_request_started_in_a_stamped_action_completes_with_that_stamp() {
    let server = httpmock::MockServer::start();
    let _page = server.mock(|when, then| {
        when.method(httpmock::Method::GET);
        then.status(200);
    });
    let rig = rig_with_open_http();
    let stamp = rig.stamp(5);

    rig.act_stamped(&format!("http:{}", server.url("/")), Some(stamp));

    assert_eq!(rig.next_completion().stamp, Some(stamp));
}

#[test]
fn the_stamp_goes_on_through_a_second_request_started_by_the_completion() {
    let server = httpmock::MockServer::start();
    let _page = server.mock(|when, then| {
        when.method(httpmock::Method::GET);
        then.status(200);
    });
    let rig = rig_with_open_http();
    let stamp = rig.stamp(5);
    rig.act_stamped(&format!("http-twice:{}", server.url("/")), Some(stamp));

    rig.deliver(rig.next_completion());

    assert_eq!(
        rig.next_completion().stamp,
        Some(stamp),
        "the second request inherited the stamp of the first one's completion"
    );
}

#[test]
fn a_sleep_in_the_chain_breaks_the_stamp() {
    let server = httpmock::MockServer::start();
    let _page = server.mock(|when, then| {
        when.method(httpmock::Method::GET);
        then.status(200);
    });
    let rig = rig_with_open_http();
    let stamp = rig.stamp(5);
    rig.act_stamped(&format!("sleep-then-http:{}", server.url("/")), Some(stamp));

    let slept = rig.next_completion();
    assert_eq!(slept.stamp, None, "a sleep's completion carries no stamp");
    rig.deliver(slept);

    assert_eq!(
        rig.next_completion().stamp,
        None,
        "the request after the sleep inherited nothing"
    );
}

#[test]
fn a_request_started_with_no_stamped_event_completes_without_one() {
    let server = httpmock::MockServer::start();
    let _page = server.mock(|when, then| {
        when.method(httpmock::Method::GET);
        then.status(200);
    });
    let rig = rig_with_open_http();

    rig.act(&format!("http:{}", server.url("/")));

    assert_eq!(rig.next_completion().stamp, None);
}
