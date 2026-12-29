// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A view's tasks, driven through the session harness: what the view
//! starts in `open` and `update`, how the test answers the requests, and
//! how the harness judges the effects of the answered tasks.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Effect, Event, OpenRequest, View, ui};

use crate::dark_mode::{self, DarkModeError};
use crate::executor::{self, Owner, RequestError};
use crate::system_actions::{self, SystemAction, SystemActionError};
use crate::testing::{self, Fakes, RequestKind};
use crate::torchsnap::gadget::ui_types::{Event as WitEvent, HostState};
use crate::{Gadget, GadgetEvent, StartContext, http, time, views};

// =========================================================
// A gate: a future that waits until a test or a task opens it. It is how
// the tests make one task wake another, with no request in between.
// =========================================================

#[derive(Default)]
struct GateState {
    open: bool,
    waker: Option<Waker>,
}

#[derive(Clone, Default)]
struct Gate(Rc<RefCell<GateState>>);

impl Gate {
    fn open(&self) {
        let waker = {
            let mut state = self.0.borrow_mut();
            state.open = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn wait(&self) -> GateWait {
        GateWait(self.clone())
    }
}

/// Opens the gate when it is dropped, as a oneshot sender does.
struct OpenOnDrop(Gate);

impl Drop for OpenOnDrop {
    fn drop(&mut self) {
        self.0.open();
    }
}

struct GateWait(Gate);

impl Future for GateWait {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let mut state = (self.0).0.borrow_mut();
        if state.open {
            return Poll::Ready(());
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

thread_local! {
    /// What the gadget and the view did, in order.
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The gate the gadget's and the view's tasks share.
    static GATE: RefCell<Gate> = RefCell::new(Gate::default());
    static CHAIN_RUNS: Cell<u32> = const { Cell::new(0) };
}

fn note(line: impl Into<String>) {
    LOG.with(|log| log.borrow_mut().push(line.into()));
}

fn log() -> Vec<String> {
    LOG.with(|log| std::mem::take(&mut *log.borrow_mut()))
}

fn gate() -> Gate {
    GATE.with(|gate| gate.borrow().clone())
}

fn get(url: &str) -> crate::http::Request {
    crate::http::Request::get(url)
}

async fn body_of(url: &str) -> String {
    match http::fetch(get(url)).await {
        Ok(response) => String::from_utf8_lossy(&response.body).into_owned(),
        Err(error) => format!("error: {error}"),
    }
}

// =========================================================
// The gadget
// =========================================================

struct Shop;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum ShopMsg {
    /// A task that opens the shared gate when it runs.
    OpenGate,
    /// A task that waits for the shared gate.
    WaitForGate,
    Fetch(String),
    Nap(u64),
    Done(String),
}

impl Gadget for Shop {
    type Msg = ShopMsg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<ShopMsg>), String> {
        Ok((Shop, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<ShopMsg>) -> Cmd<ShopMsg> {
        let GadgetEvent::Msg(message) = event else {
            return Cmd::none();
        };
        match message {
            ShopMsg::OpenGate => Cmd::task("open-gate", async {
                gate().open();
                ShopMsg::Done("gate opened".into())
            }),
            ShopMsg::WaitForGate => Cmd::task("wait-for-gate", async {
                gate().wait().await;
                ShopMsg::Done("gadget task woken".into())
            }),
            ShopMsg::Fetch(url) => {
                Cmd::task(
                    "shop-fetch",
                    async move { ShopMsg::Done(body_of(&url).await) },
                )
            }
            ShopMsg::Nap(ms) => Cmd::task("shop-nap", async move {
                let _ = time::sleep(Duration::from_millis(ms)).await;
                ShopMsg::Done("shop napped".into())
            }),
            ShopMsg::Done(text) => {
                note(format!("shop:{text}"));
                Cmd::none()
            }
        }
    }

    fn query(
        &mut self,
        request: &crate::QueryRequest,
    ) -> (torchsnap_gadget_ui::QueryResponse<ShopMsg>, Cmd<ShopMsg>) {
        let query = request.query.as_str();
        if query == "gate" {
            return (
                torchsnap_gadget_ui::QueryResponse::nothing(),
                Cmd::task("search-opens-gate", async {
                    gate().open();
                    ShopMsg::Done("search opened the gate".into())
                }),
            );
        }
        (torchsnap_gadget_ui::QueryResponse::nothing(), Cmd::none())
    }
}

// =========================================================
// The view
// =========================================================

struct Page {
    status: String,
    tasks_at_close: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum PageMsg {
    Fetch(String),
    /// A fetch that replaces the one running under the same key.
    Replace(String),
    Fetched(String),
    /// Says what status the view holds.
    Read,
    /// A fetch whose message starts the next fetch.
    FetchThenFetch(String),
    Second(String),
    NapThenDismiss,
    FetchThenOpenSettings(String),
    FetchThenDismiss(String),
    /// A fetch whose message shows a line.
    FetchThenSay(String),
    Dismiss,
    OpenSettings,
    Say,
    /// A task chain `n` long whose every link finishes at once.
    Chain(u32),
    Chained(u32),
    WaitForGate,
    GateOpened,
    /// A task that holds a guard which opens the gate when the task drops.
    HoldGuard,
    Nap(u64),
    Napped,
    Boom,
    /// Asks the next tick to fetch.
    TickFetch,
    Tick,
    Command(String),
    Lookup(String),
    LockScreen,
    DarkMode(bool),
    Answered(String),
}

impl View for Page {
    const NAME: &'static str = "page";
    type Context = Shop;
    type Msg = PageMsg;

    fn open(_: &Shop, request: OpenRequest) -> Result<(Self, Cmd<PageMsg>), String> {
        let page = Page {
            status: "nothing".into(),
            tasks_at_close: false,
        };
        let cmd = match request.argument.as_deref() {
            Some("boot") => Cmd::task("boot", async {
                PageMsg::Fetched(body_of("https://boot.test/").await)
            }),
            _ => Cmd::none(),
        };
        Ok((page, cmd))
    }

    fn update(&mut self, _: &Shop, event: Event<PageMsg>) -> Cmd<PageMsg> {
        let Event::Msg(message) = event else {
            return Cmd::none();
        };
        match message {
            PageMsg::Fetch(url) | PageMsg::Replace(url) => {
                Cmd::task(
                    "fetch",
                    async move { PageMsg::Fetched(body_of(&url).await) },
                )
            }
            PageMsg::Fetched(body) => {
                self.status = body;
                Cmd::none()
            }
            PageMsg::Read => {
                note(format!("read:{}", self.status));
                Cmd::none()
            }
            PageMsg::FetchThenFetch(url) => {
                Cmd::task("first", async move { PageMsg::Second(body_of(&url).await) })
            }
            PageMsg::Second(first) => {
                self.status = first;
                Cmd::task("second", async {
                    PageMsg::Fetched(body_of("https://second.test/").await)
                })
            }
            PageMsg::NapThenDismiss => Cmd::task("nap", async {
                let _ = time::sleep(Duration::from_secs(1)).await;
                PageMsg::Dismiss
            }),
            PageMsg::FetchThenOpenSettings(url) => Cmd::task("fetch", async move {
                let _ = body_of(&url).await;
                PageMsg::OpenSettings
            }),
            PageMsg::FetchThenDismiss(url) => Cmd::task("fetch", async move {
                let _ = body_of(&url).await;
                PageMsg::Dismiss
            }),
            PageMsg::FetchThenSay(url) => Cmd::task("fetch", async move {
                let _ = body_of(&url).await;
                PageMsg::Say
            }),
            PageMsg::Dismiss => Cmd::dismiss(),
            PageMsg::OpenSettings => Cmd::open_settings(),
            PageMsg::Say => Cmd::show_message("fetched"),
            PageMsg::Chain(0) => Cmd::none(),
            PageMsg::Chain(links) => Cmd::task("chain", async move { PageMsg::Chained(links - 1) }),
            PageMsg::Chained(left) => {
                CHAIN_RUNS.with(|runs| runs.set(runs.get() + 1));
                self.status = format!("chained {left}");
                if left == 0 {
                    Cmd::none()
                } else {
                    Cmd::task("chain", async move { PageMsg::Chained(left - 1) })
                }
            }
            PageMsg::WaitForGate => Cmd::task("gate", async {
                gate().wait().await;
                PageMsg::GateOpened
            }),
            PageMsg::GateOpened => {
                self.status = "gate opened".into();
                Cmd::none()
            }
            PageMsg::HoldGuard => Cmd::task("guard", async {
                let _guard = OpenOnDrop(gate());
                std::future::pending::<()>().await;
                PageMsg::Say
            }),
            PageMsg::Nap(ms) => Cmd::task("nap", async move {
                let _ = time::sleep(Duration::from_millis(ms)).await;
                PageMsg::Napped
            }),
            PageMsg::Napped => {
                note("page napped");
                Cmd::none()
            }
            PageMsg::Boom => Cmd::task("boom", async {
                if true {
                    panic!("the page task panics");
                }
                PageMsg::Say
            }),
            PageMsg::TickFetch => {
                self.status = "tick armed".into();
                Cmd::none()
            }
            PageMsg::Tick => Cmd::task("tick-fetch", async {
                let _ = body_of("https://tick.test/").await;
                PageMsg::Dismiss
            }),
            PageMsg::Command(binary) => Cmd::task("command", async move {
                let outcome = crate::command::run(binary).output().await;
                PageMsg::Answered(format!("{:?}", outcome.map(|done| done.exit_code)))
            }),
            PageMsg::Lookup(domain) => Cmd::task("lookup", async move {
                let outcome = crate::website_metadata::lookup(&domain).await;
                PageMsg::Answered(format!("{}", outcome.is_ok()))
            }),
            PageMsg::LockScreen => Cmd::task("lock", async {
                let outcome = system_actions::run(SystemAction::LockScreen).await;
                PageMsg::Answered(format!("lock: {outcome:?}"))
            }),
            PageMsg::DarkMode(enabled) => Cmd::task("dark-mode", async move {
                let outcome = dark_mode::set(enabled).await;
                PageMsg::Answered(format!("dark mode: {outcome:?}"))
            }),
            PageMsg::Answered(text) => {
                self.status = text;
                Cmd::none()
            }
        }
    }

    fn view(&self) -> ui::Primitive<PageMsg> {
        ui::status_line(ui::Line::sanitized(&self.status))
    }

    fn subscriptions(&self) -> Vec<torchsnap_gadget_ui::Sub<PageMsg>> {
        if self.status == "tick armed" {
            vec![torchsnap_gadget_ui::Sub::every(
                "tick",
                Duration::from_secs(1),
                PageMsg::Tick,
            )]
        } else {
            Vec::new()
        }
    }

    fn close(self, _: &Shop) {
        note(format!(
            "close:cancelled={}",
            Fakes::current().cancelled_requests().len()
        ));
        let _ = self.tasks_at_close;
    }
}

/// A long list the view filters by the query with the matcher, whose
/// texts come from a word a task fetched.
struct Words {
    word: String,
    query: String,
    keys: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum WordsMsg {
    Fetched(String),
}

impl View for Words {
    const NAME: &'static str = "words";
    type Context = Shop;
    type Msg = WordsMsg;

    fn open(_: &Shop, request: OpenRequest) -> Result<(Self, Cmd<WordsMsg>), String> {
        Ok((
            Words {
                word: "alpha".into(),
                query: request.query,
                keys: (0..1_500).map(|n| n.to_string()).collect(),
            },
            Cmd::task("word", async {
                WordsMsg::Fetched(body_of("https://word.test/").await)
            }),
        ))
    }

    fn update(&mut self, _: &Shop, event: Event<WordsMsg>) -> Cmd<WordsMsg> {
        match event {
            Event::Msg(WordsMsg::Fetched(word)) => self.word = word,
            Event::Query(query) => self.query = query,
            _ => {}
        }
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<WordsMsg> {
        let titles: Vec<ui::Line> = self
            .keys
            .iter()
            .map(|key| ui::Line::sanitized(&format!("{} {key}", self.word)))
            .collect();
        let matcher = ui::Matcher::new(&self.query);
        let rows: Vec<_> = matcher
            .rank(&titles, |title| matcher.score(&[title]))
            .into_iter()
            .map(|hit| {
                let title = &titles[hit.index];
                ui::list_entry(ui::ListEntry {
                    title_highlights: matcher.highlights(title.as_str()),
                    ..ui::ListEntry::new(self.keys[hit.index].as_str(), title.clone())
                })
            })
            .collect();
        ui::list(ui::List::new("words", ui::Line::sanitized("Words"), rows))
    }
}

crate::wire_gadget!(ShopWiring for Shop, views: [Page, Words]);

fn fresh() -> testing::TestGadget<Shop> {
    GATE.with(|gate| *gate.borrow_mut() = Gate::default());
    CHAIN_RUNS.with(|runs| runs.set(0));
    log();
    testing::start::<Shop>().expect("starts")
}

fn open_page(
    gadget: &testing::TestGadget<Shop>,
    argument: Option<&str>,
) -> testing::TestSession<Page> {
    let mut request = OpenRequest::new("");
    if let Some(argument) = argument {
        request = request.with_argument(argument);
    }
    testing::open::<Page>(gadget, request).expect("the page opens")
}

fn status(page: &testing::TestSession<Page>) -> String {
    page.texts().into_iter().next().expect("the status")
}

fn host_state() -> HostState {
    HostState {
        resend: false,
        collections: Vec::new(),
        images_missing: Vec::new(),
    }
}

// =========================================================
// What a task starts and how a test answers it
// =========================================================

#[test]
fn a_task_returned_from_open_has_issued_its_start_when_open_returns() {
    let gadget = fresh();

    let page = open_page(&gadget, Some("boot"));

    let pending = page.pending();
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert_eq!(pending[0].kind, RequestKind::Http);
    assert_eq!(pending[0].target, "https://boot.test/");
    assert_eq!(status(&page), "nothing", "the task has not finished");
}

#[test]
fn answering_the_session_request_runs_the_task_and_shows_its_message() {
    let gadget = fresh();
    let mut page = open_page(&gadget, Some("boot"));

    let cmd = page.answer_http(0, testing::http_ok("welcome"));

    assert_eq!(cmd.effects(), []);
    assert_eq!(status(&page), "welcome");
    assert!(page.pending().is_empty());
}

#[test]
fn a_later_session_answers_its_own_requests_and_leaves_an_earlier_ones_alone() {
    let gadget = fresh();
    let first = open_page(&gadget, Some("boot"));
    let mut second = open_page(&gadget, None);
    let _ = second.send(PageMsg::Fetch("https://other.test/".into()));

    let _ = second.answer_http(0, testing::http_ok("hello"));

    assert_eq!(status(&second), "hello");
    assert!(second.pending().is_empty());
    let waiting = first.pending();
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert_eq!(waiting[0].target, "https://boot.test/");
}

#[test]
fn a_failed_request_reaches_the_task_as_an_error_value() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::Fetch("https://a.test/".into()));

    let _ = page.answer_http("https://a.test/", Err(crate::http::HttpError::TimedOut));

    assert!(status(&page).starts_with("error:"), "{}", status(&page));
}

#[test]
fn a_session_answers_its_system_actions() {
    let failure = SystemActionError::Failed("refused".into());
    for outcome in [Ok(()), Err(failure)] {
        let gadget = fresh();
        let mut page = open_page(&gadget, None);
        let _ = page.send(PageMsg::LockScreen);

        let _ = page.answer_system_action("lock-screen", outcome.clone());

        let seen = outcome.map_err(RequestError::Failed);
        assert_eq!(status(&page), format!("lock: {seen:?}"));
        assert!(page.pending().is_empty());
    }
}

#[test]
fn a_session_answers_its_dark_mode_changes() {
    let failure = DarkModeError::Failed("refused".into());
    for outcome in [Ok(()), Err(failure)] {
        let gadget = fresh();
        let mut page = open_page(&gadget, None);
        let _ = page.send(PageMsg::DarkMode(true));

        let _ = page.answer_dark_mode("on", outcome.clone());

        let seen = outcome.map_err(RequestError::Failed);
        assert_eq!(status(&page), format!("dark mode: {seen:?}"));
        assert!(page.pending().is_empty());
    }
}

#[test]
fn a_session_answers_its_commands_and_its_lookups() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::Command("echo".into()));
    let _ = page.send(PageMsg::Lookup("example.com".into()));

    let _ = page.answer_command(
        "echo",
        Ok(crate::command::CommandResult::new(Some(0), "", "")),
    );
    assert_eq!(status(&page), "Ok(Some(0))");
    let _ = page.answer_metadata(
        "example.com",
        Ok(crate::website_metadata::Metadata::Pending),
    );
    assert_eq!(status(&page), "true");
}

#[test]
fn a_replaced_task_key_cancels_the_first_request() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::Fetch("https://a.test/".into()));
    let first = page.pending()[0].id;

    let _ = page.send(PageMsg::Replace("https://b.test/".into()));

    assert_eq!(Fakes::current().cancelled_requests(), [first]);
    let pending = page.pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].target, "https://b.test/");
}

