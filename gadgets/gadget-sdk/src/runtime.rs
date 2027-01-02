// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The typed core between the host's calls and the gadget's value.
//!
//! The SDK keeps the one value `Gadget::start` returned. A call takes it
//! out of its cell, runs the gadget's method on it and puts it back, so a
//! call made from inside a call finds the cell busy instead of borrowing
//! the value twice. The core speaks in the gadget's own types: decoding
//! what comes from the host and encoding what goes back is the adapter's
//! job, so the test harness drives this layer with typed values.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::fmt;
use std::marker::PhantomData;

use torchsnap_gadget_ui::{CallOrigin, Cmd, Effect, QueryResponse, Sub, ui};

use crate::executor::{self, Owner};
use crate::{Gadget, GadgetEvent, QueryRequest, StartContext, StatsReply, StatsRequest, catalog};

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;

// =========================================================
// Entry points
// =========================================================

/// Where a call into the gadget came from. It decides which effects of
/// the answer mean something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Start,
    Search,
    /// The user ran an action of a result.
    Result,
    /// The user pressed a global shortcut.
    Shortcut,
    /// The user ran an `action` item on the gadget's settings page.
    SettingsAction,
    /// A setting of the gadget changed.
    Setting,
    /// A timer of `Gadget::subscriptions` fired.
    Tick,
    /// The user copied something.
    ClipboardChange,
    /// A task started by a `Cmd` finished, and its message reached
    /// `update`. The host may have tied it to a user event, so it honours
    /// more than a tick does.
    Task,
    /// A task message the host cannot have tied to a user event: a sleep
    /// ended, the user answered a file panel, or a timer started the task.
    /// Its effects count as those of a tick.
    Unstamped,
}

impl Entry {
    pub fn name(self) -> &'static str {
        match self {
            Entry::Start => "start",
            Entry::Search => "query",
            Entry::Result => "result action",
            Entry::Shortcut => "shortcut",
            Entry::SettingsAction => "settings action",
            Entry::Setting => "setting change",
            Entry::Tick => "timer tick",
            Entry::ClipboardChange => "clipboard change",
            Entry::Task => "task message",
            Entry::Unstamped => "task message without a stamp",
        }
    }
}

impl Entry {
    /// Where a call from this entry point comes from, which decides the
    /// effects the host honours. A task message (`Entry::Task`) is the
    /// widest of the background entries: the host honours `dismiss` and
    /// `fail` when the task descends from a user event that is
    /// still recent, so the SDK lets them through.
    fn origin(self) -> CallOrigin {
        match self {
            Entry::Result => CallOrigin::ResultAction,
            Entry::Shortcut => CallOrigin::Shortcut,
            Entry::SettingsAction => CallOrigin::SettingsAction,
            Entry::Task => CallOrigin::StampedTask,
            Entry::Start
            | Entry::Setting
            | Entry::Tick
            | Entry::ClipboardChange
            | Entry::Unstamped => CallOrigin::Background,
            Entry::Search => CallOrigin::Search,
        }
    }
}

/// Whether the host honours `effect` from `entry`. The host stays the
/// authority; the SDK uses this to tell a test when the host would drop
/// an effect.
pub fn honoured(entry: Entry, effect: &Effect) -> bool {
    effect.allowed_from(entry.origin())
}

/// An effect the SDK dropped before it left the gadget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    pub effect: &'static str,
    pub entry: Entry,
}

/// What a call answered and what the SDK dropped on the way.
#[derive(Debug)]
pub struct Done<T> {
    pub value: T,
    pub dropped: Vec<Dropped>,
}

/// Why a call did not reach the gadget.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// No gadget is started, or its start failed.
    NotStarted,
    /// A call is running on the gadget already.
    Busy,
    /// Another gadget type is the one that is started.
    OtherGadget(&'static str),
}

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unavailable::NotStarted => f.write_str("the gadget is not started"),
            Unavailable::Busy => f.write_str("the gadget is busy with another call"),
            Unavailable::OtherGadget(name) => {
                write!(f, "another gadget is started on this thread: {name}")
            }
        }
    }
}

// =========================================================
// The cell
// =========================================================

