// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::GadgetHost;
use crate::lifecycle::SlotChange;
use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::{MockGadget, rows_only};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::commands::types::{
    ActionAnswer, ActionOutcome, GadgetResponse, InlineAnswer, InlineOffer, NothingRan,
    SearchMessage,
};
use torchsnap_gadget_services::host_api::gadget_contract::Gadget;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;
use torchsnap_gadget_services::host_api::search_order::SearchOrder;
use torchsnap_gadget_services::host_api::sinks::ResultSink;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Actions;
use torchsnap_ui_kit::Slot;
use torchsnap_ui_kit::components::horizontal_divider;

fn offer(owner: &str, key: &str, score: u32) -> InlineOffer {
    InlineOffer {
        owner: gid(owner),
        key: key.to_owned(),
        title: key.to_owned(),
        score,
        actions: Actions::new(),
        content: horizontal_divider(),
        icons: Default::default(),
        markdown: Default::default(),
        images: Default::default(),
    }
}

fn winner_of(pool: &InlinePool, bundled: &[&str]) -> Option<String> {
    pool.winner(|id| bundled.contains(&id.as_str()))
        .map(|offer| offer.owner.to_string())
}

#[test]
fn an_empty_pool_has_no_winner() {
    assert_eq!(winner_of(&InlinePool::default(), &[]), None);
}

#[test]
fn the_highest_score_wins() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("a"), Some(offer("a", "k", 400)));
    pool.offer(&gid("b"), Some(offer("b", "k", 900)));
    pool.offer(&gid("c"), Some(offer("c", "k", 500)));
    assert_eq!(winner_of(&pool, &[]), Some("b".to_owned()));
}

#[test]
fn a_bundled_gadget_wins_a_tie_even_when_its_id_sorts_later() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("aaa"), Some(offer("aaa", "k", 1_000)));
    pool.offer(
        &gid("app-torchsnap-calculator"),
        Some(offer("app-torchsnap-calculator", "k", 1_000)),
    );
    assert_eq!(
        winner_of(&pool, &["app-torchsnap-calculator"]),
        Some("app-torchsnap-calculator".to_owned())
    );
    assert_eq!(winner_of(&pool, &[]), Some("aaa".to_owned()));
}

#[test]
fn a_tie_among_gadgets_of_one_kind_goes_to_the_lower_id() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("zz"), Some(offer("zz", "k", 700)));
    pool.offer(&gid("mm"), Some(offer("mm", "k", 700)));
    assert_eq!(winner_of(&pool, &[]), Some("mm".to_owned()));
    assert_eq!(winner_of(&pool, &["zz", "mm"]), Some("mm".to_owned()));
}

#[test]
fn a_higher_score_beats_a_bundled_gadget() {
    let mut pool = InlinePool::default();
    pool.offer(
        &gid("app-torchsnap-calculator"),
        Some(offer("app-torchsnap-calculator", "k", 500)),
    );
    pool.offer(&gid("other"), Some(offer("other", "k", 501)));
    assert_eq!(
        winner_of(&pool, &["app-torchsnap-calculator"]),
        Some("other".to_owned())
    );
}

#[test]
fn a_later_offer_replaces_the_earlier_one_of_the_same_gadget() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("a"), Some(offer("a", "first", 100)));
    pool.offer(&gid("a"), Some(offer("a", "second", 100)));
    let winner = pool.winner(|_| false).expect("a winner");
    assert_eq!(winner.key, "second");
}

#[test]
fn taking_an_offer_back_lets_the_next_best_win() {
    let mut pool = InlinePool::default();
    pool.offer(&gid("a"), Some(offer("a", "k", 900)));
    pool.offer(&gid("b"), Some(offer("b", "k", 100)));
    pool.offer(&gid("a"), None);
    assert_eq!(winner_of(&pool, &[]), Some("b".to_owned()));
    pool.offer(&gid("b"), None);
    assert_eq!(winner_of(&pool, &[]), None);
}

// =========================================================
// The command of the inline view on screen
// =========================================================

/// The inline view of a search that shows `(owner, key, serial)`, whose
/// primary action runs `command`.
fn showing(owner: &str, key: &str, serial: u64, command: &str) -> InlineChoice {
    let mut shown = offer(owner, key, 1);
    shown.actions = Actions::new().primary("Do", command.to_owned());
    InlineChoice {
        shown: Some((serial, Arc::new(shown))),
        ..InlineChoice::default()
    }
}