#[test]
fn session_pending_lists_only_the_sessions_requests() {
    let mut gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::Msg(ShopMsg::Fetch("https://shop.test/".into())),
    );
    let _ = page.send(PageMsg::Fetch("https://page.test/".into()));

    let gadget_side: Vec<String> = testing::pending()
        .iter()
        .map(|r| r.target.clone())
        .collect();
    let session_side: Vec<String> = page.pending().iter().map(|r| r.target.clone()).collect();

    assert_eq!(gadget_side, ["https://shop.test/"]);
    assert_eq!(session_side, ["https://page.test/"]);
}

#[test]
fn a_request_started_by_a_message_whose_task_just_finished_is_started_in_the_same_call() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::FetchThenFetch("https://first.test/".into()));

    let _ = page.answer_http(0, testing::http_ok("one"));

    let pending = page.pending();
    assert_eq!(
        pending.len(),
        1,
        "the second task started in the answering call"
    );
    assert_eq!(pending[0].target, "https://second.test/");
    assert_eq!(status(&page), "one");
}

// =========================================================
// The loop of one view call
// =========================================================

#[test]
fn a_completed_event_resumes_its_task_and_the_message_reaches_update_before_the_next_event() {
    let gadget = fresh();
    let page = open_page(&gadget, Some("boot"));
    let id = page.pending()[0].id;
    Fakes::current().finish_http(id, testing::http_ok("welcome"));
    let session = page.id();

    // The host's batch: the completion first, then an action.
    let events = vec![
        WitEvent::Completed(id),
        WitEvent::Action(crate::data::encode(&PageMsg::Read).expect("encodes")),
    ];
    views::update::<Shop, Page>(session, events, &host_state()).expect("the session is open");

    assert_eq!(log(), ["read:welcome"]);
}

