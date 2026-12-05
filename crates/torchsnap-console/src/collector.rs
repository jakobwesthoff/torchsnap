// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The collector: every record of the process ends in `push`, which
//! stores it in a bounded buffer that exists only while the console
//! setting is on (ADR 0084).

use std::collections::{HashMap, VecDeque};
use std::io::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use tokio::sync::watch;

use super::file_fields::{file_duration, file_fields};
use super::file_limit::{
    Admit, FILE_LINES_PER_WINDOW, FILE_WINDOW, FileLimiter, LimitClass, MAX_FILE_BYTES_PER_WINDOW,
    line_cost,
};
use super::file_text::file_text;
use super::log::Log;
use super::record::{Level, MAX_MESSAGE_BYTES, OpId, Origin, Record, Value};
use super::stack::{CaptureBudget, Stack};

// =========================================================
// Bound
//
// 10,000 records is the capacity the old console ran with. The byte
// limit is what makes that a memory bound: a record has caps on its
// message, keys and text values but none on its field count, so a ring
// cuts a record larger than its whole budget before it holds it
// (`Record::fit_to`). Warn and Error get a ring of their own so that a
// stream of Debug records cannot push the errors out.
// =========================================================

#[derive(Debug, Clone, Copy)]
pub struct RingLimits {
    pub max_records: usize,
    pub max_bytes: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Warn and Error.
    pub important: RingLimits,
    /// Trace, Debug and Info.
    pub other: RingLimits,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            important: RingLimits {
                max_records: 2_000,
                max_bytes: 4 * 1024 * 1024,
            },
            other: RingLimits {
                max_records: 8_000,
                max_bytes: 12 * 1024 * 1024,
            },
        }
    }
}

/// An operation that is open for this long gets one "still running"
/// record.
pub const STUCK_THRESHOLD: Duration = Duration::from_secs(5);

/// Open operations the collector tracks for the "still running" check.
const MAX_TRACKED_OPERATIONS: usize = 256;

// =========================================================
// Guest records on stderr
//
// In debug builds a guest record is also written to stderr, the way
// the app's logger writes host records, so the output of a dev run
// shows what gadgets log. The mirror sits in front of the `enabled`
// check of `record_guest` and never touches the buffer: writing a line
// to stderr collects nothing, so the rule that an off console holds no
// record stays intact. Gadgets are Torchsnap's own code, hence the
// threshold of the app's logger for its own crates applies.
// =========================================================

/// Where the mirrored lines go.
type Mirror = Box<dyn Fn(&str) + Send + Sync>;

/// The most verbose level that is mirrored.
const MIRROR_FROM: Level = Level::Info;

/// The stderr line of a guest record, or `None` below [`MIRROR_FROM`].
/// The format is the one of the app's logger, with `gadget:<id>` as the
/// target. Fields and durations stay with the console.
fn guest_mirror_line(gadget: &str, level: Level, message: &str) -> Option<String> {
    if level < MIRROR_FROM {
        return None;
    }
    Some(format!(
        "torchsnap {} gadget:{}: {}",
        level.label(),
        file_text(gadget, MAX_FILE_LABEL_BYTES),
        file_text(message, MAX_GADGET_FILE_MESSAGE_BYTES)
    ))
}

/// What the log file takes of a record: warn and error, with every
/// piece of text already through [`file_text`] (ADR 0087), so the app only
/// puts the pieces on a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecord {
    pub origin: Origin,
    /// The gadget the record is about.
    pub gadget: Option<String>,
    pub target: String,
    pub level: Level,
    pub message: String,
    /// The fields as the line shows them (see [`file_fields`]), every field
    /// of the record.
    pub fields: Vec<(String, String)>,
    /// How long the record's operation took, as `12.4ms`.
    pub duration: Option<String>,
    /// Where an error or warning of the host was written, for the line of
    /// the log file to end with. Only records that are not about a gadget
    /// carry one: what a gadget can provoke stays out of the file's budget.
    /// The stack is unresolved; the writer resolves it.
    pub stack: Option<Stack>,
}

