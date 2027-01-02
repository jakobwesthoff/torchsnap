// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! From `enable` to the open lane, with the undo of a start that was cut.

use super::*;

/// What a start answers when the app quit while it ran.
const QUIT_WHILE_STARTING: &str = "Torchsnap quit while the gadget started";

/// Checks the prefixes a gadget describes at start: their shape, and for a
/// gadget that does not ship with the app that none starts with a prefix
/// of one that does.
pub(super) fn check_described_prefixes(
    described: &[String],
    context: Option<&PrefixContext>,
) -> Result<(), prefix_rules::PrefixProblem> {
    prefix_rules::check_shape(described)?;
    if let Some(PrefixContext::Other(bundled)) = context {
        prefix_rules::check_against_bundled(described, bundled)?;
    }
    Ok(())
}

impl WasmGadgetBridge {
    /// Cuts the start that runs, so a quit does not wait for it, and every
    /// start that begins afterwards. Only a quit cuts, so nothing takes a
    /// cut back.
    pub(super) fn cut_start(&self) {
        // The flag first, also when no start runs: a start that has not put
        // its instance into the slot finds it there, and one that has is cut
        // below.
        self.slot.abort_requested.store(true, Ordering::SeqCst);
        if !self.slot.starting.load(Ordering::SeqCst) {
            return;
        }
        if let Some(instance) = self.current_instance() {
            instance.abort();
        }
    }

    /// Starts the gadget and keeps the flags a call reads while it starts.
    pub(super) fn start(&self) -> anyhow::Result<()> {
        self.slot.start_failed.store(false, Ordering::SeqCst);
        self.slot.starting.store(true, Ordering::SeqCst);
        let started = self.start_up();
        // Set before `starting` goes, so a call in between finds one of the
        // two and is taken as expected.
        if started.is_err() {
            self.slot.start_failed.store(true, Ordering::SeqCst);
        }
        self.slot.starting.store(false, Ordering::SeqCst);
        if started.is_err() {
            // A gadget that did not start has no answer to give.
            self.slot.search_owed.store(false, Ordering::SeqCst);
        }
        started?;

        // A cut that saw `starting` set may have stopped the instance after
        // the start's last guest call: its abort is permanent, so the next
        // call that runs past an epoch tick, runs SQL or waits in an import
        // would trap and count as a crash. `cut_start` stores the flag
        // before it reads `starting`, and `starting` is cleared above before
        // the flag is read here, so every such cut is seen. The read can
        // also see a cut that came after `starting` was cleared and did not
        // stop the instance; that start is undone too, with the guest's
        // `disable`.
        //
        // `start_up` looked for a cut after the guest's `start` and before
        // the lane opened, so this catches only a cut in its last steps. Not
        // covered: a direct call (a search) that reaches the stopped
        // instance between that cut and `take_instance` below traps and
        // counts as a crash, and a cut that fetched the instance before it
        // was taken can still cut the guest's `disable` (a failure record,
        // no crash).
        if self.slot.abort_requested.load(Ordering::SeqCst) {
            self.slot.start_failed.store(true, Ordering::SeqCst);
            // An empty slot means a crash or a disable took the instance
            // already, and there is nothing left to undo.
            if let Some(instance) = self.current_instance() {
                let aborted = instance.is_aborted();
                self.slot.fail_start(instance, !aborted);
            }
            anyhow::bail!(QUIT_WHILE_STARTING);
        }
        // The searches skipped while the gadget started: it can answer them
        // now.
        self.slot.pay_owed_search();
        Ok(())
    }

