// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shortcut registration and presses.

use crate::GadgetHost;
use crate::shortcuts::LAUNCHER_SHORTCUT_LABEL;
use crate::shortcuts::run_shortcut_reactor;
use crate::test_support::host_fixture::*;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use tokio::sync::mpsc;
use torchsnap_base::console::Collector;
use torchsnap_base::settings::keys::GlobalShortcut;
use torchsnap_base::settings::keys::SettingKey as _;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::commands::types::ActionOutcome;
use torchsnap_gadget_services::host_api::commands::types::Effect;
use torchsnap_gadget_services::host_api::host::testing::{
    RecordingHost, RegisterBehaviour, RegisterScript,
};
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;

// =========================================================
// Shortcut registration
// =========================================================

fn registered_keys(services: &RecordingHost) -> Vec<String> {
    services
        .registrations
        .lock()
        .expect("not poisoned")
        .iter()
        .map(|(key, _)| key.clone())
        .collect()
}

#[test]
fn the_launcher_and_active_gadget_shortcuts_are_registered_and_announced() {
    let mut fixture = fixture();
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(None),
    }));

    fixture.host.register_all_shortcuts();

    assert_eq!(
        registered_keys(&fixture.services),
        vec!["global_shortcut", "gadgets.things.openShortcut"]
    );
    assert!(fixture.services.calls().is_empty());
    assert!(fixture.host.shortcut_problems().is_empty());
}

#[test]
fn a_gadget_that_is_switched_off_registers_no_shortcut() {
    let mut fixture = fixture();
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(None),
    }));
    fixture.host.slots[0]
        .enabled
        .store(false, Ordering::Relaxed);

    fixture.host.register_all_shortcuts();

    assert_eq!(registered_keys(&fixture.services), vec!["global_shortcut"]);
}

#[test]
fn pressing_the_launcher_shortcut_calls_the_launcher_hook() {
    let fixture = fixture();
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
    fixture.host.register_all_shortcuts();

    press(&fixture.services, GlobalShortcut::KEY);

    assert!(
        fixture
            .services
            .calls()
            .contains(&"on_launcher_shortcut".to_string())
    );
}

/// Press the shortcut of a gadget that answers with `outcome`.
/// Returns the calls the host services saw and the records written.
fn press_shortcut_answering(
    outcome: ActionOutcome,
) -> (Vec<String>, Vec<Arc<torchsnap_base::console::Record>>) {
    let (calls, records, _fixture) = press_shortcut_answering_in(outcome);
    (calls, records)
}

#[test]
fn a_gadget_shortcut_that_asks_for_a_view_shows_the_launcher_on_it() {
    let (calls, records) = press_shortcut_answering(outcome_of(vec![open_view("main")]));

    assert!(
        calls.contains(&"show_view things main None None".to_string()),
        "{calls:?}"
    );
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_shortcuts_view_keeps_the_argument_and_the_query_it_asked_for() {
    let request = Effect::OpenView(
        torchsnap_gadget_services::host_api::commands::types::ViewRequest::named("main")
            .argument("h7")
            .query("2+"),
    );
    let (calls, _) = press_shortcut_answering(outcome_of(vec![request]));

    assert!(
        calls.contains(&r#"show_view things main Some("h7") Some("2+")"#.to_string()),
        "{calls:?}"
    );
}

#[test]
fn a_gadget_shortcut_without_effects_leaves_the_launcher_alone() {
    let (calls, records) = press_shortcut_answering(ActionOutcome::none());

    assert!(calls.is_empty(), "{calls:?}");
    assert_eq!(records.len(), 0, "{records:#?}");
}

/// A host with one [`ShortcutGadget`], whose shortcut opens a view, and
/// the console of that host.
fn fixture_with_a_shortcut() -> (Fixture, Collector) {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(Some(outcome_of(vec![open_view("main")]))),
    }));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    (fixture, collector)
}

fn trigger_lines(collector: &Collector) -> Vec<Arc<torchsnap_base::console::Record>> {
    let mut records = collector.records();
    records.retain(|record| record.target == "shortcuts.trigger");
    records
}

#[test]
fn a_shortcut_triggered_by_name_does_what_its_key_press_does() {
    let (fixture, collector) = fixture_with_a_shortcut();

    fixture.host.trigger_shortcut("things", "open");

    assert_eq!(
        fixture.services.calls(),
        ["show_view things main None None"]
    );
    assert!(trigger_lines(&collector).is_empty());
}