struct Held {
    value: Box<dyn Any>,
    type_id: TypeId,
    type_name: &'static str,
    /// Calls `G::stop` on a value of the type the cell was filled with.
    stop: fn(Box<dyn Any>),
}

enum Slot {
    Empty,
    Held(Held),
    Busy,
}

thread_local! {
    static CELL: RefCell<Slot> = const { RefCell::new(Slot::Empty) };
}

/// The value taken out of the cell for the length of one call. Dropping
/// it puts the value back, also while a panic unwinds, so a test that
/// catches a gadget's panic still finds the gadget.
struct Lease<G: Gadget> {
    held: Option<Held>,
    gadget: PhantomData<fn() -> G>,
}

impl<G: Gadget> Lease<G> {
    fn gadget(&mut self) -> &mut G {
        self.held
            .as_mut()
            .and_then(|held| held.value.downcast_mut::<G>())
            .expect("a lease is only made for a held value of its own type")
    }
}

impl<G: Gadget> Drop for Lease<G> {
    fn drop(&mut self) {
        if let Some(held) = self.held.take() {
            CELL.with(|cell| *cell.borrow_mut() = Slot::Held(held));
        }
    }
}

fn erased_stop<G: Gadget>(value: Box<dyn Any>) {
    if let Ok(gadget) = value.downcast::<G>() {
        gadget.stop();
    }
}

fn lease<G: Gadget>() -> Result<Lease<G>, Unavailable> {
    CELL.with(|cell| {
        let mut slot = cell.borrow_mut();
        match std::mem::replace(&mut *slot, Slot::Busy) {
            Slot::Held(held) if held.type_id == TypeId::of::<G>() => Ok(Lease {
                held: Some(held),
                gadget: PhantomData,
            }),
            Slot::Held(held) => {
                let name = held.type_name;
                *slot = Slot::Held(held);
                Err(Unavailable::OtherGadget(name))
            }
            Slot::Empty => {
                *slot = Slot::Empty;
                Err(Unavailable::NotStarted)
            }
            Slot::Busy => Err(Unavailable::Busy),
        }
    })
}

// =========================================================
// Calls
// =========================================================

/// Drop the effects of `cmd` the host cannot use from `entry`, with a
/// warn record each. The host acts on the effects of an action and of a
/// shortcut itself and tells which it drops, so those pass.
///
/// The guest has to drop these, as the host can't: an update answers the
/// effects of several events in one list, which the host takes as one
/// call. Without this gate a timer tick's `dismiss` could close the
/// launcher when the tick shares a call with the answer to a user's
/// action, and a task's `open-view` could pass as the action's. The
/// host asks the table again, because it can't trust a guest.
fn gate<M>(entry: Entry, cmd: Cmd<M>) -> Done<Cmd<M>> {
    if matches!(entry, Entry::Result | Entry::Shortcut) {
        return Done {
            value: cmd,
            dropped: Vec::new(),
        };
    }
    let mut dropped = Vec::new();
    for effect in cmd.effects() {
        if honoured(entry, &effect) {
            continue;
        }
        warn_dropped(entry, &effect);
        dropped.push(Dropped {
            effect: effect.name(),
            entry,
        });
    }
    Done {
        value: cmd.retain_effects(|effect| honoured(entry, effect)),
        dropped,
    }
}

fn warn_dropped(entry: Entry, effect: &Effect) {
    let (name, entry) = (effect.name(), entry.name());
    match effect {
        // The record is the only place left for what the message said.
        Effect::Fail(text) => crate::warn!(
            effect = name, entry = entry, text = text.as_str();
            "Dropped the {name} effect at the {entry} entry point: nothing there can act on it. \
             It said: {text}"
        ),
        _ => crate::warn!(
            effect = name, entry = entry;
            "Dropped the {name} effect at the {entry} entry point: nothing there can act on it"
        ),
    }
}

fn warn_unavailable(call: &str, why: &Unavailable) {
    crate::warn!(call = call; "Could not pass the {call} call to the gadget: {why}");
}

fn take_held() -> Option<Held> {
    CELL.with(|cell| {
        let mut slot = cell.borrow_mut();
        match std::mem::replace(&mut *slot, Slot::Empty) {
            Slot::Held(held) => Some(held),
            Slot::Busy => {
                *slot = Slot::Busy;
                None
            }
            Slot::Empty => None,
        }
    })
}