#[test]
fn a_chain_of_tasks_runs_sixty_four_rounds_a_call_and_asks_for_the_rest() {
    let gadget = fresh();
    let page = open_page(&gadget, None);
    let session = page.id();
    let action =
        |message: PageMsg| WitEvent::Action(crate::data::encode(&message).expect("encodes"));

    let first =
        views::update::<Shop, Page>(session, vec![action(PageMsg::Chain(70))], &host_state())
            .expect("open");
    assert_eq!(CHAIN_RUNS.with(Cell::get), 64, "one call runs 64 rounds");
    assert_eq!(first.wake, [session], "the session asks to be called again");

    let second = views::update::<Shop, Page>(session, Vec::new(), &host_state()).expect("open");
    assert_eq!(CHAIN_RUNS.with(Cell::get), 70);
    assert!(second.wake.is_empty());
}

#[test]
fn the_harness_finishes_a_chain_beyond_one_calls_rounds() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);

    let _ = page.send(PageMsg::Chain(150));

    assert_eq!(status(&page), "chained 0");
}

#[test]
fn a_chain_in_the_first_event_is_drained_by_the_second_and_asks_no_wake() {
    let gadget = fresh();
    let page = open_page(&gadget, None);
    let session = page.id();
    let action =
        |message: PageMsg| WitEvent::Action(crate::data::encode(&message).expect("encodes"));

    let answer = views::update::<Shop, Page>(
        session,
        vec![action(PageMsg::Chain(70)), action(PageMsg::Read)],
        &host_state(),
    )
    .expect("open");

    assert_eq!(
        CHAIN_RUNS.with(Cell::get),
        70,
        "the second event's drive finished it"
    );
    assert!(answer.wake.is_empty());
}