/// What [`Collector::file_feed`] turns into a [`FileRecord`]: the raw text
/// of one record.
pub(super) struct FileEntry<'a> {
    pub origin: Origin,
    pub gadget: Option<&'a str>,
    pub target: &'a str,
    pub level: Level,
    pub message: &'a str,
    pub fields: &'a [(String, Value)],
    pub duration: Option<Duration>,
    pub stack: Option<&'a Stack>,
}

/// Takes the warn and error records of the gadget runtime and of
/// gadgets. The app writes them into its log file (ADR 0087).
type FileMirror = Box<dyn Fn(&FileRecord) + Send + Sync>;

/// The longest message of a host record in the log file.
const MAX_HOST_FILE_MESSAGE_BYTES: usize = MAX_MESSAGE_BYTES;

/// The longest message of a record that a gadget writes or triggers.
const MAX_GADGET_FILE_MESSAGE_BYTES: usize = 1024;

/// The longest target or gadget id on a file line.
const MAX_FILE_LABEL_BYTES: usize = 128;

fn stderr_mirror() -> Option<Mirror> {
    cfg!(debug_assertions).then(|| {
        Box::new(|line: &str| {
            // A failed write to stderr has nowhere left to be reported.
            torchsnap_base::best_effort::discard(
                writeln!(std::io::stderr().lock(), "{line}"),
                "a failed write to stderr has nowhere left to be reported",
            );
        }) as Mirror
    })
}

// =========================================================
// Buffer
// =========================================================

struct Slot {
    /// Position of this record among everything its ring ever took.
    /// Gapless, so the gap between two positions is a record count.
    ordinal: u64,
    record: Arc<Record>,
    bytes: usize,
}

struct Ring {
    slots: VecDeque<Slot>,
    next_ordinal: u64,
    /// Ordinals below this were emptied by `clear` and count as
    /// nothing that anyone missed.
    floor: u64,
    bytes: usize,
    limits: RingLimits,
}

impl Ring {
    fn new(limits: RingLimits) -> Self {
        Self {
            slots: VecDeque::new(),
            next_ordinal: 0,
            floor: 0,
            bytes: 0,
            limits,
        }
    }

    fn first_held(&self) -> u64 {
        self.slots
            .front()
            .map_or(self.next_ordinal, |slot| slot.ordinal)
    }

    fn push(&mut self, record: Arc<Record>, bytes: usize) {
        self.slots.push_back(Slot {
            ordinal: self.next_ordinal,
            record,
            bytes,
        });
        self.next_ordinal += 1;
        self.bytes += bytes;
        while self.slots.len() > 1
            && (self.slots.len() > self.limits.max_records || self.bytes > self.limits.max_bytes)
        {
            let evicted = self.slots.pop_front().expect("more than one slot is held");
            self.bytes -= evicted.bytes;
        }
    }

    fn clear(&mut self) {
        self.slots.clear();
        self.bytes = 0;
        self.floor = self.next_ordinal;
    }
}

struct Rings {
    important: Ring,
    other: Ring,
}

impl Rings {
    fn new(limits: Limits) -> Self {
        Self {
            important: Ring::new(limits.important),
            other: Ring::new(limits.other),
        }
    }

    fn ring_mut(&mut self, level: Level) -> &mut Ring {
        if level.is_important() {
            &mut self.important
        } else {
            &mut self.other
        }
    }

    fn both(&self) -> [&Ring; 2] {
        [&self.important, &self.other]
    }
}

struct State {
    /// `None` while the console setting is off.
    rings: Option<Rings>,
    /// Counts across off and on, so a record's number never repeats.
    next_seq: u64,
    /// Changes whenever collection stops, which ends every
    /// subscription of the run before.
    epoch: u64,
}

struct OpenOperation {
    target: String,
    gadget: Option<String>,
    started: Instant,
    reported: bool,
    /// Tracked for the log file alone: the console holds no record under
    /// this operation's id, so a warning about it names none.
    watched_only: bool,
}

/// The value of [`Shared::file_level`] while the log file is off: one past
/// the last [`Level::index`].
const FILE_OFF: u8 = Level::ALL.len() as u8;

