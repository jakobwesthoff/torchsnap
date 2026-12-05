// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The view sessions of a lane
//
// Beside the gadget-scope queue the lane keeps one entry per open view.
// An entry walks through its phases: its open waits, runs, and leaves the
// session open; events queue for it and coalesce; a close is either
// nothing (the open never ran), a close call after the open (the open
// ran meanwhile), or a close call in turn. The guest calls themselves run
// on the lane's drain, outside the lock; what a finished call becomes
// is decided here, under the lock, so a session that closed meanwhile
// never sees its result published.
// =========================================================

use std::collections::BTreeMap;

use crate::gadgets::UserStamp;
use crate::views::{
    EndReason, MAX_SESSIONS, OpenRefused, OpenView, SessionId, SessionOutcome, TreeReply, UiEvent,
    UiQueued, UpdateEntry, ViewMessage, ViewSink,
};

/// Where a session is in its life.
#[derive(Debug)]
enum Phase {
    /// The open waits for its turn.
    Opening(OpenView),
    /// The open runs on the drain.
    Running {
        entry: UpdateEntry,
    },
    Open,
    /// The launcher closed the session; the view's close call waits.
    Closing,
    /// The launcher closed the session while its open ran. An open that
    /// returns `Ok` is closed next; one that fails leaves nothing.
    ClosedWhileRunning,
    /// The view's close call runs on the drain.
    CloseRunning,
    /// The lane closed while the session's open ran. An open that returns
    /// `Ok` owes the view a close, which the host makes once the instance
    /// is idle.
    Orphaned,
}

struct Slot {
    phase: Phase,
    pending: Vec<UiQueued>,
    sink: ViewSink,
    next_seq: u64,
    /// Grows with every valid tree.
    version: u64,
    /// The host refused the last tree, so the next call asks for it again.
    resend: bool,
}

/// What a session's turn on the drain runs.
#[derive(Debug)]
pub(super) enum SessionWork {
    Open(OpenView),
    Update { events: Vec<UiQueued>, resend: bool },
    Close,
}

/// What follows a finished session call.
#[derive(Default)]
pub(super) struct Finished {
    /// The message to send, and where.
    pub(super) message: Option<(ViewSink, ViewMessage)>,
    /// The gadget scope asks for a call without events.
    pub(super) wake: bool,
}

#[derive(Default)]
pub(super) struct Sessions {
    slots: BTreeMap<SessionId, Slot>,
    /// Sessions whose view heard `open` but not `close`, as the lane closed
    /// before it could tell them. Filled by `close_all` and by an orphaned
    /// open that returned `Ok`; the host reads it once the instance is idle.
    owed_close: Vec<SessionId>,
}

/// The key under which an event replaces a waiting one of the same kind.
/// An action and a message are barriers that nothing moves across.
fn coalescing_key(event: &UiEvent) -> Option<(&'static str, &str)> {
    match event {
        UiEvent::Query(_) => Some(("query", "")),
        UiEvent::Selected(_) => Some(("selection", "")),
        UiEvent::Tick(key) => Some(("tick", key)),
        UiEvent::Setting { key, .. } => Some(("setting", key)),
        UiEvent::Action(_) | UiEvent::Message(_) => None,
    }
}

impl Sessions {
    /// Queue the open of session `id`. Every slot counts against the cap,
    /// closing ones too, so after eight sessions in a row closed and not yet
    /// told, a ninth open is refused until one close call ran.
    pub(super) fn open(
        &mut self,
        id: SessionId,
        request: OpenView,
        sink: ViewSink,
    ) -> Result<(), OpenRefused> {
        if self.slots.len() >= MAX_SESSIONS {
            return Err(OpenRefused::TooMany(self.slots.len()));
        }
        // The launcher shows one view at a time and closes the one it
        // showed first, so a second live session of the gadget is a bug.
        let live = self.slots.values().any(|slot| {
            matches!(
                slot.phase,
                Phase::Opening(_) | Phase::Running { .. } | Phase::Open
            )
        });
        if live {
            return Err(OpenRefused::AlreadyOpen);
        }
        self.slots.insert(
            id,
            Slot {
                phase: Phase::Opening(request),
                pending: Vec::new(),
                sink,
                next_seq: 0,
                version: 0,
                resend: false,
            },
        );
        Ok(())
    }