#[test]
fn the_command_of_a_filled_inline_slot_is_found_by_owner_key_and_serial() {
    let inline = showing("calc", "answer", 7, "copy");
    assert_eq!(
        inline.command(&gid("calc"), "answer", 7, Slot::Primary),
        Ok("copy".to_owned())
    );
}

#[test]
fn an_empty_slot_is_named_apart_from_a_stale_inline() {
    let inline = showing("calc", "answer", 7, "copy");
    assert_eq!(
        inline.command(&gid("calc"), "answer", 7, Slot::Secondary),
        Err(NothingRan::EmptySlot)
    );
}

#[test]
fn another_serial_key_or_owner_finds_nothing() {
    let inline = showing("calc", "answer", 7, "copy");
    for (owner, key, serial) in [
        ("calc", "answer", 6),
        ("calc", "other", 7),
        ("other", "answer", 7),
    ] {
        assert_eq!(
            inline.command(&gid(owner), key, serial, Slot::Primary),
            Err(NothingRan::Gone),
            "{owner} {key} {serial}"
        );
    }
}

#[test]
fn without_a_view_on_screen_no_command_is_found() {
    assert_eq!(
        InlineChoice::default().command(&gid("calc"), "answer", 7, Slot::Primary),
        Err(NothingRan::Gone)
    );
}

// =========================================================
// Inline views
// =========================================================

fn inline_offer(owner: &str, key: &str, score: u32) -> InlineOffer {
    InlineOffer {
        owner: gid(owner),
        key: key.to_owned(),
        title: format!("{owner} says"),
        score,
        actions: Actions::new().primary("Run", format!("{owner}-run")),
        content: torchsnap_ui_kit::components::horizontal_divider(),
        icons: Default::default(),
        markdown: Default::default(),
        images: Default::default(),
    }
}

fn offering(owner: &str, key: &str, score: u32) -> GadgetResponse {
    GadgetResponse {
        inline: Some(InlineAnswer::Offer(Box::new(inline_offer(
            owner, key, score,
        )))),
        results: None,
    }
}

fn taking_back() -> GadgetResponse {
    GadgetResponse {
        inline: None,
        results: None,
    }
}

/// A gadget that answers with the next of its scripted answers and
/// repeats the last one, and writes down every command it runs. It
/// keeps the crash hook the host gives it, and its next search can be
/// held.
struct ScriptedGadget {
    id: GadgetId,
    prefixes: Vec<String>,
    answers: Mutex<Vec<GadgetResponse>>,
    ran: Arc<Mutex<Vec<String>>>,
    hook: Mutex<Option<torchsnap_gadget_services::host_api::gadget_contract::CrashHook>>,
    gate: Mutex<SearchGate>,
}

impl ScriptedGadget {
    fn new(id: &str, answers: Vec<GadgetResponse>) -> Arc<Self> {
        Arc::new(Self {
            id: gid(id),
            prefixes: Vec::new(),
            answers: Mutex::new(answers),
            ran: Arc::default(),
            hook: Mutex::default(),
            gate: Mutex::default(),
        })
    }

    fn with_prefix(id: &str, prefix: &str, answers: Vec<GadgetResponse>) -> Arc<Self> {
        Arc::new(Self {
            id: gid(id),
            prefixes: vec![prefix.to_owned()],
            answers: Mutex::new(answers),
            ran: Arc::default(),
            hook: Mutex::default(),
            gate: Mutex::default(),
        })
    }

    fn ran(&self) -> Vec<String> {
        self.ran.lock().expect("not poisoned").clone()
    }

    /// Call the hook the host installed, as a crashed gadget does.
    fn crash(&self) -> bool {
        let hook = self
            .hook
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host installed a crash hook");
        hook("wasm trap: unreachable".to_owned())
    }

    /// The next `search` announces itself and waits to be released.
    fn hold_next_search(&self) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        *self.gate.lock().expect("not poisoned") = SearchGate {
            entered: Some(entered_tx),
            release: Some(release_rx),
        };
        (entered_rx, release_tx)
    }
}