pub(super) struct Shared {
    enabled: AtomicBool,
    next_op: AtomicU64,
    limits: Limits,
    state: Mutex<State>,
    /// Holds the newest `seq`. Only waking readers matters, the
    /// records themselves live in the rings.
    newest: watch::Sender<u64>,
    open_operations: Mutex<HashMap<OpId, OpenOperation>>,
    /// Receives the stderr line of each guest record that passes
    /// [`guest_mirror_line`]. `None` in release builds.
    mirror: Option<Mirror>,
    /// Set once by the app in release builds that keep a log file. Warn
    /// and error guest records reach it whatever the console setting
    /// says, and like the stderr mirror it never touches the buffer.
    file_mirror: OnceLock<FileMirror>,
    /// What each gadget may add to the log file.
    file_limiter: Mutex<FileLimiter>,
    /// The most verbose level the log file takes, as a [`Level::index`], or
    /// [`FILE_OFF`]. Changed at run time by the Developer page's setting.
    file_level: AtomicU8,
    /// How many stacks the host's records may capture per second.
    capture: CaptureBudget,
}

impl Shared {
    /// A poisoned lock is recovered, never unwrapped: a record written
    /// from the panic hook must not abort the process.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open_operations(&self) -> MutexGuard<'_, HashMap<OpId, OpenOperation>> {
        self.open_operations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

// =========================================================
// Collector
// =========================================================

/// Cheap to clone. All clones are the same collector.
#[derive(Clone)]
pub struct Collector {
    pub(super) shared: Arc<Shared>,
}

impl Collector {
    /// A collector that starts off or on, as the stored setting says.
    pub fn new(enabled: bool) -> Self {
        Self::with_limits(enabled, Limits::default())
    }

    pub fn with_limits(enabled: bool, limits: Limits) -> Self {
        Self::build(enabled, limits, stderr_mirror())
    }

    fn build(enabled: bool, limits: Limits, mirror: Option<Mirror>) -> Self {
        let (newest, _) = watch::channel(0);
        let collector = Self {
            shared: Arc::new(Shared {
                enabled: AtomicBool::new(false),
                next_op: AtomicU64::new(1),
                limits,
                state: Mutex::new(State {
                    rings: None,
                    next_seq: 0,
                    epoch: 0,
                }),
                newest,
                open_operations: Mutex::new(HashMap::new()),
                mirror,
                file_mirror: OnceLock::new(),
                file_limiter: Mutex::new(FileLimiter::default()),
                file_level: AtomicU8::new(Level::Warn.index() as u8),
                capture: CaptureBudget::new(),
            }),
        };
        collector.set_enabled(enabled);
        collector
    }

    /// Whether a gadget should format a guest record of `level`. A
    /// gadget asks before it formats, so this says yes exactly when
    /// `record_guest` would do something with the record.
    pub fn wants_guest_record(&self, level: Level) -> bool {
        self.wants(level) || (self.shared.mirror.is_some() && level >= MIRROR_FROM)
    }

    /// Whether a record of `level` written by the host is taken: by the
    /// console while it collects, by the log file down to its level.
    /// The host asks before it formats.
    pub fn wants(&self, level: Level) -> bool {
        self.is_enabled() || (self.shared.file_mirror.get().is_some() && self.file_takes(level))
    }

    /// Sets the most verbose level the log file takes, or `None` to turn
    /// the file off. Warn is the default.
    pub fn set_file_level(&self, level: impl Into<Option<Level>>) {
        let stored = level.into().map_or(FILE_OFF, |level| level.index() as u8);
        self.shared.file_level.store(stored, Ordering::Relaxed);
    }

    /// The most verbose level the log file takes, `None` while it is off.
    pub fn file_level(&self) -> Option<Level> {
        Level::ALL
            .get(usize::from(self.shared.file_level.load(Ordering::Relaxed)))
            .copied()
    }

    /// Whether the log file takes a record of `level`.
    fn file_takes(&self, level: Level) -> bool {
        self.file_level()
            .is_some_and(|most_verbose| level >= most_verbose)
    }

    /// Hands the warn and error records of the host and of gadgets to
    /// `mirror`, also while the console is off. Only the first mirror
    /// counts; the return value says whether this one was taken.
    pub fn set_file_mirror(&self, mirror: impl Fn(&FileRecord) + Send + Sync + 'static) -> bool {
        self.shared.file_mirror.set(Box::new(mirror)).is_ok()
    }