#[test]
fn a_name_no_active_gadget_has_is_reported_once_and_does_nothing() {
    let unknown = |gadget: &str, shortcut: &str, active: bool| {
        let (fixture, collector) = fixture_with_a_shortcut();
        fixture.host.slots[0]
            .enabled
            .store(active, Ordering::Relaxed);
        fixture.host.trigger_shortcut(gadget, shortcut);
        assert!(fixture.services.calls().is_empty());
        let records = trigger_lines(&collector);
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
        records[0].message.clone()
    };

    assert_eq!(
        unknown("others", "open", true),
        r#"Found nothing to trigger: no active gadget "others" has a shortcut "open""#
    );
    assert_eq!(
        unknown("things", "close", true),
        r#"Found nothing to trigger: no active gadget "things" has a shortcut "close""#
    );
    assert_eq!(
        unknown("things", "open", false),
        r#"Found nothing to trigger: no active gadget "things" has a shortcut "open""#
    );
}

#[test]
fn a_gadget_shortcut_opens_the_settings_section_of_its_gadget() {
    let (calls, records) = press_shortcut_answering(ActionOutcome::open_settings());

    assert_eq!(calls, ["show_settings Some(\"things\")"]);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_gadget_shortcut_drops_the_effects_that_need_a_launcher_with_one_warn_each() {
    for effect in [
        Effect::Dismiss,
        Effect::CloseView,
        Effect::ShowMessage("m".into()),
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
    ] {
        let name = effect.name();
        let (calls, records) = press_shortcut_answering(outcome_of(vec![effect]));

        assert!(calls.is_empty(), "{name}: {calls:?}");
        assert_eq!(records.len(), 1, "{name}: {records:#?}");
        assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
        assert_eq!(records[0].gadget.as_deref(), Some("things"));
        assert!(
            records[0].message.contains(name) && records[0].message.contains("shortcut"),
            "{}",
            records[0].message
        );
    }
}

#[test]
fn a_thousand_repeats_of_a_dropped_effect_write_one_warn_with_the_count() {
    let (calls, records) = press_shortcut_answering(outcome_of(vec![Effect::CloseView; 1_000]));

    assert!(calls.is_empty(), "{calls:?}");
    assert_eq!(records.len(), 1, "{} records", records.len());
    assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
    assert!(
        records[0].message.contains("1000") && records[0].message.contains("close"),
        "{}",
        records[0].message
    );
}

#[test]
fn different_dropped_effects_write_one_warn_each_in_the_order_they_came() {
    let (_, records) = press_shortcut_answering(outcome_of(vec![
        Effect::CloseView,
        Effect::ShowMessage("a".into()),
        Effect::CloseView,
        Effect::ShowMessage("b".into()),
        Effect::CloseView,
    ]));

    assert_eq!(records.len(), 2, "{records:#?}");
    assert!(records[0].message.contains("3") && records[0].message.contains("close"));
    assert!(
        records[1].message.contains("2") && records[1].message.contains("show-message"),
        "{}",
        records[1].message
    );
}

#[test]
fn a_failing_gadget_shortcut_handler_does_not_reach_the_host() {
    let mut fixture = fixture();
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(None),
    }));
    fixture.host.register_all_shortcuts();

    press(&fixture.services, "gadgets.things.openShortcut");

    assert!(fixture.services.calls().is_empty());
}

#[test]
fn a_combo_the_services_refuse_becomes_a_rejected_problem_for_its_key() {
    let mut fixture = fixture();
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(None),
    }));
    fixture
        .services
        .refuse
        .lock()
        .expect("not poisoned")
        .insert(
            "gadgets.things.openShortcut".to_string(),
            "held by another app".to_string(),
        );

    fixture.host.register_all_shortcuts();

    assert_eq!(registered_keys(&fixture.services), vec!["global_shortcut"]);
    assert!(matches!(
        fixture
            .host
            .shortcut_problems()
            .get("gadgets.things.openShortcut"),
        Some(ShortcutProblem::Rejected { error }) if error.to_string() == "held by another app"
    ));
}

#[test]
fn a_missing_or_invalid_launcher_combo_is_a_problem_and_nothing_is_registered() {
    let fixture = fixture();

    fixture.host.register_all_shortcuts();
    assert_eq!(
        fixture.host.shortcut_problems().get(GlobalShortcut::KEY),
        Some(&ShortcutProblem::Missing)
    );

    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("NotAKey+++"));
    fixture.host.register_all_shortcuts();
    assert!(matches!(
        fixture.host.shortcut_problems().get(GlobalShortcut::KEY),
        Some(ShortcutProblem::Invalid { .. })
    ));
    assert!(registered_keys(&fixture.services).is_empty());
}

// =========================================================
// Registration the host could not carry out, and the reactor
// =========================================================

/// A fixture with a launcher combo and one `ShortcutGadget` per id,
/// each with its own combo, so no two collide.
fn fixture_with_shortcuts(gadgets: &[(&'static str, &str)]) -> Fixture {
    let mut fixture = fixture();
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
    for (id, combo) in gadgets {
        fixture.store.set(
            &format!("gadgets.{id}.openShortcut"),
            serde_json::json!(combo),
        );
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: gid(id),
            on_press: Mutex::new(None),
        }));
    }
    fixture
}