impl Gadget for ScriptedGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(self.prefixes.as_slice())
    }

    fn may_offer_inline(&self) -> bool {
        true
    }

    fn search(
        &self,
        _query: &str,
        _prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        let gate = std::mem::take(&mut *self.gate.lock().expect("not poisoned"));
        if let Some(entered) = gate.entered {
            torchsnap_base::best_effort::discard(entered.send(()), "the test listens");
        }
        if let Some(release) = gate.release {
            release
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the test releases the search");
        }
        let mut answers = self.answers.lock().expect("not poisoned");
        if answers.len() > 1 {
            Some(answers.remove(0))
        } else {
            answers.first().cloned()
        }
    }

    fn execute(
        &self,
        command: &str,
        _stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<ActionOutcome> {
        self.ran
            .lock()
            .expect("not poisoned")
            .push(command.to_owned());
        Ok(ActionOutcome::none())
    }
}

/// A started host over `gadgets` (each with the kind it was loaded
/// from), and the notes clock a test moves.
fn inline_host(
    gadgets: Vec<(Arc<ScriptedGadget>, GadgetSourceKind)>,
) -> (
    TestHost,
    Arc<torchsnap_gadget_runtime::runtime::clock::FakeClock>,
    Arc<RecordingHost>,
) {
    let mut fixture = fixture();
    for (gadget, kind) in gadgets {
        let links = fixture.add_gadget_of_kind(Arc::clone(&gadget) as Arc<dyn Gadget>, kind);
        *gadget.hook.lock().expect("not poisoned") = Some(links.crash_hook);
    }
    let services = Arc::clone(&fixture.services);
    fixture.host.initialize();
    let clock = torchsnap_gadget_runtime::runtime::clock::FakeClock::new();
    fixture.host.set_notes_clock(
        Arc::clone(&clock) as Arc<dyn torchsnap_gadget_runtime::runtime::clock::Clock>
    );
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    for slot in &host.slots {
        slot.mark_running();
    }
    let host = TestHost {
        host,
        dir: fixture.dir,
    };
    (host, clock, services)
}

fn only(lines: &[String], start: &str) -> Vec<String> {
    lines
        .iter()
        .filter(|line| line.starts_with(start))
        .cloned()
        .collect()
}

#[test]
fn the_best_inline_of_all_gadgets_is_the_last_one_sent() {
    let (host, _, _) = inline_host(vec![
        (
            ScriptedGadget::new("a", vec![offering("a", "k", 400)]),
            GadgetSourceKind::User,
        ),
        (
            ScriptedGadget::new("b", vec![offering("b", "k", 900)]),
            GadgetSourceKind::User,
        ),
    ]);
    let (_, lines) = search_messages(&host, "anything");
    let inlines = only(&lines, "inline");
    assert_eq!(
        inlines.last().map(String::as_str),
        Some("inline b/k"),
        "{lines:?}"
    );
    assert!(!inlines.contains(&"inline none".to_owned()), "{lines:?}");
    assert_eq!(lines.last().map(String::as_str), Some("done"));
}

// =========================================================
// When the definitive "no inline" goes out
// =========================================================

/// The lines of a fan-out search over `quick` and a [`RefreshGadget`]
/// that holds its answer, read once `inline none` arrived (or the
/// wait for it ran out) and before the held gadget answers.
fn lines_while_a_slow_gadget_answers(quick: MockGadget) -> Vec<String> {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(quick));
    let (slow, _sink_slot) = RefreshGadget::new();
    fixture.add_gadget(Arc::clone(&slow) as Arc<dyn Gadget>);
    fixture.host.initialize();
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    for slot in &host.slots {
        slot.mark_running();
    }
    let (entered, release) = slow.hold_next_search();
    let (sink, received, arrived) = collecting_sink();
    let searching = Arc::clone(&host);
    let search = std::thread::spawn(move || {
        torchsnap_base::runtime::block_on(searching.search("q", sink));
    });
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the search reaches the slow gadget");

    // Well inside the 10 s the held gadget waits for its release, so
    // a search that sends nothing yet fails on the lines, not on the
    // gadget giving up.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !messages_of(&received).contains(&"inline none".to_owned()) {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if arrived.recv_timeout(left).is_err() {
            break;
        }
    }
    let lines = messages_of(&received);
    release.send(()).expect("the slow gadget waits");
    search.join().expect("the search does not panic");
    lines
}