    /// Queue `event` for session `id` and return its `seq`. An event that
    /// has a key replaces a waiting one of the same key in place, unless an
    /// action or a message sits between them: what the view did on that
    /// barrier may depend on the earlier value.
    pub(super) fn send(
        &mut self,
        id: SessionId,
        event: UiEvent,
        stamp: Option<UserStamp>,
    ) -> Option<u64> {
        let slot = self.slots.get_mut(&id)?;
        if !matches!(
            slot.phase,
            Phase::Opening(_) | Phase::Running { .. } | Phase::Open
        ) {
            return None;
        }
        slot.next_seq += 1;
        let queued = UiQueued {
            event,
            stamp,
            seq: slot.next_seq,
        };
        if let Some(key) = coalescing_key(&queued.event) {
            for waiting in slot.pending.iter_mut().rev() {
                match coalescing_key(&waiting.event) {
                    None => break,
                    Some(other) if other == key => {
                        // The newer text and seq, and the newer stamp: an
                        // unstamped echo never erases the stamp of the
                        // keystroke it replaces.
                        let stamp = match (waiting.stamp, queued.stamp) {
                            (Some(old), Some(new)) if old.value > new.value => Some(old),
                            (old, None) => old,
                            (_, new) => new,
                        };
                        *waiting = UiQueued { stamp, ..queued };
                        return Some(slot.next_seq);
                    }
                    Some(_) => {}
                }
            }
        }
        slot.pending.push(queued);
        Some(slot.next_seq)
    }

    /// End session `id` as the launcher asks.
    pub(super) fn close(&mut self, id: SessionId) {
        let Some(slot) = self.slots.get_mut(&id) else {
            return;
        };
        match slot.phase {
            // The guest never heard of it.
            Phase::Opening(_) => {
                self.slots.remove(&id);
            }
            Phase::Running { .. } => slot.phase = Phase::ClosedWhileRunning,
            Phase::Open => {
                slot.phase = Phase::Closing;
                slot.pending.clear();
            }
            Phase::Closing | Phase::ClosedWhileRunning | Phase::CloseRunning | Phase::Orphaned => {}
        }
    }

    fn has_work(slot: &Slot) -> bool {
        match slot.phase {
            Phase::Opening(_) | Phase::Closing => true,
            Phase::Open => !slot.pending.is_empty(),
            Phase::Running { .. }
            | Phase::ClosedWhileRunning
            | Phase::CloseRunning
            | Phase::Orphaned => false,
        }
    }

    /// The first session after `after` in id order that has work, then the
    /// first from the start: the sessions take turns.
    pub(super) fn next_with_work(&self, after: Option<SessionId>) -> Option<SessionId> {
        self.slots
            .iter()
            .filter(|(id, _)| after.is_none_or(|after| **id > after))
            .find(|(_, slot)| Self::has_work(slot))
            .map(|(id, _)| *id)
    }

    /// The first session with work whose id is at most `upto`.
    pub(super) fn first_with_work_upto(&self, upto: SessionId) -> Option<SessionId> {
        self.slots
            .iter()
            .filter(|(id, _)| **id <= upto)
            .find(|(_, slot)| Self::has_work(slot))
            .map(|(id, _)| *id)
    }

    /// Take the work of session `id` for its turn on the drain.
    pub(super) fn take_work(&mut self, id: SessionId) -> Option<SessionWork> {
        let slot = self.slots.get_mut(&id)?;
        match std::mem::replace(&mut slot.phase, Phase::Open) {
            Phase::Opening(request) => {
                slot.phase = Phase::Running {
                    entry: if request.rebuild {
                        UpdateEntry::Rebuild
                    } else {
                        UpdateEntry::OpenUser
                    },
                };
                Some(SessionWork::Open(request))
            }
            // `resend` stays set until a reply other than an error answers
            // it, so a call that fails asks again next time.
            Phase::Open if !slot.pending.is_empty() => Some(SessionWork::Update {
                events: std::mem::take(&mut slot.pending),
                resend: slot.resend,
            }),
            Phase::Closing => {
                slot.phase = Phase::CloseRunning;
                Some(SessionWork::Close)
            }
            other => {
                slot.phase = other;
                None
            }
        }
    }