fn script(fixture: &Fixture, script: impl Fn(usize) -> RegisterBehaviour + Send + Sync + 'static) {
    let script: RegisterScript = Arc::new(script);
    *fixture
        .services
        .register_script
        .lock()
        .expect("not poisoned") = Some(script);
}

fn rejection(fixture: &Fixture, key: &str) -> Option<String> {
    match fixture.host.shortcut_problems().remove(key) {
        Some(ShortcutProblem::Rejected { error }) => Some(error.to_string()),
        _ => None,
    }
}

fn current_thread_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a current-thread runtime builds")
}

/// The pieces of a reactor test: the host behind an `Arc`, and the channel the test owns, so that dropping the sender
/// ends the loop.
struct Reactor {
    host: Arc<GadgetHost>,
    signals: mpsc::Sender<()>,
    receiver: mpsc::Receiver<()>,
    /// The directory of the host's fixture, see [`TestHost`].
    _dir: tempfile::TempDir,
}

fn reactor_of(fixture: Fixture) -> (Reactor, Arc<RecordingHost>) {
    let (signals, receiver) = mpsc::channel(1);
    let recording = Arc::clone(&fixture.services);
    (
        Reactor {
            host: Arc::new(fixture.host),
            signals,
            receiver,
            _dir: fixture.dir,
        },
        recording,
    )
}

#[test]
fn the_reactor_does_not_starve_other_tasks_while_registering() {
    let fixture = fixture_with_shortcuts(&[]);
    let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let (entered, entered_receiver) = tokio::sync::oneshot::channel::<()>();
    let entered = Mutex::new(Some(entered));
    let recorded = Arc::clone(&order);
    script(&fixture, move |_| {
        recorded.lock().expect("not poisoned").push("registering");
        if let Some(entered) = entered.lock().expect("not poisoned").take() {
            torchsnap_base::best_effort::discard(entered.send(()), "the test waits for it");
        }
        // The bound is a safety net: a reactor that blocks its only
        // thread here makes the wait run out instead of hanging.
        let released = gate
            .lock()
            .expect("not poisoned")
            .recv_timeout(std::time::Duration::from_secs(2))
            .is_ok();
        recorded.lock().expect("not poisoned").push(if released {
            "released"
        } else {
            "timed out"
        });
        RegisterBehaviour::Apply
    });
    let reactor = reactor_of(fixture).0;

    // The reactor and this future share the runtime's one thread. The
    // registration itself runs where `torchsnap_base::runtime::spawn_blocking`
    // puts it, on the process-wide runtime's pool.
    current_thread_runtime().block_on(async {
        let task = tokio::spawn(run_shortcut_reactor(reactor.host, reactor.receiver));
        reactor.signals.send(()).await.expect("the reactor listens");
        entered_receiver.await.expect("the registration started");
        order.lock().expect("not poisoned").push("other ran");
        release.send(()).expect("the registration waits");
        drop(reactor.signals);
        task.await.expect("the reactor ended");
    });

    assert_eq!(
        *order.lock().expect("not poisoned"),
        vec!["registering", "other ran", "released"]
    );
}

#[test]
fn an_unanswered_registration_keeps_what_did_not_change() {
    let fixture = fixture_with_shortcuts(&[("a", "Alt+KeyA"), ("b", "Alt+KeyB")]);
    fixture
        .services
        .refuse
        .lock()
        .expect("not poisoned")
        .insert(
            "gadgets.a.openShortcut".to_string(),
            "held by another app".to_string(),
        );
    script(&fixture, |call| match call {
        0 => RegisterBehaviour::Apply,
        _ => RegisterBehaviour::Unanswered { applied: false },
    });
    fixture.host.register_all_shortcuts();
    assert_eq!(
        rejection(&fixture, "gadgets.a.openShortcut").as_deref(),
        Some("held by another app")
    );

    // The launcher combo changes and a gadget with a combo of its own
    // appears, then the host does not answer.
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+KeyL"));
    let mut fixture = fixture;
    fixture
        .store
        .set("gadgets.c.openShortcut", serde_json::json!("Alt+KeyC"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("c"),
        on_press: Mutex::new(None),
    }));
    fixture.host.register_all_shortcuts();

    assert_eq!(
        rejection(&fixture, "gadgets.a.openShortcut").as_deref(),
        Some("held by another app"),
        "an unchanged key keeps the state it had"
    );
    assert_eq!(
        rejection(&fixture, "gadgets.b.openShortcut"),
        None,
        "an unchanged key that worked still does"
    );
    for changed in [GlobalShortcut::KEY, "gadgets.c.openShortcut"] {
        assert_eq!(
            rejection(&fixture, changed).as_deref(),
            Some("the app did not answer in time"),
            "{changed} was not registered"
        );
    }
    assert!(fixture.services.calls().is_empty());
}