#[test]
fn an_inline_gadget_answering_nothing_sends_the_none_before_a_slow_gadget_answers() {
    let lines = lines_while_a_slow_gadget_answers(MockGadget::new("calc").with_inline_permission());
    assert_eq!(only(&lines, "inline"), ["inline none"], "{lines:?}");
}

#[test]
fn an_inline_gadget_answering_without_a_view_sends_the_none_before_a_slow_gadget_answers() {
    let lines = lines_while_a_slow_gadget_answers(
        MockGadget::new("calc")
            .with_inline_permission()
            .with_search_response(taking_back()),
    );
    assert_eq!(only(&lines, "inline"), ["inline none"], "{lines:?}");
}

#[test]
fn without_an_inline_gadget_the_none_follows_the_catalog_batch() {
    let lines = lines_while_a_slow_gadget_answers(MockGadget::new("plain"));
    assert_eq!(lines, ["results ", "inline none"]);
}

#[test]
fn a_search_without_an_inline_sends_one_definitive_none_before_done() {
    let (host, _, _) = inline_host(vec![(
        ScriptedGadget::new("a", vec![rows_only(vec![])]),
        GadgetSourceKind::User,
    )]);
    let (_, lines) = search_messages(&host, "anything");
    assert_eq!(only(&lines, "inline"), ["inline none"], "{lines:?}");
    let n = lines.len();
    assert_eq!(&lines[n - 2..], ["inline none", "done"]);
}

#[test]
fn an_empty_query_sends_no_inline_message() {
    let (host, _, _) = inline_host(vec![]);
    let (_, lines) = search_messages(&host, "");
    assert_eq!(lines, ["done"]);
}

#[test]
fn a_tie_goes_to_a_bundled_gadget_even_when_its_id_sorts_later() {
    let tied = || {
        vec![
            (
                ScriptedGadget::new("aaa", vec![offering("aaa", "k", 1_000)]),
                GadgetSourceKind::User,
            ),
            (
                ScriptedGadget::new(
                    "app-torchsnap-calculator",
                    vec![offering("app-torchsnap-calculator", "k", 1_000)],
                ),
                GadgetSourceKind::System,
            ),
        ]
    };
    let (host, _, _) = inline_host(tied());
    let (_, lines) = search_messages(&host, "x");
    assert_eq!(
        only(&lines, "inline").last().map(String::as_str),
        Some("inline app-torchsnap-calculator/k")
    );
}

#[test]
fn a_user_gadget_with_the_id_of_a_bundled_one_is_not_bundled() {
    // A release-shaped host has no development ids: a user gadget
    // called `app-torchsnap-calculator` is somebody else's.
    let (host, _, _) = inline_host(vec![
        (
            ScriptedGadget::new("aaa", vec![offering("aaa", "k", 1_000)]),
            GadgetSourceKind::User,
        ),
        (
            ScriptedGadget::new(
                "app-torchsnap-calculator",
                vec![offering("app-torchsnap-calculator", "k", 1_000)],
            ),
            GadgetSourceKind::User,
        ),
    ]);
    let (_, lines) = search_messages(&host, "x");
    assert_eq!(
        only(&lines, "inline").last().map(String::as_str),
        Some("inline aaa/k")
    );
}

#[test]
fn a_development_gadget_is_bundled_only_when_bundled_toml_lists_it() {
    let build = |listed: &[&str]| {
        let (host, _, _) = inline_host(vec![
            (
                ScriptedGadget::new("aaa", vec![offering("aaa", "k", 1_000)]),
                GadgetSourceKind::User,
            ),
            (
                ScriptedGadget::new(
                    "app-torchsnap-calculator",
                    vec![offering("app-torchsnap-calculator", "k", 1_000)],
                ),
                GadgetSourceKind::Dev,
            ),
        ]);
        host.set_bundled_dev_ids(listed.iter().map(|id| gid(id)).collect());
        let (_, lines) = search_messages(&host, "x");
        only(&lines, "inline").last().cloned()
    };
    assert_eq!(
        build(&["app-torchsnap-calculator"]).as_deref(),
        Some("inline app-torchsnap-calculator/k")
    );
    assert_eq!(build(&[]).as_deref(), Some("inline aaa/k"));
}