    /// A host line about a limit, written straight to the mirror so that it
    /// does not count against the budget it reports.
    fn limit_note(&self, mirror: &FileMirror, gadget: &str, message: &str) {
        mirror(&FileRecord {
            origin: Origin::Host,
            gadget: Some(file_text(gadget, MAX_FILE_LABEL_BYTES)),
            target: "log.limit".to_owned(),
            level: Level::Warn,
            message: message.to_owned(),
            fields: Vec::new(),
            duration: None,
            stack: None,
        });
    }

    /// Hands a record to the file mirror: the one place that builds the
    /// file copy, from the raw text and before any cap of the console.
    /// Called outside the buffer's lock, by `Log::write` and
    /// `record_guest` only; the `log` crate's records reach the file
    /// through the app's logger.
    pub(super) fn file_feed(&self, entry: FileEntry<'_>) {
        let FileEntry {
            origin,
            gadget,
            target,
            level,
            message,
            fields,
            duration,
            stack,
        } = entry;
        if !self.file_takes(level) {
            return;
        }
        let Some(mirror) = self.shared.file_mirror.get() else {
            return;
        };
        // A gadget's own records and what it triggers at will are limited;
        // the host's records about it (a trap, a failed start) are not.
        let class = match (origin, gadget) {
            (Origin::Guest, Some(_)) => Some(LimitClass::Guest),
            (Origin::Host, Some(_)) if target.starts_with("gadget.cap.") => {
                Some(LimitClass::Capability)
            }
            _ => None,
        };
        // The text as it goes into the file. The limiter counts exactly
        // these bytes, so escaping cannot make a line cost more than it
        // was counted at.
        let message_cap = if class.is_some() {
            MAX_GADGET_FILE_MESSAGE_BYTES
        } else {
            match origin {
                Origin::Host => MAX_HOST_FILE_MESSAGE_BYTES,
                Origin::Guest => MAX_GADGET_FILE_MESSAGE_BYTES,
            }
        };
        let message = file_text(message, message_cap);
        let fields = file_fields(origin, fields);
        let duration = duration.map(file_duration);
        if let (Some(class), Some(gadget)) = (class, gadget) {
            let bytes = line_cost(&message, &fields, duration.as_deref());
            let admit = self
                .shared
                .file_limiter
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .admit(gadget, class, level.is_important(), bytes, Instant::now());
            match admit {
                Admit::Dropped => return,
                Admit::FirstDropped => {
                    self.limit_note(mirror, gadget, &format!(
                        "log lines of gadget {} are limited to {FILE_LINES_PER_WINDOW} lines and {} KiB per {} s, further lines are dropped",
                        file_text(gadget, MAX_FILE_LABEL_BYTES),
                        MAX_FILE_BYTES_PER_WINDOW / 1024,
                        FILE_WINDOW.as_secs()
                    ));
                    return;
                }
                Admit::Admitted { resumed: 0 } => {}
                Admit::Admitted { resumed } => self.limit_note(
                    mirror,
                    gadget,
                    &format!(
                        "{resumed} log lines of gadget {} were dropped in the last window",
                        file_text(gadget, MAX_FILE_LABEL_BYTES)
                    ),
                ),
            }
        }
        mirror(&FileRecord {
            origin,
            gadget: gadget.map(|id| file_text(id, MAX_FILE_LABEL_BYTES)),
            target: file_text(target, MAX_FILE_LABEL_BYTES),
            level,
            message,
            fields,
            duration,
            stack: stack.filter(|_| gadget.is_none()).cloned(),
        });
    }

    /// The stack to attach to a host record of `level`, or `None`.
    ///
    /// Errors and warnings capture while the console collects, and with
    /// the console off when a log file mirror takes the record. A record
    /// about a gadget captures only for the console: the log file takes no
    /// stack of what a gadget can provoke. A capture nobody reads is wasted,
    /// so nothing is captured for a collector that has neither the console
    /// nor a mirror.
    pub(super) fn capture_stack(&self, level: Level, about_gadget: bool) -> Option<Stack> {
        let console = self.is_enabled();
        let wanted = match level {
            Level::Error | Level::Warn => {
                console || (!about_gadget && self.shared.file_mirror.get().is_some())
            }
            _ => false,
        };
        if !wanted {
            return None;
        }
        Stack::capture_for(level, &self.shared.capture)
    }

