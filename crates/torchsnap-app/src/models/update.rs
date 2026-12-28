// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `UpdateModel`: the phase of the update, and the actions on it, over
//! `UpdatePort`.
//!
//! The state machine behind the port owns the phase. The model mirrors it
//! for the update window and the tray, and starts the port's blocking
//! calls on a pool. A change of phase always arrives through the port's
//! stream, whoever caused it, so the model sets no phase itself.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context, Entity, EventEmitter, Task};
use serde_json::Value;
use torchsnap_base::settings::keys::{SettingKey as _, UpdatesAutomaticChecks};
use torchsnap_markdown::{Document, parse};
use torchsnap_updates::state::{
    InstallOutcome, Phase, Trigger, UpdateEvent, automatic_checks_enabled, tray_text,
};

use crate::bridge::call::BlockingPool;
use crate::bridge::pump;
use crate::models::settings::SettingsModel;
use crate::ports::update::UpdatePort;

/// What the model asks of the app beyond its own state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateModelEvent {
    /// The update window should open or come to the front.
    ShowWindow,
    /// The new bundle is in place and the relaunch is arranged: the app
    /// quits now.
    Installed,
}

/// One release of the notes of an offer, parsed once per offer.
pub struct NoteSection {
    /// The version, with its date when the release has one.
    pub heading: String,
    pub document: Arc<Document>,
}

pub struct UpdateModel {
    port: Arc<dyn UpdatePort>,
    settings: Entity<SettingsModel>,
    phase: Phase,
    /// The version of the offer the window shows or last showed, which
    /// "Install", "Try Again" and "Skip" name when they reach the machine.
    /// A failed install step keeps it for the retry; any other phase
    /// without an offer clears it.
    offered: Option<String>,
    pool: BlockingPool,
    /// The notes of the offer on show and the version they belong to.
    notes: Vec<NoteSection>,
    notes_for: Option<String>,
    /// Every release's notes as one Markdown text, for the copy button.
    notes_text: String,
    _pump: Task<()>,
}

impl EventEmitter<UpdateModelEvent> for UpdateModel {}

impl UpdateModel {
    pub fn new(
        port: Arc<dyn UpdatePort>,
        settings: Entity<SettingsModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_pool(port, settings, BlockingPool::Core, cx)
    }

    /// A model whose blocking calls run on `pool`; tests pass the test
    /// executor.
    pub fn with_pool(
        port: Arc<dyn UpdatePort>,
        settings: Entity<SettingsModel>,
        pool: BlockingPool,
        cx: &mut Context<Self>,
    ) -> Self {
        // Subscribing first is what keeps a change that lands during the
        // first read: it waits on the stream and wins over the read.
        let _pump = pump::pump(port.changes(), cx.weak_entity(), cx, Self::apply);
        let phase = port.phase();
        let mut model = Self {
            offered: offered_version(&phase, None),
            phase,
            port,
            settings,
            pool,
            notes: Vec::new(),
            notes_for: None,
            notes_text: String::new(),
            _pump,
        };
        model.refresh_notes();
        model
    }

    /// Parses the notes again when another version is on offer. Every other
    /// change of the offer keeps the parsed notes, and so does the install
    /// of the offer: the phases that run or retry it (`offered` still names
    /// the version) have no releases of their own, and the window shows the
    /// notes through them. Any phase without the offer drops the notes.
    fn refresh_notes(&mut self) {
        let Phase::Available(available) = &self.phase else {
            if self.offered.is_some() && self.offered == self.notes_for {
                return;
            }
            self.notes.clear();
            self.notes_for = None;
            self.notes_text.clear();
            return;
        };
        if self.notes_for.as_deref() == Some(&available.version) {
            return;
        }
        self.notes_for = Some(available.version.clone());
        self.notes = available
            .releases
            .iter()
            .map(|release| NoteSection {
                heading: match &release.date {
                    Some(date) => format!("{} ({date})", release.version),
                    None => release.version.clone(),
                },
                document: Arc::new(parse(&release.notes)),
            })
            .collect();
        self.notes_text = available
            .releases
            .iter()
            .map(|release| format!("## {}\n\n{}", release.version, release.notes))
            .collect::<Vec<_>>()
            .join("\n\n");
    }