/// Whether a call runs on the gadget right now, with its value out of the
/// cell.
fn is_busy() -> bool {
    CELL.with(|cell| matches!(*cell.borrow(), Slot::Busy))
}

thread_local! {
    /// Effects of a call that has no reply to carry them: the start, a
    /// query, and the tasks that finish while those run. The next
    /// `gadget-events.update` returns them.
    static HELD: RefCell<Vec<Effect>> = const { RefCell::new(Vec::new()) };
}

/// The effects held for the next `update`, oldest first.
pub(crate) fn take_held_effects() -> Vec<Effect> {
    HELD.with(|held| std::mem::take(&mut *held.borrow_mut()))
}

pub(crate) fn hold(effects: Vec<Effect>) {
    HELD.with(|held| held.borrow_mut().extend(effects));
}

/// Start the gadget. A gadget that is still held is stopped first.
/// `Err` is the text the gadget gave for refusing to start, or says the
/// gadget is busy: the call that holds the value puts it back when it
/// ends and would overwrite the new one, which would be dropped without
/// a `stop`. The `Ok` side lists the effects of the start that were
/// dropped. The tasks the start asked for are spawned; the caller drives
/// them once the value is held.
pub fn start<G: Gadget>() -> Result<Vec<Dropped>, String> {
    if is_busy() {
        let why = Unavailable::Busy;
        warn_unavailable("start", &why);
        return Err(why.to_string());
    }
    if let Some(held) = take_held() {
        let type_name = held.type_name;
        crate::warn!(
            gadget = type_name;
            "Stopped the gadget that was started already ({type_name}), as a new one starts"
        );
        executor::drop_all_owners();
        crate::views::forget_sessions();
        (held.stop)(held.value);
    }
    let (value, mut cmd) = G::start(StartContext::new())?;
    // The host built a new instance for this start, which holds no
    // catalog yet.
    catalog::forget_published();
    catalog::mark_dirty();
    executor::spawn_tasks::<G::Msg>(Owner::Gadget, cmd.take_tasks());
    let done = gate(Entry::Start, cmd);
    hold(done.value.into_effects());
    CELL.with(|cell| {
        *cell.borrow_mut() = Slot::Held(Held {
            value: Box::new(value),
            type_id: TypeId::of::<G>(),
            type_name: std::any::type_name::<G>(),
            stop: erased_stop::<G>,
        });
    });
    Ok(done.dropped)
}

/// Stop whatever gadget is held, by the stop its own type stored, and
/// empty the cell. A cell that holds nothing stays as it is, and so does
/// one whose value a running call holds: that value is not here to stop.
pub fn stop() {
    if is_busy() {
        warn_unavailable("stop", &Unavailable::Busy);
        return;
    }
    executor::drop_all_owners();
    HELD.with(|held| held.borrow_mut().clear());
    catalog::forget_published();
    // The host ends every session of a gadget it disables.
    crate::views::forget_sessions();
    if let Some(held) = take_held() {
        (held.stop)(held.value);
    }
}

/// Deliver `event` to `Gadget::update`. The effects of the answer are
/// dropped for the entry points that cannot use them. The tasks of the
/// answer are spawned, which replaces a running task under the same key.
pub fn dispatch<G: Gadget>(
    entry: Entry,
    event: GadgetEvent<G::Msg>,
) -> Result<Done<Cmd<G::Msg>>, Unavailable> {
    let mut done = dispatch_untasked::<G>(entry, event)?;
    executor::spawn_tasks::<G::Msg>(Owner::Gadget, done.value.take_tasks());
    Ok(done)
}

/// [`dispatch`] for an entry point that never drives tasks: the answer
/// keeps its tasks, so the caller can say that it dropped them.
pub fn dispatch_untasked<G: Gadget>(
    entry: Entry,
    event: GadgetEvent<G::Msg>,
) -> Result<Done<Cmd<G::Msg>>, Unavailable> {
    let mut lease = lease::<G>().inspect_err(|why| warn_unavailable(entry.name(), why))?;
    catalog::mark_dirty();
    let cmd = lease.gadget().update(event);
    drop(lease);
    Ok(gate(entry, cmd))
}

