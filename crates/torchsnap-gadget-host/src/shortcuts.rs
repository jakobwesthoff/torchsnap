// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Global shortcuts
//
// A reactor task registers the launcher's shortcut and those of the
// gadgets again whenever they may have changed, and a press is handed
// to the shortcut's target. Where the app registers no keys, a user
// triggers a gadget's shortcut by its name.
//
// Before touching the OS registration, the host decides which
// shortcuts it can register at all. Every shortcut is checked on its
// own, so one missing, invalid or duplicate combo costs only that
// shortcut. The problems found here, plus the ones the OS reports
// while registering, are kept per settings key so Settings can show
// them next to the shortcut they belong to.
// =========================================================

use crate::GadgetHost;
use crate::effects::{EffectHandler, UserCall};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio::sync::watch;
use torchsnap_base::error::SharedError;
use torchsnap_base::settings::gadget_setting_key;
use torchsnap_base::settings::keys::GlobalShortcut;
use torchsnap_base::settings::keys::SettingKey as _;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::commands::types::ActionAnswer;
use torchsnap_gadget_services::host_api::gadget_contract::Gadget;
use torchsnap_gadget_services::host_api::host::ShortcutRegistration;

use torchsnap_gadget_services::host_api::shortcuts::{Shortcut, ShortcutProblem};

/// A shortcut the host wants registered.
pub struct ShortcutRequest<T> {
    /// Where the combo is stored, which is also how Settings finds
    /// the problem for its row.
    pub settings_key: String,
    /// Name shown to the user when another shortcut collides with
    /// this one.
    pub label: String,
    /// The stored combo, or `None` when nothing is stored.
    pub combo: Option<String>,
    /// What pressing the shortcut does, passed through untouched.
    pub target: T,
}

/// The outcome of planning: shortcuts to register in order, and
/// problems keyed by settings key.
pub struct ShortcutPlan<T> {
    pub accepted: Vec<(Shortcut, ShortcutRequest<T>)>,
    pub problems: BTreeMap<String, ShortcutProblem>,
}

/// Decide which requests can be registered. Requests are taken in the
/// given order, so an earlier request keeps a combo that a later one
/// repeats; the caller puts the launcher first, then gadgets in their
/// registration order.
pub fn plan_shortcuts<T>(requests: Vec<ShortcutRequest<T>>) -> ShortcutPlan<T> {
    let mut accepted: Vec<(Shortcut, ShortcutRequest<T>)> = Vec::new();
    let mut problems = BTreeMap::new();

    for request in requests {
        let Some(combo) = request.combo.as_deref() else {
            problems.insert(request.settings_key, ShortcutProblem::Missing);
            continue;
        };
        let Ok(shortcut) = combo.parse::<Shortcut>() else {
            let combo = combo.to_string();
            problems.insert(request.settings_key, ShortcutProblem::Invalid { combo });
            continue;
        };
        // Collisions are found on the parsed shortcut, so different
        // spellings of one combo collide too.
        if let Some((_, holder)) = accepted.iter().find(|(taken, _)| *taken == shortcut) {
            let label = holder.label.clone();
            problems.insert(request.settings_key, ShortcutProblem::TakenBy { label });
            continue;
        }
        accepted.push((shortcut, request));
    }

    ShortcutPlan { accepted, problems }
}

/// The problems of the latest registration, read by Settings.
#[derive(Default)]
pub struct ShortcutProblems(watch::Sender<BTreeMap<String, ShortcutProblem>>);

impl ShortcutProblems {
    /// Keep `problems` in place of the earlier ones. The subscribers are
    /// woken only when they differ.
    pub fn replace(&self, problems: BTreeMap<String, ShortcutProblem>) {
        self.0.send_if_modified(|current| {
            let changed = *current != problems;
            *current = problems;
            changed
        });
    }

    pub fn snapshot(&self) -> BTreeMap<String, ShortcutProblem> {
        self.0.borrow().clone()
    }

    /// The problems, now and after every change.
    pub fn subscribe(&self) -> watch::Receiver<BTreeMap<String, ShortcutProblem>> {
        self.0.subscribe()
    }
}

/// What pressing a registered shortcut does.
enum ShortcutTarget {
    /// Toggle the launcher window.
    Launcher,
    /// Route the press back to the gadget that declared the shortcut.
    Gadget {
        gadget_id: GadgetId,
        shortcut_id: String,
        owner: Arc<dyn Gadget>,
    },
}

/// Name Settings gives the launcher shortcut; shown when a gadget
/// shortcut collides with it.
const LAUNCHER_SHORTCUT_LABEL: &str = "Global Shortcut";

/// What `register_all_shortcuts` reports to the reactor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Registration {
    /// The host answered, refusals included.
    Answered,
    /// The host could not carry the registration out, so what the OS
    /// holds is unknown.
    Unanswered,
}