    /// Decide what a finished call of session `id` becomes. `outcome` is
    /// `None` for a close call, `Err` when host code panicked. A lane that
    /// closed meanwhile has ended every session already.
    pub(super) fn finish(
        &mut self,
        id: SessionId,
        work: &SessionWork,
        outcome: Result<Option<SessionOutcome>, ()>,
        lane_closed: bool,
    ) -> Finished {
        if lane_closed {
            // Every launcher heard `Ended` already. An orphaned open that
            // reached the view leaves it owed a close.
            if let Some(slot) = self.slots.remove(&id)
                && matches!(slot.phase, Phase::Orphaned)
                && matches!(work, SessionWork::Open(_))
                && matches!(outcome, Ok(Some(SessionOutcome { reply: Ok(_), .. })))
            {
                self.owed_close.push(id);
            }
            return Finished::default();
        }
        if matches!(work, SessionWork::Close) {
            self.slots.remove(&id);
            return Finished::default();
        }
        let Ok(Some(outcome)) = outcome else {
            // A panic in host code leaves the session nothing to show. The
            // view still hears its close, so its model goes; the launcher's
            // own close finds the session closing already.
            return match self.slots.get_mut(&id) {
                Some(slot) => {
                    slot.phase = Phase::Closing;
                    slot.pending.clear();
                    Finished {
                        message: Some((
                            slot.sink.clone(),
                            ViewMessage::Ended {
                                session: id,
                                reason: EndReason::Failed,
                            },
                        )),
                        wake: false,
                    }
                }
                None => Finished::default(),
            };
        };
        let wake = outcome.wake_gadget;
        let Some(slot) = self.slots.get_mut(&id) else {
            return Finished {
                message: None,
                wake,
            };
        };
        match (work, &slot.phase) {
            (SessionWork::Open(_), Phase::ClosedWhileRunning) => {
                if outcome.reply.is_ok() {
                    slot.phase = Phase::Closing;
                } else {
                    self.slots.remove(&id);
                }
                Finished {
                    message: None,
                    wake,
                }
            }
            (SessionWork::Open(request), Phase::Running { entry }) => {
                let entry = *entry;
                match outcome.reply {
                    Ok(reply) => {
                        slot.phase = Phase::Open;
                        let message = publish(id, slot, reply, entry, request.stamp, 0);
                        Finished {
                            message: Some((slot.sink.clone(), message)),
                            wake,
                        }
                    }
                    Err(reason) => {
                        let slot = self.slots.remove(&id).expect("looked up above");
                        Finished {
                            message: Some((
                                slot.sink,
                                ViewMessage::Failed {
                                    session: id,
                                    reason,
                                },
                            )),
                            wake,
                        }
                    }
                }
            }
            (SessionWork::Update { events, .. }, Phase::Open) => {
                let covered = events.iter().map(|queued| queued.seq).max().unwrap_or(0);
                let stamp = events
                    .iter()
                    .filter_map(|queued| queued.stamp)
                    .max_by_key(|stamp| stamp.value);
                let message = match outcome.reply {
                    Ok(reply) => publish(id, slot, reply, UpdateEntry::Update, stamp, covered),
                    // The session stays with its last good tree; the reply
                    // carried no tree, so nothing asks for a resend.
                    Err(failed) => ViewMessage::Update {
                        session: id,
                        version: slot.version,
                        tree: None,
                        refused: None,
                        failed: Some(failed),
                        covered,
                        effects: Vec::new(),
                        stamp,
                        entry: UpdateEntry::Update,
                    },
                };
                Finished {
                    message: Some((slot.sink.clone(), message)),
                    wake,
                }
            }
            // The session closed while its call ran: the result goes, the
            // gadget-scope wake stays.
            _ => Finished {
                message: None,
                wake,
            },
        }
    }