    /// One atomic load. Every way in checks this before it formats or
    /// allocates anything.
    pub fn is_enabled(&self) -> bool {
        self.shared.enabled.load(Ordering::Relaxed)
    }

    /// Turn collection on or off. Called on core's runtime when the
    /// setting changes, never on the main thread, and takes the lock
    /// that `push` takes.
    pub fn set_enabled(&self, enabled: bool) {
        let mut state = self.shared.state();
        if enabled == state.rings.is_some() {
            return;
        }
        if enabled {
            state.rings = Some(Rings::new(self.shared.limits));
            self.shared.enabled.store(true, Ordering::Relaxed);
            let note = Record::new(
                Level::Info,
                Origin::Host,
                "console.enabled",
                "Collecting records from now on",
            );
            self.push_locked(&mut state, note);
        } else {
            self.shared.enabled.store(false, Ordering::Relaxed);
            state.rings = None;
            state.epoch += 1;
            let newest = state.next_seq;
            self.shared.newest.send_modify(|value| *value = newest);
            // With a file mirror the operations stay watched: a call that
            // began while the console was on can still hang. The console
            // has no record under their ids from here on.
            let mut open = self.shared.open_operations();
            if self.shared.file_mirror.get().is_some() {
                for op in open.values_mut() {
                    op.watched_only = true;
                }
            } else {
                open.clear();
            }
        }
    }

    /// A handle for host code. It has no gadget and no operation.
    pub fn log(&self) -> Log {
        Log::new(self.clone())
    }

    /// The only place a record enters the buffer.
    pub(super) fn push(&self, record: Record) {
        if !self.is_enabled() {
            return;
        }
        let record = record.capped();
        let mut state = self.shared.state();
        self.push_locked(&mut state, record);
    }

    fn push_locked(&self, state: &mut State, record: Record) {
        let State {
            rings, next_seq, ..
        } = state;
        let Some(rings) = rings else { return };
        let ring = rings.ring_mut(record.level);
        let mut record = record.fit_to(ring.limits.max_bytes);
        let bytes = record.payload_bytes();
        *next_seq += 1;
        record.seq = *next_seq;
        let seq = record.seq;
        ring.push(Arc::new(record), bytes);
        self.shared.newest.send_modify(|value| *value = seq);
    }

    /// The entry the gadgets' WIT `logging.log` import reaches. The
    /// host knows the gadget and the operation, so a gadget passes
    /// no ids.
    pub fn record_guest(
        &self,
        gadget: &str,
        op: Option<OpId>,
        level: Level,
        message: String,
        fields: Vec<(String, Value)>,
        duration: Option<Duration>,
    ) {
        if let Some(mirror) = &self.shared.mirror
            && let Some(line) = guest_mirror_line(gadget, level, &message)
        {
            mirror(&line);
        }
        self.file_feed(FileEntry {
            origin: Origin::Guest,
            gadget: Some(gadget),
            target: "gadget.log",
            level,
            message: &message,
            fields: &fields,
            duration,
            stack: None,
        });
        if !self.is_enabled() {
            return;
        }
        let mut record = Record::new(level, Origin::Guest, "gadget.log", message);
        record.gadget = Some(gadget.to_owned());
        record.fields = fields;
        record.duration = duration;
        record.op = op;
        self.push(record);
    }

    pub(super) fn next_op_id(&self) -> OpId {
        self.shared.next_op.fetch_add(1, Ordering::Relaxed)
    }

