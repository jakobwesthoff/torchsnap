// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The subscriptions of a gadget or a view session
//
// A `gadget-update` or a `view-update` carries the complete list of
// what the gadget or the view listens to. This module turns the list
// into running timers: a key that stays with the same interval keeps
// its phase, a new or changed one starts, a missing one stops. A
// view's selection and setting subscriptions go back to the caller,
// which delivers them; the gadget scope has neither.
// =========================================================

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::bindings::torchsnap::gadget::ui_types::Subscription;
use super::runtime::lane::{TimerCancel, Timers};
use torchsnap_host_api::views::ViewSubscription;

impl From<&Subscription> for ViewSubscription {
    fn from(subscription: &Subscription) -> Self {
        match subscription {
            Subscription::Every(timer) => Self::Every {
                key: timer.key.clone(),
                milliseconds: timer.interval_ms,
            },
            Subscription::Selection => Self::Selection,
            Subscription::Setting(key) => Self::Setting(key.clone()),
            Subscription::Extension(extension) => Self::Extension(extension.kind.clone()),
        }
    }
}

/// Whose list a set applies.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Gadget,
    Session,
}

impl Scope {
    fn owner(self) -> &'static str {
        match self {
            Scope::Gadget => "a gadget",
            Scope::Session => "a view",
        }
    }
}

/// What a session's list asks for beside its timers.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct SessionInterest {
    pub(crate) selection: bool,
    /// The setting keys whose changes the view hears.
    pub(crate) settings: BTreeSet<String>,
    /// One for each entry that entered the list and is not honoured.
    pub(crate) warnings: Vec<String>,
}

/// The shortest period a gadget can ask for.
pub(crate) const MIN_INTERVAL: Duration = Duration::from_millis(50);

/// How many timers one gadget, or one view session, keeps. The ones after
/// it in list order are dropped.
pub(crate) const MAX_TIMERS: usize = 16;

/// What a timer does when it fires: queue a tick for its key. `false`
/// says that nobody listens any more, which ends the timer.
pub(crate) type Fire = Arc<dyn Fn(&str) -> bool + Send + Sync>;

struct Running {
    interval: Duration,
    /// Set when the timer is replaced or removed, so a fire already
    /// scheduled does nothing and does not arm the next one.
    stopped: Arc<AtomicBool>,
    /// Ends the armed fire, so its task does not sleep out the rest of the
    /// old interval. Each fire arms the next and leaves its handle here.
    armed: Arc<Mutex<Option<TimerCancel>>>,
}

impl Running {
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(armed) = self
            .armed
            .lock()
            .expect("the timer lock is never poisoned")
            .take()
        {
            armed.cancel();
        }
    }
}

pub(crate) struct TimerSet {
    timers: Arc<dyn Timers>,
    /// Set by `stop_all`: a list that arrives afterwards (a call that ended
    /// after the gadget was turned off) arms nothing.
    closed: AtomicBool,
    running: Mutex<BTreeMap<String, Running>>,
    /// Keys and cases that were warned about while they stayed in the list.
    warned: Mutex<BTreeSet<String>>,
}

impl TimerSet {
    pub(crate) fn new(timers: Arc<dyn Timers>) -> Self {
        Self {
            timers,
            closed: AtomicBool::new(false),
            running: Mutex::new(BTreeMap::new()),
            warned: Mutex::new(BTreeSet::new()),
        }
    }

    /// Makes the gadget's `list` the running set. Returns the warnings the
    /// call earned: one for each key or case that entered the list and the
    /// host does not honour.
    pub(crate) fn apply(&self, list: &[Subscription], fire: &Fire) -> Vec<String> {
        let list: Vec<ViewSubscription> = list.iter().map(ViewSubscription::from).collect();
        self.apply_scoped(&list, Scope::Gadget, fire).warnings
    }

    /// Makes a view session's `list` the running set, and returns what it
    /// asks for beside timers.
    pub(crate) fn apply_session(&self, list: &[ViewSubscription], fire: &Fire) -> SessionInterest {
        self.apply_scoped(list, Scope::Session, fire)
    }