    fn start_up(&self) -> anyhow::Result<()> {
        // Settings show the error under the gadget's switch (ADR 12). The
        // user gets what they can do about it, and the versions go to the
        // log for the gadget's developer.
        self.manifest
            .check_gadget_api()
            .map_err(|mismatch| self.api_mismatch_error(&mismatch))?;

        self.slot.probe.before_instance(self);

        // A start cut before its database opens leaves the database alone:
        // its migrations do not run once Torchsnap quits.
        if self.slot.abort_requested.load(Ordering::SeqCst) {
            anyhow::bail!(QUIT_WHILE_STARTING);
        }

        // The database opens here, on the thread that starts the gadget,
        // rather than when the app loads its gadgets: a gadget that is off
        // opens nothing, and its migrations never hold up the app's start.
        // Each instance gets a connection of its own, which `clear_caps`
        // closes when the instance ends. A cut of the start ends the
        // migrations as it ends a statement of a call.
        let database = match &self.slot.caps.sql_storage {
            Some(cap) => match self.open_database(cap) {
                Ok(database) => Some(database),
                Err(_) if self.slot.abort_requested.load(Ordering::SeqCst) => {
                    anyhow::bail!(QUIT_WHILE_STARTING);
                }
                Err(error) => {
                    return Err(error.context("open the gadget's database"));
                }
            },
            None => None,
        };

        // Each way a start fails writes one Error, where its cause is known:
        // the database open, the preparing and each guest call in their own
        // operations, and `could_not_start` for what the host refuses.
        let instance = self.slot.start_instance(database)?;

        if self.slot.abort_requested.load(Ordering::SeqCst) {
            self.slot.fail_start(instance, false);
            anyhow::bail!(QUIT_WHILE_STARTING);
        }

        if let Err(error) = instance.exports.check_manifest(&self.manifest) {
            self.could_not_start(&format_args!("{error:#}"));
            self.slot.fail_start(instance, false);
            return Err(error);
        }

        if let Err(e) = instance.enable() {
            self.slot.fail_start(instance, false);
            return Err(e);
        }

        self.slot.probe.after_guest_start(self);

        // A cut that stopped the instance makes every later guest call of
        // the start a trap, so the start ends at the next look here. The
        // lane opens only after the last look, so no queued job reaches a
        // stopped instance through it.
        self.undo_if_cut(&instance)?;
        let wake = match self.finish_start(&instance) {
            Ok(wake) => wake,
            Err(error) => {
                let healthy = !is_guest_call_failure(&error);
                self.slot.fail_start(instance, healthy);
                return Err(error);
            }
        };
        self.undo_if_cut(&instance)?;
        if let Some(lane) = self.slot.lane() {
            if wake {
                lane.request_wake();
            }
            lane.open();
        }

        self.slot.probe.after_start(self);

        Ok(())
    }

    /// Ends the start when a cut asked for it: the start is undone, with
    /// the guest's `disable` only when the cut did not stop the instance.
    fn undo_if_cut(&self, instance: &Arc<WasmGadgetInstance>) -> anyhow::Result<()> {
        if !self.slot.abort_requested.load(Ordering::SeqCst) {
            return Ok(());
        }
        let aborted = instance.is_aborted();
        self.slot.fail_start(Arc::clone(instance), !aborted);
        anyhow::bail!(QUIT_WHILE_STARTING)
    }

    /// Opens the gadget's database and runs its migrations, which can take
    /// minutes on a large database. The console says which versions the
    /// open migrated between. While the open still runs, it says so every
    /// so often, and then also how the open ended.
    fn open_database(
        &self,
        cap: &torchsnap_gadget_services::caps::SqlStorageCap,
    ) -> anyhow::Result<torchsnap_storage::GuestDatabase> {
        // No other operation spans the open: the guest's `enable` starts
        // after it. This one holds the migration notes together with the
        // end of the open, and the console's watchdog can name it while
        // the migrations run.
        let op = self.slot.console.op("gadget.database");
        let watch = Arc::new(MigrationWatch {
            started: std::time::Instant::now(),
            every: self.migration_notices.every,
            timers: Arc::clone(&self.migration_notices.timers),
            console: self
                .slot
                .console
                .with_op(op.id())
                .with_thread(ThreadKey::new(ThreadKind::Migration, &self.slot.gadget_id)),
            gadget_name: self.slot.gadget_name.clone(),
            state: Mutex::default(),
        });
        watch.arm(self.migration_notices.first);
        // Ends the records however the open ends, an unwinding one included,
        // so no timer goes on re-arming for an open that is gone.
        let _ended = MigrationWatchEnd(Arc::clone(&watch));
        self.slot.probe.before_database(self);
        let mut size = None;
        let opened =
            cap.open_measured(Some(&self.slot.abort_requested))
                .map(|(database, bytes)| {
                    size = bytes;
                    database
                });
        let cut = self.slot.abort_requested.load(Ordering::SeqCst);
        watch.finish(&opened, cut);
        op.field("path", cap.db_path());
        match &opened {
            Ok(_) => {
                if let Some(size) = size {
                    op.field("size_bytes", size);
                }
                op.field("limit_bytes", cap.max_bytes());
                op.finish_at(Level::Debug, "Opened the gadget's database");
            }
            // A cut is the user quitting, not a failure of the database.
            Err(_) if cut => op.finish_at(
                Level::Debug,
                "Stopped opening the gadget's database: Torchsnap quit",
            ),
            Err(error) => op.fail("Could not open the gadget's database", error),
        }
        opened
    }