    /// How many records are held.
    pub fn len(&self) -> usize {
        self.shared.state().rings.as_ref().map_or(0, |rings| {
            rings.both().iter().map(|ring| ring.slots.len()).sum()
        })
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the buffer exists. False while the setting is off.
    pub fn holds_buffer(&self) -> bool {
        self.shared.state().rings.is_some()
    }

    /// The payload bytes of every held record.
    pub fn held_bytes(&self) -> usize {
        self.shared
            .state()
            .rings
            .as_ref()
            .map_or(0, |rings| rings.both().iter().map(|ring| ring.bytes).sum())
    }

    /// Every held record in `seq` order.
    pub fn records(&self) -> Vec<Arc<Record>> {
        let state = self.shared.state();
        let Some(rings) = &state.rings else {
            return Vec::new();
        };
        let mut all: Vec<_> = rings
            .both()
            .iter()
            .flat_map(|ring| ring.slots.iter().map(|slot| Arc::clone(&slot.record)))
            .collect();
        all.sort_by_key(|record| record.seq);
        all
    }

    /// Empty the buffer for everyone. Subscriptions jump over what was
    /// held without counting it as missed.
    pub fn clear(&self) {
        if let Some(rings) = &mut self.shared.state().rings {
            rings.important.clear();
            rings.other.clear();
        }
    }

    /// A subscription starting at the oldest held record, or `None`
    /// while the console setting is off.
    pub fn subscribe(&self) -> Option<Subscription> {
        let state = self.shared.state();
        let rings = state.rings.as_ref()?;
        Some(Subscription {
            shared: Arc::clone(&self.shared),
            newest: self.shared.newest.subscribe(),
            epoch: state.epoch,
            passed: [rings.important.first_held(), rings.other.first_held()],
        })
    }

    /// Subscriptions that are alive. Dropping one lowers the count.
    pub fn subscriber_count(&self) -> usize {
        self.shared.newest.receiver_count()
    }
}

// =========================================================
// Operations that stay open
//
// A hung guest call writes no record until it ends, and the calls
// queued behind it write none either. The collector therefore tracks
// open operations and a task reports each one that stays open.
// =========================================================

impl Collector {
    /// Operations the "still running" check currently watches.
    pub fn open_operation_count(&self) -> usize {
        self.shared.open_operations().len()
    }

    pub(super) fn track_operation(&self, id: OpId, target: &str, gadget: Option<&str>) {
        self.track(id, target, gadget, false);
    }

    /// Watch an operation that started while the console was off, so that
    /// a call which never returns still leaves its "is still running"
    /// line in the log file. Nothing is tracked without a file mirror.
    /// The caller has already decided the operation is inert, so the
    /// console state is not asked again: the console may switch on
    /// between that decision and this call.
    pub(super) fn watch_inert_for_file(&self, target: &str, gadget: Option<&str>) -> Option<OpId> {
        self.shared.file_mirror.get()?;
        let id = self.next_op_id();
        self.track(id, target, gadget, true).then_some(id)
    }

    /// Whether a watchdog tick has anyone to tell: the console, or the
    /// log file through its mirror.
    fn watches(&self) -> bool {
        self.is_enabled() || self.shared.file_mirror.get().is_some()
    }

    /// Whether the entry was taken: the bound of
    /// [`MAX_TRACKED_OPERATIONS`] leaves later operations unwatched.
    fn track(&self, id: OpId, target: &str, gadget: Option<&str>, watched_only: bool) -> bool {
        let mut open = self.shared.open_operations();
        if open.len() >= MAX_TRACKED_OPERATIONS {
            return false;
        }
        open.insert(
            id,
            OpenOperation {
                target: target.to_owned(),
                gadget: gadget.map(str::to_owned),
                started: Instant::now(),
                reported: false,
                watched_only,
            },
        );
        true
    }

    pub(super) fn untrack_operation(&self, id: OpId) {
        self.shared.open_operations().remove(&id);
    }

    /// Write one Warn record for each operation that has been open for
    /// `threshold` at `now` and has not been reported yet. `now` is a
    /// parameter so that tests inject the time.
    pub fn report_stuck_operations(&self, now: Instant, threshold: Duration) {
        let stuck: Vec<(OpId, String, Option<String>, Duration, bool)> = {
            let mut open = self.shared.open_operations();
            open.iter_mut()
                .filter(|(_, op)| !op.reported && now.duration_since(op.started) >= threshold)
                .map(|(id, op)| {
                    op.reported = true;
                    (
                        *id,
                        op.target.clone(),
                        op.gadget.clone(),
                        now.duration_since(op.started),
                        op.watched_only,
                    )
                })
                .collect()
        };
        for (id, target, gadget, open_for, watched_only) in stuck {
            let subject = gadget
                .as_deref()
                .map_or(String::new(), |g| format!(" for {g}"));
            let mut record = Record::new(
                Level::Warn,
                Origin::Host,
                target.clone(),
                format!(
                    "{target}{subject} is still running after {} s",
                    open_for.as_secs()
                ),
            );
            record.gadget = gadget;
            record.op = (!watched_only).then_some(id);
            self.file_feed(FileEntry {
                origin: Origin::Host,
                gadget: record.gadget.as_deref(),
                target: &record.target,
                level: record.level,
                message: &record.message,
                fields: &[],
                duration: None,
                stack: None,
            });
            self.push(record);
        }
    }

