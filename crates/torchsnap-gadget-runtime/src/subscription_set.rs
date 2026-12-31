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
// gadget's clipboard entry is a subscription to the watch, held and
// dropped like a timer. A view's selection and setting subscriptions
// go back to the caller, which delivers them; the gadget scope has
// neither.
// =========================================================

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::bindings::torchsnap::gadget::ui_types::{
    Subscription, TimerPlacement as WireTimerPlacement,
};
use torchsnap_base::recurring::{AfterRun, Placement, RecurringRun, RecurringWork};
use torchsnap_gadget_services::caps::ClipboardWatchCap;
use torchsnap_gadget_services::clipboard_watch::ClipboardSubscription;
use torchsnap_gadget_services::host_api::gadget_status::HostNotes;
use torchsnap_gadget_services::host_api::views::ViewSubscription;
use torchsnap_gadget_ui::TimerPlacement;

impl From<&Subscription> for ViewSubscription {
    fn from(subscription: &Subscription) -> Self {
        match subscription {
            Subscription::Every(timer) => Self::Every {
                key: timer.key.clone(),
                milliseconds: timer.interval_ms,
                placement: match timer.placement {
                    WireTimerPlacement::Spread => TimerPlacement::Spread,
                    WireTimerPlacement::SpreadSoonAfterStart => {
                        TimerPlacement::SpreadSoonAfterStart
                    }
                    WireTimerPlacement::Exactly => TimerPlacement::Exactly,
                },
            },
            Subscription::Selection => Self::Selection,
            Subscription::Setting(key) => Self::Setting(key.clone()),
            Subscription::Clipboard => Self::Clipboard,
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

/// What a running timer was started with. A key that stays with the same
/// interval and placement keeps its run, and with it its phase.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Shape {
    interval: Duration,
    placement: TimerPlacement,
}

impl Shape {
    fn placement(self) -> Placement {
        match self.placement {
            TimerPlacement::Spread => Placement::Spread {
                soon_after_start: false,
            },
            TimerPlacement::SpreadSoonAfterStart => Placement::Spread {
                soon_after_start: true,
            },
            TimerPlacement::Exactly => Placement::Exactly,
        }
    }
}

struct RunningTimer {
    shape: Shape,
    /// Dropping it ends the timer and its armed fire.
    _run: RecurringRun,
}

/// What a gadget's clipboard entry subscribes with.
pub(crate) struct ClipboardSource {
    pub(crate) cap: Arc<ClipboardWatchCap>,
    /// Where a watch that cannot start is noted.
    pub(crate) notes: Option<HostNotes>,
    /// Gets the number of the copy each event stands for.
    pub(crate) changed: Arc<dyn Fn(u64) + Send + Sync>,
}

/// What runs for the last list.
#[derive(Default)]
struct Running {
    timers: BTreeMap<String, RunningTimer>,
    /// Dropping it ends the subscription to the clipboard.
    clipboard: Option<ClipboardSubscription>,
}

pub(crate) struct SubscriptionSet {
    work: RecurringWork,
    /// Set by `stop_all`: a list that arrives afterwards (a call that ended
    /// after the gadget was turned off) arms nothing.
    closed: AtomicBool,
    running: Mutex<Running>,
    /// Keys and cases that were warned about while they stayed in the list.
    warned: Mutex<BTreeSet<String>>,
    /// `None` for a view session and for a gadget without the permission.
    clipboard: Option<ClipboardSource>,
}

impl SubscriptionSet {
    pub(crate) fn new(work: RecurringWork) -> Self {
        Self {
            work,
            closed: AtomicBool::new(false),
            running: Mutex::default(),
            warned: Mutex::new(BTreeSet::new()),
            clipboard: None,
        }
    }

    /// The set of a gadget that may hear of the user's copies.
    pub(crate) fn with_clipboard(mut self, source: Option<ClipboardSource>) -> Self {
        self.clipboard = source;
        self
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
        let mut wanted: BTreeMap<String, Shape> = BTreeMap::new();
        let mut wants_clipboard = false;
        let mut in_list: BTreeSet<String> = BTreeSet::new();
        let mut warnings = Vec::new();
        let mut warned = self
            .warned
            .lock()
            .expect("the subscription lock is never poisoned");
        let mut note = |name: String, text: String| {
            if warned.insert(name.clone()) {
                warnings.push(text);
            }
            in_list.insert(name);
        };

        for subscription in list {
            match subscription {
                ViewSubscription::Every {
                    key,
                    milliseconds,
                    placement,
                } => {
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
                    wanted.insert(
                        key.clone(),
                        Shape {
                            interval,
                            placement: *placement,
                        },
                    );
                }
                ViewSubscription::Clipboard if scope == Scope::Session => note(
                    "clipboard".to_owned(),
                    "The subscription to the clipboard is dropped: a view hears of no copies, the gadget does"
                        .to_owned(),
                ),
                ViewSubscription::Clipboard if self.clipboard.is_none() => note(
                    "clipboard".to_owned(),
                    "The subscription to the clipboard is dropped: the manifest lacks `clipboard-watch = true` under [permissions]"
                        .to_owned(),
                ),
                ViewSubscription::Clipboard => wants_clipboard = true,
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
            .expect("the subscription lock is never poisoned");
        interest.warnings = warnings;
        if self.closed.load(Ordering::SeqCst) {
            return interest;
        }
        match &self.clipboard {
            Some(source) if wants_clipboard => {
                if running.clipboard.is_none() {
                    running.clipboard = Some(
                        source
                            .cap
                            .subscribe(source.notes.clone(), Arc::clone(&source.changed)),
                    );
                }
            }
            _ => running.clipboard = None,
        }
        let timers = &mut running.timers;
        timers.retain(|key, timer| wanted.get(key) == Some(&timer.shape));
        for (key, shape) in wanted {
            if timers.contains_key(&key) {
                continue;
            }
            let fire = Arc::clone(fire);
            let tick_key = key.clone();
            let run = self
                .work
                .register(&key, shape.interval, shape.placement(), move || {
                    if fire(&tick_key) {
                        AfterRun::Again
                    } else {
                        AfterRun::Stop
                    }
                });
            timers.insert(key, RunningTimer { shape, _run: run });
        }
        interest
    }

    /// Stops every timer and ends the subscription to the clipboard.
    pub(crate) fn stop_all(&self) {
        let mut running = self
            .running
            .lock()
            .expect("the subscription lock is never poisoned");
        self.closed.store(true, Ordering::SeqCst);
        *running = Running::default();
    }

    /// The keys of the running timers, for tests.
    #[cfg(test)]
    pub(crate) fn keys(&self) -> Vec<String> {
        self.running
            .lock()
            .expect("the subscription lock is never poisoned")
            .timers
            .keys()
            .cloned()
            .collect()
    }
}

#[cfg(test)]
#[path = "subscription_set_tests.rs"]
mod tests;