    fn apply(&mut self, event: UpdateEvent, cx: &mut Context<Self>) {
        match event {
            UpdateEvent::PhaseChanged(phase) => {
                if phase != self.phase {
                    self.offered = offered_version(&phase, self.offered.take());
                    self.phase = phase;
                    self.refresh_notes();
                    cx.notify();
                }
            }
            UpdateEvent::ShowWindow => cx.emit(UpdateModelEvent::ShowWindow),
        }
    }

    // =========================================================
    // Reading
    // =========================================================

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The releases of the offer on show, newest first, as the machine
    /// lists them. Empty while no update is on offer.
    pub fn notes(&self) -> &[NoteSection] {
        &self.notes
    }

    /// The same releases as one Markdown text.
    pub fn notes_text(&self) -> &str {
        &self.notes_text
    }

    /// The tray item's text: "Update to X..." while an update waits.
    pub fn tray_text(&self) -> String {
        tray_text(&self.phase)
    }

    /// Whether the user agreed to automatic checks.
    pub fn automatic_checks(&self, cx: &App) -> bool {
        automatic_checks_enabled(self.settings.read(cx).get_raw(UpdatesAutomaticChecks::KEY))
    }

    // =========================================================
    // Actions
    // =========================================================

    /// Starts a manual check and asks for the window. While a check runs
    /// or an update waits, only the window comes up.
    pub fn check_now(&mut self, cx: &mut Context<Self>) {
        let port = self.port.clone();
        self.run_blocking("check", move || port.check(Trigger::Manual), cx);
    }

    /// Downloads and installs the offered update, then asks the app to
    /// quit. The machine gets the version the window shows, so an offer
    /// that replaced it unseen is not installed. Without an offer in view
    /// there is nothing to install, except the retry of a failed install
    /// step, which the window shows without a version.
    pub fn install(&mut self, cx: &mut Context<Self>) {
        let retry = matches!(&self.phase, Phase::Failed { step, .. } if step.retries_install());
        if self.offered.is_none() && !retry {
            return;
        }
        let version = self.offered.clone();
        let port = self.port.clone();
        let job = self.pool.run(cx, move || port.install(version.as_deref()));
        cx.spawn(async move |this, cx| match job.await {
            Ok(InstallOutcome::Installed) => {
                torchsnap_ui::released::ignore_released(
                    this.update(cx, |_, cx| cx.emit(UpdateModelEvent::Installed)),
                );
            }
            // The machine put the reason into the phase.
            Ok(InstallOutcome::Failed | InstallOutcome::NothingToInstall) => {}
            Err(error) => log::error!("the update install did not finish: {error}"),
        })
        .detach();
    }

    /// Never offers the shown version again in automatic checks.
    pub fn skip_version(&mut self, cx: &mut Context<Self>) {
        let Phase::Available(available) = &self.phase else {
            return;
        };
        let version = available.version.clone();
        let port = self.port.clone();
        self.run_blocking("skip", move || port.skip(&version), cx);
    }

    /// The update window was closed, by any of its controls.
    pub fn window_closed(&mut self) {
        self.port.window_closed();
    }

    /// Writes the user's answer about automatic checks.
    pub fn set_automatic_checks(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.set_raw(UpdatesAutomaticChecks::KEY, Value::Bool(enabled), cx);
        });
        cx.notify();
    }

    /// Runs an automatic check when the user agreed to them and one is
    /// due.
    pub fn check_if_due(&mut self, interval: Duration, cx: &mut Context<Self>) {
        let port = self.port.clone();
        self.run_blocking("check_if_due", move || port.check_if_due(interval), cx);
    }

    /// Runs a blocking port call on the pool. Its effect comes back as
    /// phase changes, so only a job that did not finish is logged.
    fn run_blocking(
        &self,
        what: &'static str,
        job: impl FnOnce() + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let task = self.pool.run(cx, job);
        cx.spawn(async move |_, _| {
            if let Err(error) = task.await {
                log::error!("the update {what} did not finish: {error}");
            }
        })
        .detach();
    }
}

/// The version of the offer `phase` shows. A failed install step keeps
/// `previous`, as the retry runs for the same offer.
fn offered_version(phase: &Phase, previous: Option<String>) -> Option<String> {
    match phase {
        Phase::Available(available) => Some(available.version.clone()),
        Phase::Downloading { version, .. } | Phase::Installing { version } => Some(version.clone()),
        Phase::Failed { step, .. } if step.retries_install() => previous,
        _ => None,
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