    /// End every session, as the gadget crashed or was turned off: each
    /// launcher hears `Ended`. A session whose view heard `open` and not
    /// `close` becomes owed a close; one whose open still runs becomes
    /// owed when that open returns `Ok`. Safe to call again on a closed
    /// lane: it finds nothing left.
    pub(super) fn close_all(&mut self, reason: EndReason) {
        for (id, mut slot) in std::mem::take(&mut self.slots) {
            crate::best_effort::discard(
                slot.sink.send(ViewMessage::Ended {
                    session: id,
                    reason,
                }),
                "the launcher may have dropped its receiver",
            );
            match slot.phase {
                Phase::Open | Phase::Closing => self.owed_close.push(id),
                Phase::Running { .. } | Phase::ClosedWhileRunning => {
                    slot.phase = Phase::Orphaned;
                    slot.pending.clear();
                    self.slots.insert(id, slot);
                }
                Phase::Opening(_) | Phase::CloseRunning | Phase::Orphaned => {}
            }
        }
    }

    /// The sessions owed a close, emptied.
    #[cfg(test)]
    pub(super) fn take_owed_closes(&mut self) -> Vec<SessionId> {
        std::mem::take(&mut self.owed_close)
    }

    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.slots.len()
    }

    /// An open session `id`, put in place without the launcher's guard.
    #[cfg(test)]
    pub(super) fn force_open_for_test(&mut self, id: SessionId, sink: ViewSink) {
        self.slots.insert(
            id,
            Slot {
                phase: Phase::Open,
                pending: Vec::new(),
                sink,
                next_seq: 0,
                version: 0,
                resend: false,
            },
        );
    }
}