#[test]
fn the_prefix_path_offers_the_inline_of_its_one_gadget() {
    let (host, _, _) = inline_host(vec![(
        ScriptedGadget::with_prefix("calc", "=", vec![offering("calc", "k", 10)]),
        GadgetSourceKind::User,
    )]);
    let (_, lines) = search_messages(&host, "=1+1");
    assert_eq!(only(&lines, "inline"), ["inline calc/k"], "{lines:?}");
}

#[test]
fn a_refresh_that_changes_the_winner_sends_it_flagged_and_one_that_takes_it_back_sends_none() {
    let gadget = ScriptedGadget::new(
        "r",
        vec![
            offering("r", "first", 500),
            offering("r", "second", 500),
            taking_back(),
        ],
    );
    let (host, _, _) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("r")));
    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("r")));

    let lines = messages_of(&received);
    assert_eq!(
        only(&lines, "inline"),
        [
            "inline r/first",
            "inline r/second (refreshed)",
            "inline none"
        ],
        "{lines:?}"
    );
}

#[test]
fn a_refresh_with_the_same_inline_sends_nothing() {
    let gadget = ScriptedGadget::new("r", vec![offering("r", "k", 500)]);
    let (host, _, _) = inline_host(vec![(gadget, GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("r")));
    assert_eq!(only(&messages_of(&received), "inline"), ["inline r/k"]);
}

#[test]
fn a_refresh_answer_without_rows_still_updates_the_inline() {
    let gadget = ScriptedGadget::new("r", vec![offering("r", "a", 500), offering("r", "b", 500)]);
    let (host, _, _) = inline_host(vec![(gadget, GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("r")));
    let lines = messages_of(&received);
    assert_eq!(
        only(&lines, "inline").last().map(String::as_str),
        Some("inline r/b (refreshed)")
    );
    assert!(
        only(&lines, "refreshed").is_empty(),
        "no rows tree, no rows batch: {lines:?}"
    );
}

#[test]
fn a_refused_inline_costs_a_note_once_per_two_seconds_and_never_the_rows() {
    let refused = || GadgetResponse {
        inline: Some(InlineAnswer::Refused(
            "an inline view needs a title that shows something".into(),
        )),
        results: Some(vec![entry_of("row")]),
    };
    let (host, clock, _) = inline_host(vec![(
        ScriptedGadget::new("calc", vec![refused()]),
        GadgetSourceKind::User,
    )]);

    let (_, first) = search_messages(&host, "a");
    assert!(first.contains(&"results row".to_owned()), "{first:?}");
    assert_eq!(
        only(&first, "note"),
        ["note calc an inline view needs a title that shows something"]
    );

    let (_, second) = search_messages(&host, "ab");
    assert!(
        only(&second, "note").is_empty(),
        "inside the window: {second:?}"
    );
    assert!(second.contains(&"results row".to_owned()));

    clock.advance(std::time::Duration::from_secs(2));
    let (_, third) = search_messages(&host, "abc");
    assert_eq!(only(&third, "note").len(), 1, "{third:?}");
}

#[test]
fn running_the_inline_hands_its_command_to_the_gadget_that_drew_it() {
    let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900)]);
    let (host, _, _) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");

    host.execute_inline(&gid("calc"), "answer", serial, Slot::Primary, None)
        .expect("runs");

    assert_eq!(gadget.ran(), ["calc-run"]);
}

#[test]
fn running_an_action_of_an_inline_view_is_recorded_by_its_key() {
    let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900)]);
    let mut fixture = fixture();
    let collector = torchsnap_base::console::Collector::new(true);
    fixture.host.set_console(collector.log());
    let links = fixture.add_gadget_of_kind(
        Arc::clone(&gadget) as Arc<dyn Gadget>,
        GadgetSourceKind::User,
    );
    *gadget.hook.lock().expect("not poisoned") = Some(links.crash_hook);
    fixture.host.initialize();
    fixture.host.slots[0].mark_running();
    let host = Arc::new(fixture.host);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");

    host.execute_inline(&gid("calc"), "answer", serial, Slot::Primary, None)
        .expect("runs");

    let ran: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.execute")
        .map(|record| (record.level, record.message.to_string()))
        .collect();
    assert_eq!(
        ran,
        [(
            torchsnap_base::console::Level::Debug,
            "Ran an action of the inline view answer".to_owned()
        )]
    );
}