fn dispatch_shortcut(effects: &EffectHandler, target: &ShortcutTarget) {
    match target {
        ShortcutTarget::Launcher => effects.shell.on_launcher_shortcut(),
        ShortcutTarget::Gadget {
            gadget_id,
            shortcut_id,
            owner,
        } => {
            let outcome = owner.handle_shortcut(shortcut_id, effects.shell.interaction_stamp());
            let answer = effects.finish(gadget_id, UserCall::Shortcut(shortcut_id), outcome);
            // No launcher waits for the answer, so the host shows the view
            // itself. Nothing is open either that could show a failure.
            if let Ok(ActionAnswer::OpenView(request)) = answer {
                effects
                    .shell
                    .show_launcher_with_gadget_view(gadget_id, request);
            }
        }
    }
}

impl GadgetHost {
    /// Spawn the shortcut reactor task. Called once after the host
    /// is wrapped in `Arc`, so we can
    /// pass `Arc<GadgetHost>` into the async task.
    pub fn start_shortcut_reactor(self: &Arc<Self>) {
        let rx = self
            .shortcut_signal_rx
            .lock()
            .expect("shortcut_signal_rx not poisoned")
            .take()
            .expect("start_shortcut_reactor called exactly once");

        torchsnap_base::runtime::spawn(run_shortcut_reactor(Arc::clone(self), rx));
    }

    /// Check whether a settings key change should trigger shortcut
    /// re-registration.
    pub fn is_key_watched(&self, key: &str) -> bool {
        self.watched_keys.contains(key)
    }

    /// Signal the reactor to re-register shortcuts. Non-blocking;
    /// drops the signal if the channel is full (coalescing).
    pub fn notify_shortcut_change(&self) {
        torchsnap_base::best_effort::discard(
            self.shortcut_signal_tx.try_send(()),
            "a full or closed channel means the signal is pending or moot",
        );
    }

    /// Why shortcuts from the latest registration are not active, keyed
    /// by settings key, now and whenever that changes. Read by the Settings
    /// shortcut rows.
    pub fn shortcut_problem_changes(&self) -> watch::Receiver<BTreeMap<String, ShortcutProblem>> {
        self.shortcut_problems.subscribe()
    }

    /// Why shortcuts from the latest registration are not active,
    /// keyed by settings key.
    pub fn shortcut_problems(&self) -> std::collections::BTreeMap<String, ShortcutProblem> {
        self.shortcut_problems.snapshot()
    }

    pub(crate) fn register_all_shortcuts(&self) -> Registration {
        // Plan before unregistering: a missing, invalid or duplicate
        // combo is found here and costs only its own shortcut.
        let ShortcutPlan {
            accepted,
            mut problems,
        } = plan_shortcuts(self.shortcut_requests());

        let requested: BTreeMap<String, Shortcut> = accepted
            .iter()
            .map(|(shortcut, request)| (request.settings_key.clone(), *shortcut))
            .collect();
        let registrations = accepted
            .into_iter()
            .map(|(shortcut, request)| {
                let ShortcutRequest {
                    settings_key,
                    target,
                    ..
                } = request;
                let effects = self.effects();
                ShortcutRegistration {
                    settings_key,
                    shortcut,
                    on_press: Arc::new(move || dispatch_shortcut(&effects, &target)),
                }
            })
            .collect();

        let outcome = match self.shell.register_shortcuts(registrations) {
            Ok(refused) => {
                for (settings_key, error) in refused {
                    problems.insert(settings_key, ShortcutProblem::Rejected { error });
                }
                *self
                    .last_registered
                    .lock()
                    .expect("last_registered lock is never poisoned") = requested;
                Registration::Answered
            }
            Err(error) => {
                // Settings shows the cause the host reported, without the
                // step around it.
                let error = SharedError::from(anyhow::Error::from_boxed(error.into_cause()));
                torchsnap_base::record!(
                    self.console,
                    Warn,
                    "shortcuts.register", reason = error.to_string();
                    "Could not register the global shortcuts: {error}"
                );
                self.keep_unchanged_shortcut_problems(requested, &error, &mut problems);
                Registration::Unanswered
            }
        };

        for (settings_key, problem) in &problems {
            torchsnap_base::record!(
                self.console,
                Warn,
                "shortcuts.register",
                key = settings_key, reason = format!("{problem:?}");
                "Did not register the shortcut {settings_key}: {problem:?}"
            );
        }
        self.shortcut_problems.replace(problems);
        outcome
    }