/// The `Update` of a call whose reply arrived for an open session.
fn publish(
    id: SessionId,
    slot: &mut Slot,
    reply: crate::views::SessionReply,
    entry: UpdateEntry,
    stamp: Option<UserStamp>,
    covered: u64,
) -> ViewMessage {
    let (tree, refused) = match reply.tree {
        TreeReply::Same => {
            slot.resend = false;
            (None, None)
        }
        TreeReply::Valid(tree) => {
            slot.version += 1;
            slot.resend = false;
            (Some(tree), None)
        }
        TreeReply::Refused(reason) => {
            slot.resend = true;
            (None, Some(reason))
        }
    };
    ViewMessage::Update {
        session: id,
        version: slot.version,
        tree,
        refused,
        failed: None,
        covered,
        effects: reply.effects,
        stamp,
        entry,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::SessionReply;

    fn quiet() -> ViewSink {
        tokio::sync::mpsc::unbounded_channel().0
    }

    fn request() -> OpenView {
        OpenView {
            view: "list".into(),
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
        }
    }

    fn ok() -> SessionOutcome {
        SessionOutcome {
            reply: Ok(SessionReply {
                tree: TreeReply::Same,
                effects: Vec::new(),
            }),
            wake_gadget: false,
        }
    }

    /// Sessions with session 1 open and its open finished.
    fn one_open() -> Sessions {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        let work = sessions.take_work(SessionId(1)).expect("the open");
        sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
        sessions
    }

    fn pending(sessions: &mut Sessions) -> Vec<(UiEvent, u64)> {
        match sessions.take_work(SessionId(1)) {
            Some(SessionWork::Update { events, .. }) => events
                .into_iter()
                .map(|queued| (queued.event, queued.seq))
                .collect(),
            other => panic!("expected an update, got {other:?}"),
        }
    }

    fn query(text: &str) -> UiEvent {
        UiEvent::Query(text.into())
    }

    fn tick(key: &str) -> UiEvent {
        UiEvent::Tick(key.into())
    }

    #[test]
    fn two_query_changes_merge_in_place_with_the_newer_seq() {
        let mut sessions = one_open();
        let id = SessionId(1);
        sessions.send(id, query("a"), None);
        sessions.send(id, tick("t"), None);
        sessions.send(id, query("ab"), None);

        assert_eq!(pending(&mut sessions), [(query("ab"), 3), (tick("t"), 2)]);
    }

    #[test]
    fn an_event_after_a_barrier_appends() {
        for barrier in [UiEvent::Action("go".into()), UiEvent::Message("m".into())] {
            let mut sessions = one_open();
            let id = SessionId(1);
            sessions.send(id, query("a"), None);
            sessions.send(id, barrier.clone(), None);
            sessions.send(id, query("b"), None);

            let events: Vec<UiEvent> = pending(&mut sessions).into_iter().map(|e| e.0).collect();
            assert_eq!(
                events,
                [query("a"), barrier.clone(), query("b")],
                "{barrier:?}"
            );
        }
    }

    #[test]
    fn ticks_and_settings_merge_per_key_and_selections_merge() {
        let mut sessions = one_open();
        let id = SessionId(1);
        for event in [
            tick("x"),
            tick("y"),
            tick("x"),
            UiEvent::Setting {
                key: "units".into(),
                value: "1".into(),
            },
            UiEvent::Selected(Some("a".into())),
            UiEvent::Setting {
                key: "units".into(),
                value: "2".into(),
            },
            UiEvent::Selected(None),
        ] {
            sessions.send(id, event, None);
        }

        let events: Vec<UiEvent> = pending(&mut sessions).into_iter().map(|e| e.0).collect();
        assert_eq!(
            events,
            [
                tick("x"),
                tick("y"),
                UiEvent::Setting {
                    key: "units".into(),
                    value: "2".into()
                },
                UiEvent::Selected(None),
            ]
        );
    }

    #[test]
    fn the_view_sees_the_newest_value_before_an_action_and_none_from_after_it() {
        let mut sessions = one_open();
        let id = SessionId(1);
        sessions.send(id, query("a"), None);
        sessions.send(id, query("ab"), None);
        sessions.send(id, UiEvent::Action("copy".into()), None);
        sessions.send(id, query("abc"), None);

        let events: Vec<UiEvent> = pending(&mut sessions).into_iter().map(|e| e.0).collect();
        assert_eq!(
            events,
            [query("ab"), UiEvent::Action("copy".into()), query("abc")]
        );
    }

    #[test]
    fn an_unstamped_replacement_keeps_the_stamp_of_the_keystroke() {
        let stamp = |value| UserStamp {
            value,
            user_event_at: std::time::Instant::now(),
        };
        let mut sessions = one_open();
        let id = SessionId(1);
        sessions.send(id, query("a"), Some(stamp(4)));
        sessions.send(id, query("ab"), None);
        sessions.send(id, tick("t"), Some(stamp(9)));
        sessions.send(id, tick("t"), Some(stamp(7)));

        let Some(SessionWork::Update { events, .. }) = sessions.take_work(id) else {
            panic!("an update");
        };
        let kept: Vec<(UiEvent, Option<u64>)> = events
            .into_iter()
            .map(|queued| (queued.event, queued.stamp.map(|stamp| stamp.value)))
            .collect();
        assert_eq!(kept, [(query("ab"), Some(4)), (tick("t"), Some(9))]);
    }

    #[test]
    fn nine_sessions_refuse_the_ninth_open() {
        let mut sessions = Sessions::default();
        for id in 1..=MAX_SESSIONS as u64 {
            sessions
                .open(SessionId(id), request(), quiet())
                .expect("opens");
            let work = sessions.take_work(SessionId(id)).expect("the open");
            sessions.finish(SessionId(id), &work, Ok(Some(ok())), false);
            // Closing, its close call not run yet: still counted.
            sessions.close(SessionId(id));
        }

        assert_eq!(
            sessions.open(SessionId(9), request(), quiet()),
            Err(OpenRefused::TooMany(MAX_SESSIONS))
        );
    }

    #[test]
    fn a_second_launcher_session_of_one_gadget_is_refused_while_the_first_lives() {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        assert_eq!(
            sessions.open(SessionId(2), request(), quiet()),
            Err(OpenRefused::AlreadyOpen),
            "while opening"
        );
        let work = sessions.take_work(SessionId(1)).expect("the open");
        assert_eq!(
            sessions.open(SessionId(2), request(), quiet()),
            Err(OpenRefused::AlreadyOpen),
            "while its open runs"
        );
        sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
        sessions.close(SessionId(1));
        sessions
            .open(SessionId(2), request(), quiet())
            .expect("the first one is closing");
    }

    #[test]
    fn a_closed_session_takes_no_event() {
        let mut sessions = one_open();
        sessions.close(SessionId(1));
        assert_eq!(sessions.send(SessionId(1), query("a"), None), None);
        assert_eq!(sessions.send(SessionId(5), query("a"), None), None);
    }
}