#[test]
fn a_failed_action_of_the_inline_view_writes_one_warning_by_its_key() {
    let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900)]);
    let mut fixture = fixture();
    let collector = torchsnap_base::console::Collector::new(true);
    fixture.host.set_console(collector.log());
    let links = fixture.add_gadget_of_kind(
        Arc::clone(&gadget) as Arc<dyn Gadget>,
        GadgetSourceKind::User,
    );
    *gadget.hook.lock().expect("not poisoned") = Some(links.crash_hook);
    fixture.host.initialize();
    fixture.host.slots[0].mark_running();
    let host = Arc::new(fixture.host);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");
    host.slots[0].mark_enabled(false);

    host.execute_inline(&gid("calc"), "answer", serial, Slot::Primary, None)
        .expect_err("the gadget is off");

    let written: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.execute")
        .collect();
    assert_eq!(written.len(), 1, "{written:#?}");
    assert_eq!(written[0].level, torchsnap_base::console::Level::Warn);
    assert_eq!(
        written[0].message,
        "Could not run an action of the inline view answer: gadget `calc` is disabled"
    );
}

#[test]
fn an_inline_that_is_not_the_one_on_screen_runs_nothing() {
    let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900)]);
    let (host, _, _) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");

    for (key, serial, slot, why) in [
        ("answer", serial + 1, Slot::Primary, NothingRan::Gone),
        ("other", serial, Slot::Primary, NothingRan::Gone),
        ("answer", serial, Slot::Secondary, NothingRan::EmptySlot),
    ] {
        let answer = host
            .execute_inline(&gid("calc"), key, serial, slot, None)
            .expect("a stale inline is dropped quietly");
        assert_eq!(answer, ActionAnswer::NothingRan(why));
    }
    assert!(gadget.ran().is_empty());

    // A new search drops the inline of the old one.
    let _ = search_messages(&host, "qq");
    host.execute_inline(&gid("calc"), "answer", serial, Slot::Primary, None)
        .expect("dropped quietly");
    assert!(
        gadget.ran().is_empty(),
        "the serial belongs to the earlier search"
    );
}

#[test]
fn a_withdrawn_inline_runs_nothing_for_a_key_press_still_on_its_way() {
    let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900), taking_back()]);
    let (host, _, _) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("calc")));
    assert_eq!(
        only(&messages_of(&received), "inline")
            .last()
            .map(String::as_str),
        Some("inline none")
    );
    let answer = host
        .execute_inline(&gid("calc"), "answer", serial, Slot::Primary, None)
        .expect("a withdrawn inline is dropped quietly");

    assert_eq!(answer, ActionAnswer::NothingRan(NothingRan::Gone));
    assert!(gadget.ran().is_empty(), "{:?}", gadget.ran());
}

/// A sink that notes, for each inline message, whether `host` held its
/// lock of its search while the message went out.
fn lock_watching_sink(host: &Arc<GadgetHost>) -> (Arc<dyn ResultSink>, Arc<Mutex<Vec<String>>>) {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = Arc::clone(&seen);
    let host = Arc::downgrade(host);
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            if let SearchMessage::Inline(view) = &message
                && let Some(host) = host.upgrade()
            {
                let held = host.current.is_locked();
                let name = view
                    .as_ref()
                    .map_or("none".to_owned(), |view| view.offer.key.clone());
                kept.lock()
                    .expect("not poisoned")
                    .push(format!("{name} {}", if held { "held" } else { "free" }));
            }
            Ok(())
        },
    );
    (sink, seen)
}