#[test]
fn a_message_whose_task_finishes_at_once_is_handled_in_the_same_call() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);

    let _ = page.send(PageMsg::Chain(3));

    assert_eq!(status(&page), "chained 0");
    assert_eq!(CHAIN_RUNS.with(Cell::get), 3);
}

#[test]
fn a_task_message_reaches_the_view_so_a_long_filtered_list_is_matched_again() {
    let gadget = fresh();
    let mut words = testing::open::<Words>(&gadget, OpenRequest::new("alpha")).expect("opens");
    assert!(
        words.collection("words").expect("a list").total > 0,
        "every title starts with alpha"
    );

    // The completion is the only event of the call: the texts under the
    // unchanged keys changed, so the matcher must run again.
    let _ = words.answer_http(0, testing::http_ok("beta"));

    assert_eq!(
        words.collection("words").expect("a list").total,
        0,
        "no title matches alpha any more"
    );
}

#[test]
fn closing_a_session_drops_its_tasks_before_the_authors_close() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::Fetch("https://a.test/".into()));
    let request = page.pending()[0].id;

    page.close();

    assert_eq!(log(), ["close:cancelled=1"], "the cancel came first");
    assert_eq!(Fakes::current().cancelled_requests(), [request]);
}

#[test]
fn a_panicking_task_panics_the_call() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = page.send(PageMsg::Boom);
    }));
    let payload = panicked.expect_err("the task's panic leaves the call");
    let text = payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    assert!(text.contains("the page task panics"), "{text}");
    drop(gadget);
}