#[test]
fn a_planning_problem_survives_an_unanswered_registration() {
    let fixture = fixture_with_shortcuts(&[("a", "Alt+Space")]);
    script(&fixture, |_| RegisterBehaviour::Unanswered {
        applied: false,
    });

    fixture.host.register_all_shortcuts();

    assert_eq!(
        fixture
            .host
            .shortcut_problems()
            .get("gadgets.a.openShortcut"),
        Some(&ShortcutProblem::TakenBy {
            label: LAUNCHER_SHORTCUT_LABEL.to_string()
        })
    );
}

#[test]
fn a_first_registration_that_is_not_answered_marks_every_requested_key() {
    let fixture = fixture_with_shortcuts(&[("a", "Alt+KeyA")]);
    script(&fixture, |_| RegisterBehaviour::Unanswered {
        applied: false,
    });

    fixture.host.register_all_shortcuts();

    for key in [GlobalShortcut::KEY, "gadgets.a.openShortcut"] {
        assert_eq!(
            rejection(&fixture, key).as_deref(),
            Some("the app did not answer in time"),
            "{key}"
        );
    }
    assert_eq!(fixture.host.shortcut_problems().len(), 2);
}

#[test]
fn the_reactor_tries_once_more_after_an_unanswered_registration() {
    let fixture = fixture_with_shortcuts(&[]);
    fixture
        .services
        .refuse
        .lock()
        .expect("not poisoned")
        .insert(
            GlobalShortcut::KEY.to_string(),
            "held by another app".to_string(),
        );
    script(&fixture, |call| match call {
        1 => RegisterBehaviour::Unanswered { applied: true },
        _ => RegisterBehaviour::Apply,
    });
    fixture.host.register_all_shortcuts();
    assert!(rejection(&fixture, GlobalShortcut::KEY).is_some());
    // The OS lets go of the combo, and the next registration does not
    // answer in time although it registered.
    fixture
        .services
        .refuse
        .lock()
        .expect("not poisoned")
        .clear();
    let (reactor, services) = reactor_of(fixture);
    let host = Arc::clone(&reactor.host);

    current_thread_runtime().block_on(async {
        let task = tokio::spawn(run_shortcut_reactor(reactor.host, reactor.receiver));
        reactor.signals.send(()).await.expect("the reactor listens");
        drop(reactor.signals);
        task.await.expect("the reactor ended");
    });

    assert!(host.shortcut_problems().is_empty(), "the retry settled it");
    assert_eq!(
        services
            .register_calls
            .load(std::sync::atomic::Ordering::SeqCst),
        3
    );
    assert_eq!(
        services
            .registrations
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>(),
        vec![GlobalShortcut::KEY]
    );
}

#[test]
fn the_reactor_does_not_retry_a_retry() {
    let fixture = fixture_with_shortcuts(&[]);
    script(&fixture, |_| RegisterBehaviour::Unanswered {
        applied: false,
    });
    let (reactor, services) = reactor_of(fixture);

    current_thread_runtime().block_on(async {
        let task = tokio::spawn(run_shortcut_reactor(reactor.host, reactor.receiver));
        reactor.signals.send(()).await.expect("the reactor listens");
        drop(reactor.signals);
        task.await.expect("the reactor ended");
    });

    assert_eq!(
        services
            .register_calls
            .load(std::sync::atomic::Ordering::SeqCst),
        2,
        "one round and one retry"
    );
}

#[test]
fn the_reactor_survives_a_registration_that_panics() {
    let fixture = fixture_with_shortcuts(&[]);
    let (entered, entered_receiver) = tokio::sync::oneshot::channel::<()>();
    let entered = Mutex::new(Some(entered));
    script(&fixture, move |call| {
        if call == 0 {
            if let Some(entered) = entered.lock().expect("not poisoned").take() {
                torchsnap_base::best_effort::discard(entered.send(()), "the test waits for it");
            }
            return RegisterBehaviour::Panic;
        }
        RegisterBehaviour::Apply
    });
    let (reactor, services) = reactor_of(fixture);

    current_thread_runtime().block_on(async {
        let task = tokio::spawn(run_shortcut_reactor(reactor.host, reactor.receiver));
        reactor.signals.send(()).await.expect("the reactor listens");
        // The second signal comes while the first registration runs,
        // after the loop drained its queue, so it is a round of its own.
        entered_receiver.await.expect("the registration started");
        reactor.signals.send(()).await.expect("the reactor listens");
        drop(reactor.signals);
        task.await.expect("the reactor ended");
    });

    assert_eq!(
        services
            .register_calls
            .load(std::sync::atomic::Ordering::SeqCst),
        2
    );
    assert_eq!(
        services.registrations.lock().expect("not poisoned").len(),
        1
    );
}