    fn apply_scoped(
        &self,
        list: &[ViewSubscription],
        scope: Scope,
        fire: &Fire,
    ) -> SessionInterest {
        let mut interest = SessionInterest::default();
        let mut wanted: BTreeMap<String, Duration> = BTreeMap::new();
        let mut in_list: BTreeSet<String> = BTreeSet::new();
        let mut warnings = Vec::new();
        let mut warned = self
            .warned
            .lock()
            .expect("the timer lock is never poisoned");
        let mut note = |name: String, text: String| {
            if warned.insert(name.clone()) {
                warnings.push(text);
            }
            in_list.insert(name);
        };

        for subscription in list {
            match subscription {
                ViewSubscription::Every { key, milliseconds } => {
                    // The first entry of a key wins, so a list that repeats
                    // a key does not flip the interval between two values.
                    if wanted.contains_key(key) {
                        continue;
                    }
                    if wanted.len() >= MAX_TIMERS {
                        note(
                            format!("timer {key}"),
                            format!(
                                "The timer \"{key}\" is dropped: {} keeps at most {MAX_TIMERS} timers",
                                scope.owner()
                            ),
                        );
                        continue;
                    }
                    let interval =
                        Duration::from_millis(u64::from(*milliseconds)).max(MIN_INTERVAL);
                    wanted.insert(key.clone(), interval);
                }
                ViewSubscription::Selection if scope == Scope::Session => {
                    interest.selection = true;
                }
                ViewSubscription::Setting(key) if scope == Scope::Session => {
                    interest.settings.insert(key.clone());
                }
                ViewSubscription::Selection => note(
                    "selection".to_owned(),
                    "The subscription to the selection is dropped: the host does not deliver it yet"
                        .to_owned(),
                ),
                ViewSubscription::Setting(key) => note(
                    format!("setting {key}"),
                    format!(
                        "The subscription to the setting \"{key}\" is dropped: a setting change reaches the gadget as an event anyway"
                    ),
                ),
                ViewSubscription::Extension(kind) => note(
                    format!("extension {kind}"),
                    format!(
                        "The subscription of kind \"{kind}\" is dropped: the host knows no such source"
                    ),
                ),
            }
        }
        warned.retain(|name| in_list.contains(name));
        drop(warned);

        let mut running = self
            .running
            .lock()
            .expect("the timer lock is never poisoned");
        interest.warnings = warnings;
        if self.closed.load(Ordering::SeqCst) {
            return interest;
        }
        running.retain(|key, timer| {
            let keep = wanted.get(key) == Some(&timer.interval);
            if !keep {
                timer.stop();
            }
            keep
        });
        for (key, interval) in wanted {
            if running.contains_key(&key) {
                continue;
            }
            let timer = Running {
                interval,
                stopped: Arc::new(AtomicBool::new(false)),
                armed: Arc::new(Mutex::new(None)),
            };
            arm(
                Arc::clone(&self.timers),
                key.clone(),
                interval,
                (Arc::clone(&timer.stopped), Arc::clone(&timer.armed)),
                Arc::clone(fire),
            );
            running.insert(key, timer);
        }
        interest
    }

    /// Stops every timer.
    pub(crate) fn stop_all(&self) {
        let mut running = self
            .running
            .lock()
            .expect("the timer lock is never poisoned");
        self.closed.store(true, Ordering::SeqCst);
        for timer in running.values() {
            timer.stop();
        }
        running.clear();
    }

    /// The keys of the running timers, for tests.
    #[cfg(test)]
    pub(crate) fn keys(&self) -> Vec<String> {
        self.running
            .lock()
            .expect("the timer lock is never poisoned")
            .keys()
            .cloned()
            .collect()
    }
}

/// Arms the next fire of a timer. A fire that finds its timer stopped does
/// nothing, and one that nobody listens to ends the timer. `control` is the
/// stop flag and the slot for the handle of the armed fire.
fn arm(
    timers: Arc<dyn Timers>,
    key: String,
    interval: Duration,
    control: (Arc<AtomicBool>, Arc<Mutex<Option<TimerCancel>>>),
    fire: Fire,
) {
    let again = Arc::clone(&timers);
    let (stopped, armed) = control;
    let handle = timers.after(interval, {
        let stopped = Arc::clone(&stopped);
        let armed = Arc::clone(&armed);
        Box::new(move || {
            if stopped.load(Ordering::SeqCst) {
                return;
            }
            if fire(&key) {
                arm(again, key, interval, (stopped, armed), fire);
            }
        })
    });
    *armed.lock().expect("the timer lock is never poisoned") = Some(handle);
    // A stop that came between arming and storing the handle found none to
    // cancel.
    if stopped.load(Ordering::SeqCst)
        && let Some(late) = armed
            .lock()
            .expect("the timer lock is never poisoned")
            .take()
    {
        late.cancel();
    }
}

impl Drop for TimerSet {
    fn drop(&mut self) {
        for running in self
            .running
            .get_mut()
            .expect("the timer lock is never poisoned")
            .values()
        {
            running.stop();
        }
    }
}

#[cfg(test)]
#[path = "timer_set_tests.rs"]
mod tests;