// =========================================================
// Owners and wakes
// =========================================================

#[test]
fn a_session_task_woken_from_the_gadget_scope_runs_on_the_sessions_next_call_without_events() {
    let mut gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::WaitForGate);
    assert_eq!(status(&page), "nothing");

    // The gadget scope's task opens the gate, which wakes the view's task.
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(ShopMsg::OpenGate));
    let cmd = page.run_woken();

    assert_eq!(cmd.effects(), []);
    assert_eq!(status(&page), "gate opened");
}

#[test]
fn gadget_events_update_names_the_sessions_a_gadget_task_woke() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::WaitForGate);
    let session = page.id();
    let command = crate::data::encode(&ShopMsg::OpenGate).expect("encodes");

    let update =
        crate::adapter::gadget_events_update::<Shop>(crate::test_support::wire_update(vec![
            crate::exports::torchsnap::gadget::gadget_events::GadgetEvent::Action(command),
        ]))
        .expect("the gadget answers");

    assert_eq!(update.wake, [session]);
}

#[test]
fn a_search_whose_gadget_task_wakes_a_session_asks_for_a_gadget_call() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::WaitForGate);

    let response = crate::adapter::query::<Shop>(crate::test_support::wire_request("gate", None));

    assert!(
        response.wake_gadget,
        "the woken session needs a call of the gadget"
    );
}