/// Two answers that pick winners one after the other must reach the
/// launcher in that order, or it shows a view the host no longer
/// holds. Each message goes out under the lock that picked it, so a
/// later pick waits for the earlier send.
#[test]
fn every_inline_message_goes_out_under_the_lock_that_picked_it() {
    let refreshed = ScriptedGadget::new(
        "r",
        vec![offering("r", "first", 500), offering("r", "second", 500)],
    );
    let prefixed = ScriptedGadget::with_prefix("p", "=", vec![offering("p", "sum", 900)]);
    let (host, _, _) = inline_host(vec![
        (refreshed, GadgetSourceKind::User),
        (prefixed, GadgetSourceKind::User),
    ]);
    let (sink, seen) = lock_watching_sink(&host);

    torchsnap_base::runtime::block_on(host.search("q", Arc::clone(&sink)));
    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("r")));
    torchsnap_base::runtime::block_on(host.search("=1", Arc::clone(&sink)));
    torchsnap_base::runtime::block_on(host.search("=", Arc::clone(&sink)));

    let seen = seen.lock().expect("not poisoned").clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|line| line.ends_with(" held")), "{seen:?}");
}

// =========================================================
// An inline view whose gadget stops
// =========================================================

/// [`inline_host`] whose gadgets also hold a place in the start
/// order, as gadgets that started do.
fn started_inline_host(
    gadgets: Vec<(Arc<ScriptedGadget>, GadgetSourceKind)>,
) -> (TestHost, Arc<RecordingHost>) {
    let (host, _, services) = inline_host(gadgets);
    for slot in &host.slots {
        slot.note_start();
    }
    (host, services)
}

fn last_inline(received: &Received) -> Option<String> {
    only(&messages_of(received), "inline").last().cloned()
}

#[test]
fn turning_off_the_gadget_whose_inline_shows_brings_up_the_next_offer() {
    let first = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
    let (host, _) = started_inline_host(vec![
        (Arc::clone(&first), GadgetSourceKind::User),
        (
            ScriptedGadget::new("b", vec![offering("b", "k", 400)]),
            GadgetSourceKind::User,
        ),
    ]);
    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("an inline was sent");
    assert_eq!(last_inline(&received).as_deref(), Some("inline a/k"));

    host.apply_setting_change("enabled.a", serde_json::json!(false));

    assert_eq!(
        last_inline(&received).as_deref(),
        Some("inline b/k (refreshed)")
    );
    host.execute_inline(&gid("a"), "k", serial, Slot::Primary, None)
        .expect("a withdrawn inline is dropped quietly");
    assert!(first.ran().is_empty(), "{:?}", first.ran());
}

#[test]
fn a_crashed_gadgets_inline_leaves_the_screen() {
    let gadget = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
    let (host, _) = started_inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");

    let mut queued = host
        .restart_rx
        .lock()
        .expect("not poisoned")
        .take()
        .expect("no host task listens");
    for _ in 0..3 {
        gadget.crash();
    }
    while queued.try_recv().is_ok() {}
    assert!(gadget.crash(), "the fourth crash turns the gadget off");
    // As the host's task delivers what the hook queued.
    queued.try_recv().expect("the hook queued a change");
    host.slots[0].submit(SlotChange::Restart, serde_json::Value::Null);

    assert_eq!(last_inline(&received).as_deref(), Some("inline none"));
}

#[test]
fn a_restart_takes_the_crashed_gadgets_inline_off_the_screen() {
    let gadget = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
    let (host, _) = started_inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (received, _) = search_messages(&host, "q");

    assert!(!gadget.crash(), "the gadget is started again");
    host.slots[0].submit(SlotChange::Restart, serde_json::Value::Null);

    assert_eq!(last_inline(&received).as_deref(), Some("inline none"));
}

#[test]
fn an_answer_that_arrives_after_its_gadget_stopped_offers_nothing() {
    let gadget = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
    let (host, _) = started_inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
    let (entered, release) = gadget.hold_next_search();
    let (sink, received, _arrived) = collecting_sink();
    let searching = Arc::clone(&host);
    let search = std::thread::spawn(move || {
        torchsnap_base::runtime::block_on(searching.search("q", sink));
    });
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the search reaches the gadget");

    host.apply_setting_change("enabled.a", serde_json::json!(false));
    release.send(()).expect("the search waits");
    search.join().expect("the search does not panic");

    let lines = messages_of(&received);
    assert!(
        !lines.iter().any(|line| line.starts_with("inline a/")),
        "{lines:?}"
    );
}