    /// After a registration the host did not answer, the OS may hold the
    /// shortcuts of the last answered one or the new ones. A key whose
    /// shortcut did not change since the last answered registration keeps
    /// the state it had. A new or changed key shows `error`, since it may
    /// not be registered.
    fn keep_unchanged_shortcut_problems(
        &self,
        requested: BTreeMap<String, Shortcut>,
        error: &SharedError,
        problems: &mut BTreeMap<String, ShortcutProblem>,
    ) {
        let previous = self.shortcut_problems.snapshot();
        let last_registered = self
            .last_registered
            .lock()
            .expect("last_registered lock is never poisoned");
        for (settings_key, shortcut) in requested {
            if last_registered.get(&settings_key) == Some(&shortcut) {
                if let Some(problem) = previous.get(&settings_key) {
                    problems.insert(settings_key, problem.clone());
                }
            } else {
                problems.insert(
                    settings_key,
                    ShortcutProblem::Rejected {
                        error: error.clone(),
                    },
                );
            }
        }
    }

    /// Every shortcut to register, in the order that decides
    /// collisions: the launcher first, then active gadgets in their
    /// registration order. A gadget shortcut without a stored combo
    /// uses its declared default; the launcher has none, since the
    /// settings defaults always store one.
    fn shortcut_requests(&self) -> Vec<ShortcutRequest<ShortcutTarget>> {
        let mut requests = vec![ShortcutRequest {
            settings_key: GlobalShortcut::KEY.to_string(),
            label: LAUNCHER_SHORTCUT_LABEL.to_string(),
            combo: self.stored_combo(GlobalShortcut::KEY),
            target: ShortcutTarget::Launcher,
        }];

        for slot in self.slots.iter().filter(|slot| slot.is_enabled()) {
            let gadget_id = slot.gadget.id().clone();
            for decl in slot.gadget.shortcuts() {
                let settings_key = gadget_setting_key(&gadget_id, &decl.settings_key);
                let combo = self
                    .stored_combo(&settings_key)
                    .unwrap_or_else(|| decl.default_shortcut.clone());
                requests.push(ShortcutRequest {
                    settings_key,
                    label: decl.label.clone(),
                    combo: Some(combo),
                    target: ShortcutTarget::Gadget {
                        gadget_id: gadget_id.clone(),
                        shortcut_id: decl.id,
                        owner: Arc::clone(&slot.gadget),
                    },
                });
            }
        }

        requests
    }

    /// Does what a press of the shortcut `shortcut_id` of `gadget_id`
    /// does, for a user who triggers it by name instead of by a registered
    /// key. The names come from the user: one that no active gadget has
    /// writes a console line and nothing else happens.
    pub fn trigger_shortcut(&self, gadget_id: &str, shortcut_id: &str) {
        let declaring = self
            .slots
            .iter()
            .filter(|slot| slot.is_enabled() && slot.gadget.id().as_str() == gadget_id)
            .find(|slot| {
                let declared = slot.gadget.shortcuts();
                declared.iter().any(|shortcut| shortcut.id == shortcut_id)
            });
        let Some(slot) = declaring else {
            torchsnap_base::record!(
                self.console,
                Warn,
                "shortcuts.trigger", gadget_id = gadget_id.to_string(), shortcut = shortcut_id.to_string();
                "Found nothing to trigger: no active gadget \"{gadget_id}\" has a shortcut \"{shortcut_id}\""
            );
            return;
        };
        dispatch_shortcut(
            &self.effects(),
            &ShortcutTarget::Gadget {
                gadget_id: slot.gadget.id().clone(),
                shortcut_id: shortcut_id.to_owned(),
                owner: Arc::clone(&slot.gadget),
            },
        );
    }

    /// The combo stored under `settings_key`, if it holds a string.
    fn stored_combo(&self, settings_key: &str) -> Option<String> {
        self.store
            .get(settings_key)
            .and_then(|v| v.as_str().map(String::from))
    }
}

/// Registers the shortcuts again each time `signals` carries a change.
/// Changes that arrive while a registration runs coalesce into one more
/// registration.
///
/// A registration may wait for the main thread, so it runs on the
/// blocking pool: a worker of the async runtime stays free for the other
/// tasks. After a registration the host did not answer, one more runs
/// without a signal, since the unanswered one may have been applied
/// after all. That retry is not retried; the next signal starts over.
async fn run_shortcut_reactor(host: Arc<GadgetHost>, mut signals: mpsc::Receiver<()>) {
    let mut retry_pending = false;
    loop {
        if !retry_pending && signals.recv().await.is_none() {
            break;
        }
        // Drain any additional queued signals to coalesce rapid changes
        // into a single re-registration.
        while signals.try_recv().is_ok() {}
        let is_retry = std::mem::take(&mut retry_pending);

        let round_host = Arc::clone(&host);
        let round =
            torchsnap_base::runtime::spawn_blocking(move || round_host.register_all_shortcuts())
                .await;
        match round {
            Ok(Registration::Answered) => {}
            Ok(Registration::Unanswered) => retry_pending = !is_retry,
            Err(error) => torchsnap_base::record!(
                host.console(),
                Warn,
                "shortcuts.register", reason = error.to_string();
                "Could not register a global shortcut: {error}"
            ),
        }
    }
}

#[cfg(test)]
#[path = "shortcuts_tests.rs"]
mod tests;