#[test]
fn a_session_task_is_polled_only_in_a_call_for_its_session() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::WaitForGate);
    gate().open();

    // A gadget-scope drive and a call of another session leave it be.
    executor::run(Owner::Gadget, |_| {});
    executor::run(Owner::Session(page.id() + 1), |_| {});
    assert_eq!(status(&page), "nothing");

    let _ = page.run_woken();
    assert_eq!(status(&page), "gate opened");
}

#[test]
fn closing_a_session_whose_task_a_gadget_task_awaits_leaves_the_gadget_task_woken() {
    let mut gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::HoldGuard);
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(ShopMsg::WaitForGate));
    assert!(!executor::has_ready(Owner::Gadget));

    page.close();

    assert!(
        executor::has_ready(Owner::Gadget),
        "dropping the session's task opened the gate the gadget's task waits on"
    );
}

// =========================================================
// How the harness judges the effects of an answered task
// =========================================================

#[test]
fn a_task_started_by_an_action_may_dismiss_when_its_request_is_answered() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::FetchThenDismiss("https://a.test/".into()));

    let cmd = page.answer_http(0, testing::http_ok("ok"));

    assert_eq!(cmd.effects(), [Effect::Dismiss]);
}

#[test]
#[should_panic(expected = "the host drops the dismiss effect of the view page")]
fn a_sleep_then_dismiss_fails_the_session_test() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::NapThenDismiss);

    let _ = page.elapse(Duration::from_secs(2));
}

#[test]
#[should_panic(expected = "the host drops the open-settings effect of the view page")]
fn open_settings_from_an_answered_task_fails_the_session_test() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::FetchThenOpenSettings("https://a.test/".into()));

    let _ = page.answer_http(0, testing::http_ok("ok"));
}

#[test]
#[should_panic(expected = "the host drops the dismiss effect of the view page")]
fn an_answer_to_a_request_a_tick_started_has_no_stamp() {
    let gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = page.send(PageMsg::TickFetch);
    let _ = page.tick("tick");

    let _ = page.answer_http(0, testing::http_ok("ok"));
}

#[test]
fn elapse_finishes_sleeps_of_the_gadget_and_a_session_in_time_order() {
    let mut gadget = fresh();
    let mut page = open_page(&gadget, None);
    let _ = testing::update(&mut gadget, GadgetEvent::Msg(ShopMsg::Nap(200)));
    let _ = page.send(PageMsg::Nap(100));

    let _ = page.elapse(Duration::from_millis(300));

    assert_eq!(log(), ["page napped", "shop:shop napped"]);
}