    /// One look of the watchdog: report what is stuck at `now`.
    pub fn watchdog_tick(&self, now: Instant) {
        if self.watches() {
            self.report_stuck_operations(now, STUCK_THRESHOLD);
        }
    }

    /// Look at the open operations once a second for as long as the
    /// collector lives. Needs a tokio runtime, which is core's.
    pub fn spawn_watchdog(&self) {
        let weak: Weak<Shared> = Arc::downgrade(&self.shared);
        torchsnap_base::runtime::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            loop {
                tick.tick().await;
                let Some(shared) = weak.upgrade() else { return };
                let collector = Collector { shared };
                collector.watchdog_tick(Instant::now());
            }
        });
    }
}

// =========================================================
// Subscription
// =========================================================

/// What one read of a subscription returns.
#[derive(Debug)]
pub struct Batch {
    pub records: Vec<Arc<Record>>,
    /// Records evicted before this subscription read them.
    pub missed: u64,
}

/// Collection stopped, so the subscription has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed;

/// A position in the buffer. It owns no queue: the rings are the
/// queue, so a slow reader costs nothing but its own `missed` count.
pub struct Subscription {
    shared: Arc<Shared>,
    newest: watch::Receiver<u64>,
    epoch: u64,
    /// Per ring, how many of its records this subscription has passed.
    passed: [u64; 2],
}

impl Subscription {
    /// Wait until records after the position exist, then return up to
    /// `max` of them. The first call returns what is held, which is
    /// the history, and later calls what came after, both from the
    /// same read, so nothing falls between them and nothing comes
    /// twice.
    pub async fn next(&mut self, max: usize) -> Result<Batch, Closed> {
        loop {
            // Marking the value seen before the read makes a push that
            // lands after the read wake `changed` at once.
            self.newest.borrow_and_update();
            let batch = self.try_next(max)?;
            if !batch.records.is_empty() {
                return Ok(batch);
            }
            if self.newest.changed().await.is_err() {
                return Err(Closed);
            }
        }
    }

    /// The same read without waiting. The batch may be empty.
    pub fn try_next(&mut self, max: usize) -> Result<Batch, Closed> {
        let state = self.shared.state();
        let rings = state
            .rings
            .as_ref()
            .filter(|_| state.epoch == self.epoch)
            .ok_or(Closed)?;

        let mut missed = 0;
        let mut offsets = [0usize; 2];
        for (i, ring) in rings.both().into_iter().enumerate() {
            let first = ring.first_held();
            let start = self.passed[i].max(ring.floor);
            if start < first {
                missed += first - start;
            }
            self.passed[i] = start.max(first);
            offsets[i] = (self.passed[i] - first) as usize;
        }

        let [important, other] = rings.both();
        let mut records = Vec::with_capacity(max.min(important.slots.len() + other.slots.len()));
        while records.len() < max {
            let from_important = important.slots.get(offsets[0]);
            let from_other = other.slots.get(offsets[1]);
            let (ring_index, slot) = match (from_important, from_other) {
                (Some(a), Some(b)) if a.record.seq < b.record.seq => (0, a),
                (Some(_), Some(b)) => (1, b),
                (Some(a), None) => (0, a),
                (None, Some(b)) => (1, b),
                (None, None) => break,
            };
            records.push(Arc::clone(&slot.record));
            offsets[ring_index] += 1;
            self.passed[ring_index] += 1;
        }
        Ok(Batch { records, missed })
    }
}

#[cfg(test)]
#[path = "collector_tests.rs"]
mod tests;