    /// What follows the guest's `start`: the gadget describes itself, the
    /// host checks the prefixes it describes, and the gadget answers its
    /// first update (which carries what `start` and its first tasks asked
    /// for). Returns whether the gadget wants to be called again; the
    /// caller opens the lane for what queued meanwhile.
    ///
    /// A component without `query` cannot describe itself, so it claims no
    /// prefix.
    fn finish_start(&self, instance: &Arc<WasmGadgetInstance>) -> anyhow::Result<bool> {
        let described = if instance.exports.query.is_some() {
            instance
                .describe()
                .context("ask the gadget to describe itself")?
                .prefixes
        } else {
            Vec::new()
        };
        check_described_prefixes(&described, self.prefix_context.as_ref())
            .context("check the prefixes the gadget describes")
            .inspect_err(|error| self.could_not_start(&format_args!("{error:#}")))?;
        // A component without `ui` has no views.
        let views: Vec<ViewInfo> = if instance.exports.ui.is_some() {
            instance
                .ui_describe()
                .context("ask the gadget to describe its views")?
                .into_iter()
                .map(|info| {
                    ViewInfo::new(info.name, info.prefix, info.record_frecency)
                        .with_title(prefix_rules::shown_view_title(info.title))
                })
                .collect()
        } else {
            Vec::new()
        };
        prefix_rules::check_views(&described, &views, self.prefix_context.as_ref())
            .context("check the views the gadget describes")
            .inspect_err(|error| self.could_not_start(&format_args!("{error:#}")))?;
        *self.slot.prefixes.write().expect("prefixes not poisoned") = Arc::from(described);
        *self.slot.views.write().expect("views not poisoned") = Arc::from(views);

        let mut wake = false;
        let lane = self.slot.lane();
        if instance.exports.gadget_events.is_some() {
            let Traced { result, op } = instance.first_update_traced();
            let update = result
                .context("ask the gadget for its first update")?
                .map_err(|message| {
                    anyhow::anyhow!("the gadget's first update failed: {message}")
                })?;
            wake = update.wake_gadget;
            if let Some(lane) = &lane {
                lane.target()
                    .settle(&[], op, &Ok(GuestUpdate { update, op }));
            }
        }
        Ok(wake)
    }

    /// The error that tells the user about a gadget API mismatch. The
    /// developer's wording goes to the log.
    fn api_mismatch_error(&self, mismatch: &api::ApiMismatch) -> anyhow::Error {
        self.could_not_start(mismatch);
        anyhow::anyhow!(mismatch.user_message(&self.slot.gadget_name))
    }

    /// Writes the Error of a start the host refuses, which no operation of
    /// the start covers.
    fn could_not_start(&self, reason: &dyn std::fmt::Display) {
        torchsnap_base::record!(
            self.slot.console,
            Error,
            "gadget.enable",
            reason = reason.to_string();
            "Could not start the gadget: {reason}"
        );
    }
}