/// What one drive of the executor produced.
#[derive(Debug, Default)]
pub struct Driven {
    /// The honoured effects of the task messages, in order.
    pub effects: Vec<Effect>,
    pub dropped: Vec<Dropped>,
    /// Tasks of the gadget are still ready after the round bound, so
    /// another call must run them.
    pub more: bool,
}

/// Run the gadget's tasks that are ready, and feed each finished one's
/// message to `Gadget::update`, until none is ready or the round bound is
/// reached. A message can spawn tasks, which run in the next round.
pub fn drive<G: Gadget>() -> Driven {
    drive_as::<G>(Entry::Task)
}

/// [`drive`], taking the messages of the finished tasks as `entry`.
pub fn drive_as<G: Gadget>(entry: Entry) -> Driven {
    let mut driven = Driven::default();
    driven.more = executor::run(Owner::Gadget, |output| {
        // A `Cmd::run` task ends without a message.
        let Some(output) = output else { return };
        let message = *output
            .downcast::<G::Msg>()
            .expect("the tasks of this gadget produce its message type");
        // A call that cannot reach the gadget has written its own warn.
        if let Ok(done) = dispatch::<G>(entry, GadgetEvent::Msg(message)) {
            driven.dropped.extend(done.dropped);
            driven.effects.extend(done.value.into_effects());
        }
    });
    driven
}

/// The message the timer `key` of the gadget's current subscriptions
/// delivers, or `None` when no such timer is subscribed any more.
pub fn tick_message<G: Gadget>(key: &str) -> Result<Option<G::Msg>, Unavailable> {
    let mut lease = lease::<G>().inspect_err(|why| warn_unavailable("timer tick", why))?;
    let subscriptions = lease.gadget().subscriptions();
    Ok(subscriptions.into_iter().find_map(|entry| match entry {
        torchsnap_gadget_ui::Sub::Every(timer) if timer.key() == key => Some(timer.message()),
        _ => None,
    }))
}

/// The gadget's subscriptions now.
pub fn subscriptions<G: Gadget>() -> Result<Vec<Sub<G::Msg>>, Unavailable> {
    let mut lease = lease::<G>().inspect_err(|why| warn_unavailable("subscriptions", why))?;
    Ok(lease.gadget().subscriptions())
}

/// Ask `Gadget::query`. The host honours no effect from a query, so
/// the answer's effects are dropped. Its tasks are spawned.
pub fn query<G: Gadget>(
    request: &QueryRequest,
) -> Result<Done<QueryResponse<G::Msg>>, Unavailable> {
    let mut lease = lease::<G>().inspect_err(|why| warn_unavailable("query", why))?;
    let (response, mut cmd) = lease.gadget().query(request);
    drop(lease);
    executor::spawn_tasks::<G::Msg>(Owner::Gadget, cmd.take_tasks());
    let dropped = gate(Entry::Search, cmd).dropped;
    Ok(Done {
        value: response,
        dropped,
    })
}

pub fn stats<G: Gadget>(request: &StatsRequest) -> Result<StatsReply, String> {
    let mut lease = lease::<G>().map_err(|why| {
        warn_unavailable("stats", &why);
        why.to_string()
    })?;
    lease.gadget().stats(request)
}

pub fn catalog<G: Gadget>() -> Result<Vec<ui::Item<G::Msg>>, Unavailable> {
    let mut lease = lease::<G>().inspect_err(|why| warn_unavailable("catalog", why))?;
    Ok(lease.gadget().catalog())
}

/// Run `f` on the started gadget, for a test that wants to look at its
/// state. `f` may change the value, so the catalog is published again at
/// the end of the next call when it changed.
pub fn with_gadget<G: Gadget, R>(f: impl FnOnce(&mut G) -> R) -> Result<R, Unavailable> {
    let mut lease = lease::<G>()?;
    catalog::mark_dirty();
    Ok(f(lease.gadget()))
}

/// What every call into the gadget does before it returns to the host:
/// publish the catalog if the call changed it. The harness ends its calls
/// the same way, so a test sees the publishes the host would.
pub fn end_of_call<G: Gadget>() {
    catalog::sync::<G>();
}