#[test]
fn withdrawing_after_the_search_ended_sends_nothing() {
    let (host, _) = started_inline_host(vec![(
        ScriptedGadget::new("a", vec![offering("a", "k", 900)]),
        GadgetSourceKind::User,
    )]);
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(host.search("q", Arc::clone(&sink)));
    host.end_search(&sink);
    let sent = messages_of(&received);

    host.apply_setting_change("enabled.a", serde_json::json!(false));

    assert_eq!(messages_of(&received), sent);
}

#[test]
fn a_withdrawal_into_a_closed_sink_ends_the_search() {
    let (host, _) = started_inline_host(vec![
        (
            ScriptedGadget::new("a", vec![offering("a", "k", 900)]),
            GadgetSourceKind::User,
        ),
        (
            ScriptedGadget::new("b", vec![offering("b", "k", 400)]),
            GadgetSourceKind::User,
        ),
    ]);
    let open = Arc::new(AtomicBool::new(true));
    let still_open = Arc::clone(&open);
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |_message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            if still_open.load(Ordering::SeqCst) {
                Ok(())
            } else {
                Err(torchsnap_gadget_services::host_api::sinks::SinkClosed)
            }
        },
    );
    torchsnap_base::runtime::block_on(host.search("q", sink));
    assert!(
        host.current.ticket(&gadget_rows("b")).is_some(),
        "the search is on screen"
    );
    open.store(false, Ordering::SeqCst);

    host.apply_setting_change("enabled.a", serde_json::json!(false));

    assert!(
        host.current.ticket(&gadget_rows("b")).is_none(),
        "the search ended"
    );
}

#[test]
fn a_host_that_is_gone_withdraws_nothing() {
    let (host, _) = started_inline_host(vec![(
        ScriptedGadget::new("a", vec![offering("a", "k", 900)]),
        GadgetSourceKind::User,
    )]);
    let (received, _) = search_messages(&host, "q");
    let sent = messages_of(&received);
    let hub = Arc::clone(&host.refresh);
    drop(host);

    hub.withdraw(&gid("a"));

    assert_eq!(messages_of(&received), sent);
}

/// A gadget that offers an inline view to every search, and whose
/// `enable()` waits for the test and then fails.
struct FailingStart {
    entered: Mutex<std::sync::mpsc::Sender<()>>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    ran: Arc<Mutex<Vec<String>>>,
}

impl Gadget for FailingStart {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("failing"));
        &ID
    }

    fn enable(&self) -> anyhow::Result<()> {
        torchsnap_base::best_effort::discard(
            self.entered.lock().expect("not poisoned").send(()),
            "the test listens",
        );
        self.release
            .lock()
            .expect("not poisoned")
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the test releases the start");
        anyhow::bail!("the start fails")
    }

    fn search(
        &self,
        _query: &str,
        _prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        Some(offering("failing", "k", 900))
    }

    fn execute(&self, command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        self.ran
            .lock()
            .expect("not poisoned")
            .push(command.to_owned());
        Ok(ActionOutcome::none())
    }
}

#[test]
fn an_inline_offered_during_a_start_that_fails_leaves_the_screen() {
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let ran: Arc<Mutex<Vec<String>>> = Arc::default();
    let mut fixture = fixture();
    fixture.add_gadget_of_kind(
        Arc::new(FailingStart {
            entered: Mutex::new(entered_tx),
            release: Mutex::new(release_rx),
            ran: Arc::clone(&ran),
        }),
        GadgetSourceKind::User,
    );
    fixture.host.initialize();
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    let starting = Arc::clone(&host);
    let start = std::thread::spawn(move || starting.slots[0].start());
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the start began");

    let (received, _) = search_messages(&host, "q");
    let serial = last_inline_serial(&received).expect("the starting gadget offered");
    release.send(()).expect("the start waits");
    start.join().expect("the start does not panic");

    assert_eq!(last_inline(&received).as_deref(), Some("inline none"));
    host.execute_inline(&gid("failing"), "k", serial, Slot::Primary, None)
        .expect("a withdrawn inline is dropped quietly");
    assert!(ran.lock().expect("not poisoned").is_empty());
}

fn last_inline_serial(received: &Received) -> Option<u64> {
    received
        .lock()
        .expect("not poisoned")
        .iter()
        .rev()
        .find_map(|message| match message {
            SearchMessage::Inline(Some(view)) => Some(view.serial),
            _ => None,
        })
}
