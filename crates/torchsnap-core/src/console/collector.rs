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
    Admit, FILE_BYTES_PER_WINDOW, FILE_LINES_PER_WINDOW, FILE_WINDOW, FileLimiter, LINE_OVERHEAD,
    LimitClass,
};
use super::file_text::file_text;
use super::log::Log;
use super::record::{Level, MAX_MESSAGE_BYTES, OpId, Origin, Record, Value};
use super::stack::{CaptureBudget, Stack};

// =========================================================
// Bound
//
// 10,000 records is the capacity the old console ran with. The byte
// limit is what makes that a memory bound: with the caps of a record
// one holds up to about 13 KiB, which would be 133 MB at 10,000
// records. Warn and Error get a ring of their own so that a stream of
// Debug records cannot push the errors out.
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
pub const STUCK_AFTER: Duration = Duration::from_secs(5);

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
        file_text(gadget, FILE_LABEL_BYTES),
        file_text(message, GADGET_FILE_MESSAGE_BYTES)
    ))
}

/// What the log file takes of a record: warn and error, with every
/// piece of text already through [`file_text`] (ADR 0101), so the app only
/// puts the pieces on a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecord {
    pub origin: Origin,
    /// The gadget the record is about.
    pub gadget: Option<String>,
    pub target: String,
    pub level: Level,
    pub message: String,
    /// The fields as the line shows them (see [`file_fields`]): at most 16,
    /// the value of a hidden key replaced.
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
/// gadgets. The app writes them into its log file (ADR 0091, 0101).
type FileMirror = Box<dyn Fn(&FileRecord) + Send + Sync>;

/// The longest message of a host record in the log file.
const HOST_FILE_MESSAGE_BYTES: usize = MAX_MESSAGE_BYTES;

/// The longest message of a record that a gadget writes or triggers.
const GADGET_FILE_MESSAGE_BYTES: usize = 1024;

/// The longest target or gadget id on a file line.
const FILE_LABEL_BYTES: usize = 128;

fn stderr_mirror() -> Option<Mirror> {
    cfg!(debug_assertions).then(|| {
        Box::new(|line: &str| {
            // A failed write to stderr has nowhere left to be reported.
            crate::best_effort::discard(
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
    /// The most verbose level the log file takes, as a [`Level::index`].
    /// Changed at run time by the Developer page's setting.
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

    /// Sets the most verbose level the log file takes. Warn is the default.
    pub fn set_file_level(&self, level: Level) {
        self.shared
            .file_level
            .store(level.index() as u8, Ordering::Relaxed);
    }

    /// The most verbose level the log file takes.
    pub fn file_level(&self) -> Level {
        Level::ALL[usize::from(self.shared.file_level.load(Ordering::Relaxed))]
    }

    /// Whether the log file takes a record of `level`.
    fn file_takes(&self, level: Level) -> bool {
        level >= self.file_level()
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
            gadget: Some(file_text(gadget, FILE_LABEL_BYTES)),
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
            GADGET_FILE_MESSAGE_BYTES
        } else {
            match origin {
                Origin::Host => HOST_FILE_MESSAGE_BYTES,
                Origin::Guest => GADGET_FILE_MESSAGE_BYTES,
            }
        };
        let message = file_text(message, message_cap);
        let fields = file_fields(origin, fields);
        let duration = duration.map(file_duration);
        if let (Some(class), Some(gadget)) = (class, gadget) {
            let bytes = LINE_OVERHEAD
                + message.len()
                + fields
                    .iter()
                    .map(|(key, value)| key.len() + value.len() + 2)
                    .sum::<usize>()
                + duration
                    .as_ref()
                    .map_or(0, |text| " duration=".len() + text.len());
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
                        file_text(gadget, FILE_LABEL_BYTES),
                        FILE_BYTES_PER_WINDOW / 1024,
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
                        file_text(gadget, FILE_LABEL_BYTES)
                    ),
                ),
            }
        }
        mirror(&FileRecord {
            origin,
            gadget: gadget.map(|id| file_text(id, FILE_LABEL_BYTES)),
            target: file_text(target, FILE_LABEL_BYTES),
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

    fn push_locked(&self, state: &mut State, mut record: Record) {
        let bytes = record.payload_bytes();
        let State {
            rings, next_seq, ..
        } = state;
        let Some(rings) = rings else { return };
        *next_seq += 1;
        record.seq = *next_seq;
        let seq = record.seq;
        rings.ring_mut(record.level).push(Arc::new(record), bytes);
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
            self.report_stuck_operations(now, STUCK_AFTER);
        }
    }

    /// Look at the open operations once a second for as long as the
    /// collector lives. Needs a tokio runtime, which is core's.
    pub fn spawn_watchdog(&self) {
        let weak: Weak<Shared> = Arc::downgrade(&self.shared);
        crate::runtime::spawn(async move {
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
mod tests {
    use super::*;
    use crate::console::record::MAX_MESSAGE_BYTES;

    fn record(level: Level, message: impl Into<String>) -> Record {
        Record::new(level, Origin::Host, "test", message)
    }

    fn on() -> Collector {
        Collector::new(true)
    }

    // ---- guest records on stderr ---------------------------------

    fn mirrored(enabled: bool) -> (Collector, Arc<Mutex<Vec<String>>>) {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&lines);
        let mirror: Mirror = Box::new(move |line| {
            sink.lock()
                .expect("a test sink is never poisoned")
                .push(line.to_owned());
        });
        (
            Collector::build(enabled, Limits::default(), Some(mirror)),
            lines,
        )
    }

    fn lines(sink: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        sink.lock().expect("a test sink is never poisoned").clone()
    }

    #[test]
    fn a_guest_record_is_mirrored_with_level_gadget_and_message() {
        let (collector, sink) = mirrored(false);
        collector.record_guest(
            "hello-world",
            None,
            Level::Warn,
            "icon dropped".into(),
            vec![],
            None,
        );
        assert_eq!(
            lines(&sink),
            ["torchsnap WARN gadget:hello-world: icon dropped"]
        );
    }

    #[test]
    fn guest_records_below_info_are_not_mirrored() {
        let (collector, sink) = mirrored(false);
        for level in [Level::Trace, Level::Debug] {
            collector.record_guest("g", None, level, "quiet".into(), vec![], None);
        }
        for level in [Level::Info, Level::Warn, Level::Error] {
            collector.record_guest("g", None, level, "loud".into(), vec![], None);
        }
        assert_eq!(lines(&sink).len(), 3);
    }

    #[test]
    fn mirroring_with_the_console_off_collects_nothing() {
        let (collector, sink) = mirrored(false);
        for i in 0..100 {
            collector.record_guest("g", None, Level::Error, format!("guest {i}"), vec![], None);
        }
        assert_eq!(lines(&sink).len(), 100);
        assert_eq!(collector.len(), 0);
        assert!(!collector.holds_buffer());
    }

    #[test]
    fn a_collecting_console_mirrors_and_collects_each_guest_record_once() {
        let (collector, sink) = mirrored(true);
        collector.record_guest("g", None, Level::Info, "both".into(), vec![], None);
        assert_eq!(lines(&sink).len(), 1);
        let held = collector.records();
        assert_eq!(held.iter().filter(|r| r.message == "both").count(), 1);
    }

    #[test]
    fn a_collector_without_a_mirror_writes_no_line() {
        let collector = Collector::build(false, Limits::default(), None);
        collector.record_guest("g", None, Level::Error, "x".into(), vec![], None);
        assert_eq!(collector.len(), 0);
    }

    // ---- guest records in the log file ---------------------------

    type Seen = Arc<Mutex<Vec<(String, Level, String)>>>;

    fn file_mirrored(enabled: bool) -> (Collector, Seen) {
        let seen: Seen = Arc::default();
        let sink = Arc::clone(&seen);
        let collector = Collector::build(enabled, Limits::default(), None);
        assert!(collector.set_file_mirror(move |record| {
            sink.lock().expect("a test sink is never poisoned").push((
                record.gadget.clone().unwrap_or_default(),
                record.level,
                record.message.clone(),
            ));
        }));
        (collector, seen)
    }

    #[test]
    fn guest_warn_and_error_records_reach_the_file_mirror_with_the_console_off() {
        let (collector, seen) = file_mirrored(false);

        collector.record_guest("hello", None, Level::Warn, "slow".into(), vec![], None);
        collector.record_guest("hello", None, Level::Error, "broke".into(), vec![], None);

        assert_eq!(
            *seen.lock().expect("never poisoned"),
            [
                ("hello".to_owned(), Level::Warn, "slow".to_owned()),
                ("hello".to_owned(), Level::Error, "broke".to_owned()),
            ]
        );
        assert_eq!(collector.len(), 0, "the mirror collects nothing");
        assert!(!collector.holds_buffer());
    }

    #[test]
    fn guest_info_and_below_stay_out_of_the_file_mirror() {
        let (collector, seen) = file_mirrored(true);

        for level in [Level::Trace, Level::Debug, Level::Info] {
            collector.record_guest("g", None, level, "quiet".into(), vec![], None);
        }

        assert!(seen.lock().expect("never poisoned").is_empty());
    }

    #[test]
    fn a_collecting_console_feeds_the_file_mirror_and_the_buffer_once_each() {
        let (collector, seen) = file_mirrored(true);

        collector.record_guest("g", None, Level::Error, "both".into(), vec![], None);

        assert_eq!(seen.lock().expect("never poisoned").len(), 1);
        let held = collector.records();
        assert_eq!(held.iter().filter(|r| r.message == "both").count(), 1);
    }

    #[test]
    fn only_the_first_file_mirror_counts() {
        let collector = Collector::build(false, Limits::default(), None);
        assert!(collector.set_file_mirror(|_| {}));
        assert!(
            !collector.set_file_mirror(|_| {}),
            "only the first mirror counts"
        );
    }

    // ---- host records in the log file ---------------------------

    type SeenRecords = Arc<Mutex<Vec<FileRecord>>>;

    fn host_mirrored(enabled: bool) -> (Collector, SeenRecords) {
        let seen: SeenRecords = Arc::default();
        let sink = Arc::clone(&seen);
        let collector = Collector::build(enabled, Limits::default(), None);
        assert!(collector.set_file_mirror(move |record| {
            sink.lock()
                .expect("a test sink is never poisoned")
                .push(record.clone());
        }));
        (collector, seen)
    }

    fn taken(seen: &SeenRecords) -> Vec<FileRecord> {
        seen.lock().expect("a test sink is never poisoned").clone()
    }

    #[test]
    fn a_host_warn_about_a_gadget_reaches_the_file_mirror_with_the_console_off() {
        let (collector, seen) = host_mirrored(false);
        let log = collector.log().for_gadget("zerotier");

        log.write(Level::Warn, "gadget.enable", "API mismatch", vec![], None);

        assert_eq!(
            taken(&seen),
            [FileRecord {
                origin: Origin::Host,
                gadget: Some("zerotier".to_owned()),
                target: "gadget.enable".to_owned(),
                level: Level::Warn,
                message: "API mismatch".to_owned(),
                fields: Vec::new(),
                duration: None,
                stack: None,
            }]
        );
        assert!(!collector.holds_buffer());
    }

    #[test]
    fn host_info_and_below_stay_out_of_the_file_mirror_and_are_not_formatted() {
        let (collector, seen) = host_mirrored(false);
        let log = collector.log();
        let formatted = std::cell::Cell::new(0);
        struct Counts<'a>(&'a std::cell::Cell<u32>);
        impl std::fmt::Display for Counts<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.set(self.0.get() + 1);
                f.write_str("x")
            }
        }

        crate::record!(log, Info, "t"; "{}", Counts(&formatted));
        crate::record!(log, Debug, "t"; "{}", Counts(&formatted));
        log.write(Level::Info, "t", "direct", vec![], None);
        crate::record!(log, Warn, "t"; "{}", Counts(&formatted));

        assert_eq!(formatted.get(), 1, "only the warn was formatted");
        assert_eq!(taken(&seen).len(), 1);
    }

    #[test]
    fn a_warn_with_the_console_on_reaches_the_ring_and_the_file_mirror_once_each() {
        let (collector, seen) = host_mirrored(true);

        collector
            .log()
            .write(Level::Warn, "t", "both", vec![], None);

        assert_eq!(taken(&seen).len(), 1);
        let held = collector.records();
        assert_eq!(held.iter().filter(|r| r.message == "both").count(), 1);
    }

    #[test]
    fn nothing_is_wanted_of_the_host_without_a_mirror_while_the_console_is_off() {
        let collector = Collector::build(false, Limits::default(), None);
        assert!(!collector.wants(Level::Error));
        let (collector, _) = host_mirrored(false);
        assert_eq!(
            Level::ALL.map(|level| collector.wants(level)),
            [false, false, false, true, true]
        );
    }

    #[test]
    fn a_host_record_hands_over_its_fields_with_query_command_and_argv_hidden() {
        let (collector, seen) = host_mirrored(false);
        let backtrace = "frame\n".repeat(400);

        collector.log().for_gadget("g").write(
            Level::Error,
            "gadget.execute",
            "g failed",
            vec![
                ("command".to_owned(), Value::Text("secret-command".into())),
                ("trap".to_owned(), Value::Text(backtrace)),
                ("argv".to_owned(), Value::Text("[\"secret-arg\"]".into())),
                ("count".to_owned(), Value::Int(3)),
            ],
            None,
        );

        let records = taken(&seen);
        let fields = &records[0].fields;
        assert_eq!(fields.len(), 4, "{fields:?}");
        assert_eq!(fields[0], ("command".to_owned(), "<hidden>".to_owned()));
        assert_eq!(fields[1].0, "trap");
        let trap = &fields[1].1;
        assert!(
            trap.len() > 2048 && trap.len() <= 4096 + 2,
            "{}",
            trap.len()
        );
        assert!(!trap.contains('\n'), "one line");
        assert_eq!(fields[2], ("argv".to_owned(), "<hidden>".to_owned()));
        assert_eq!(fields[3], ("count".to_owned(), "3".to_owned()));
        let all = format!("{records:?}");
        assert!(
            !all.contains("secret-command") && !all.contains("secret-arg"),
            "{all}"
        );
    }

    #[test]
    fn the_duration_of_a_host_record_reaches_the_file() {
        let (collector, seen) = host_mirrored(false);

        collector.log().write(
            Level::Warn,
            "t",
            "slow",
            vec![],
            Some(Duration::from_micros(12_400)),
        );

        assert_eq!(taken(&seen)[0].duration.as_deref(), Some("12.4ms"));
    }

    #[test]
    fn a_guest_record_carries_its_fields_and_duration_to_the_file() {
        let (collector, seen) = host_mirrored(false);

        collector.record_guest(
            "g",
            None,
            Level::Warn,
            "x".into(),
            vec![
                ("trap".to_owned(), Value::Text("t".repeat(10_000))),
                ("query".to_owned(), Value::Text("secret-query".into())),
                ("domain".to_owned(), Value::Text("example.org".into())),
            ],
            Some(Duration::from_millis(3)),
        );

        let record = &taken(&seen)[0];
        assert_eq!(record.fields.len(), 3, "{:?}", record.fields);
        assert!(
            record.fields[0].1.len() <= 512 + 2,
            "a gadget's trap gets the gadget cap, not the host's: {}",
            record.fields[0].1.len()
        );
        assert_eq!(
            record.fields[1],
            ("query".to_owned(), "<hidden>".to_owned())
        );
        assert_eq!(
            record.fields[2],
            ("domain".to_owned(), "example.org".to_owned())
        );
        assert_eq!(record.duration.as_deref(), Some("3.0ms"));
    }

    #[test]
    fn a_gadget_that_names_a_key_with_a_line_break_cannot_forge_a_line() {
        let (collector, seen) = host_mirrored(false);

        collector.record_guest(
            "g",
            None,
            Level::Warn,
            "x".into(),
            vec![("a\nERROR forged".to_owned(), Value::Text("v".into()))],
            None,
        );

        assert_eq!(taken(&seen)[0].fields[0].0, "a_ERROR_forged");
    }

    #[test]
    fn a_record_with_more_than_sixteen_fields_writes_sixteen_to_the_file() {
        let (collector, seen) = host_mirrored(false);
        let fields: Vec<_> = (0..40).map(|n| (format!("k{n}"), Value::Int(n))).collect();

        collector
            .log()
            .write(Level::Warn, "t", "many", fields.clone(), None);
        collector.record_guest("g", None, Level::Warn, "many".into(), fields, None);

        let records = taken(&seen);
        assert_eq!(records[0].fields.len(), 16);
        assert_eq!(records[1].fields.len(), 16);
    }

    #[test]
    fn the_limiter_counts_the_fields_of_a_gadget_line() {
        let (collector, seen) = host_mirrored(false);
        let fields: Vec<_> = (0..16)
            .map(|n| (format!("k{n}"), Value::Text("v".repeat(500))))
            .collect();

        for _ in 0..FILE_LINES_PER_WINDOW {
            collector.record_guest("g", None, Level::Warn, "m".into(), fields.clone(), None);
        }

        let written = taken(&seen)
            .iter()
            .filter(|record| record.origin == Origin::Guest)
            .count();
        // A line carries about 8 KiB of fields, so the byte budget ends
        // the window long before the line budget.
        assert!(
            written <= FILE_BYTES_PER_WINDOW / (16 * 500) + 1,
            "{written} lines of 8 KB against {FILE_BYTES_PER_WINDOW} bytes"
        );
    }

    #[test]
    fn a_record_with_the_console_on_keeps_every_field_in_the_ring_and_hides_the_query_in_the_file()
    {
        let (collector, seen) = host_mirrored(true);

        collector.log().write(
            Level::Error,
            "gadget.search",
            "failed",
            vec![
                ("query".to_owned(), Value::Text("secret-query".into())),
                ("trap".to_owned(), Value::Text("backtrace".into())),
            ],
            None,
        );

        assert_eq!(
            taken(&seen)[0].fields,
            [
                ("query".to_owned(), "<hidden>".to_owned()),
                ("trap".to_owned(), "backtrace".to_owned())
            ]
        );
        let record = collector.records().pop().expect("the ring holds it");
        assert_eq!(record.fields[0].1, Value::Text("secret-query".into()));
        assert_eq!(record.fields.len(), 2);
    }

    #[test]
    fn the_file_copy_of_a_message_is_one_line_without_urls_secrets_and_within_the_caps() {
        let (collector, seen) = host_mirrored(false);
        let log = collector.log().for_gadget("g");

        log.write(
            Level::Warn,
            "gadget.cap.http",
            "fetch failed for url (https://h.invalid/?key=SECRET)\nERROR forged",
            vec![],
            None,
        );
        collector.record_guest(
            "g",
            None,
            Level::Warn,
            "x".repeat(10 * 1024 * 1024),
            vec![],
            None,
        );
        log.write(Level::Error, "t", "y".repeat(100_000), vec![], None);

        let records = taken(&seen);
        assert_eq!(
            records[0].message,
            "fetch failed for url (https://h.invalid/)\\nERROR forged"
        );
        assert!(
            records[1].message.len() <= 1024,
            "{}",
            records[1].message.len()
        );
        assert!(
            records[2].message.len() <= 4096,
            "{}",
            records[2].message.len()
        );
        assert!(records[2].message.contains("bytes left out"));
    }

    #[test]
    fn a_capability_record_is_cut_to_the_gadget_cap_while_other_host_records_keep_the_host_cap() {
        let (collector, seen) = host_mirrored(false);
        let log = collector.log().for_gadget("g");

        log.write(
            Level::Warn,
            "gadget.cap.http",
            "c".repeat(5000),
            vec![],
            None,
        );
        log.write(
            Level::Error,
            "gadget.execute",
            "e".repeat(5000),
            vec![],
            None,
        );

        let records = taken(&seen);
        assert!(
            records[0].message.len() <= 1024,
            "a capability line must fit the byte budget it is counted at, got {}",
            records[0].message.len()
        );
        assert!(
            records[1].message.len() > 1024 && records[1].message.len() <= 4096,
            "{}",
            records[1].message.len()
        );
    }

    #[test]
    fn the_byte_budget_counts_the_message_as_written_after_escaping() {
        let (collector, seen) = host_mirrored(false);

        // 300 raw bytes escape to well over the 1 KiB cap, so each line is
        // written at the cap and the budget holds as many of them as one
        // line and its fixed cost take.
        let fits = FILE_BYTES_PER_WINDOW / (1024 + LINE_OVERHEAD);
        for _ in 0..FILE_LINES_PER_WINDOW.min(fits as u32 + 20) {
            collector.record_guest("g", None, Level::Warn, "\u{1}".repeat(300), vec![], None);
        }

        let written = taken(&seen)
            .iter()
            .filter(|record| record.message.starts_with("\\u{1}"))
            .count();
        assert!(
            written <= fits + 1,
            "{written} lines of 1 KiB against a budget for {fits}"
        );
    }

    #[test]
    fn the_stderr_mirror_line_of_a_guest_record_is_escaped_and_capped() {
        let (collector, sink) = mirrored(false);

        collector.record_guest(
            "g",
            None,
            Level::Warn,
            format!("a\u{1b}[31m{}", "x".repeat(10_000)),
            vec![],
            None,
        );

        let line = &lines(&sink)[0];
        assert!(line.len() < 1200, "{}", line.len());
        assert!(!line.contains('\u{1b}'));
    }

    #[test]
    fn the_mirror_may_ask_the_collector_without_deadlocking() {
        let collector = Collector::build(false, Limits::default(), None);
        let inner = collector.clone();
        let seen = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&seen);
        assert!(collector.set_file_mirror(move |_| {
            inner.set_enabled(true);
            assert!(inner.is_enabled());
            counted.fetch_add(1, Ordering::Relaxed);
        }));

        collector.log().write(Level::Warn, "t", "x", vec![], None);

        assert_eq!(seen.load(Ordering::Relaxed), 1);
        assert_eq!(collector.records().len(), 2, "the note and the record");
    }

    #[test]
    fn a_log_crate_warn_never_reaches_the_file_mirror() {
        let (collector, seen) = host_mirrored(true);

        collector.record_log(
            &log::Record::builder()
                .level(log::Level::Warn)
                .target("torchsnap_app")
                .args(format_args!("from the log crate"))
                .build(),
        );

        assert!(taken(&seen).is_empty(), "the app's logger writes it");
        assert_eq!(collector.len(), 2);
    }

    #[test]
    fn a_gadget_flood_is_cut_to_its_budget_and_the_host_records_about_it_still_pass() {
        let (collector, seen) = host_mirrored(false);

        for n in 0..FILE_LINES_PER_WINDOW + 10 {
            collector.record_guest("g", None, Level::Warn, format!("line {n}"), vec![], None);
        }
        let log = collector.log().for_gadget("g");
        log.write(Level::Error, "gadget.execute", "g trapped", vec![], None);
        log.write(Level::Warn, "gadget.enable", "API mismatch", vec![], None);

        let records = taken(&seen);
        let guest: Vec<_> = records
            .iter()
            .filter(|r| r.origin == Origin::Guest)
            .collect();
        assert_eq!(guest.len(), FILE_LINES_PER_WINDOW as usize);
        let notes: Vec<_> = records.iter().filter(|r| r.target == "log.limit").collect();
        assert_eq!(notes.len(), 1, "one note at the first dropped line");
        assert!(
            notes[0].message.contains("further lines are dropped"),
            "{notes:?}"
        );
        assert!(records.iter().any(|r| r.message == "g trapped"));
        assert!(records.iter().any(|r| r.message == "API mismatch"));
    }

    #[test]
    fn what_a_gadget_triggers_at_will_counts_as_its_own_class() {
        let (collector, seen) = host_mirrored(false);
        let log = collector.log().for_gadget("g");

        for n in 0..FILE_LINES_PER_WINDOW + 10 {
            log.write(
                Level::Warn,
                "gadget.cap.http",
                format!("fetch {n} failed"),
                vec![],
                None,
            );
        }
        collector.record_guest("g", None, Level::Warn, "own".into(), vec![], None);

        let records = taken(&seen);
        let capability = records
            .iter()
            .filter(|r| r.target == "gadget.cap.http")
            .count();
        assert_eq!(capability, FILE_LINES_PER_WINDOW as usize);
        assert!(
            records.iter().any(|r| r.message == "own"),
            "the guest class has its own budget"
        );
    }

    #[test]
    fn a_host_record_without_a_gadget_is_never_limited() {
        let (collector, seen) = host_mirrored(false);

        for n in 0..100 {
            collector
                .log()
                .write(Level::Warn, "settings.read", format!("n {n}"), vec![], None);
        }

        assert_eq!(taken(&seen).len(), 100);
    }

    #[test]
    fn a_poisoned_limiter_lock_does_not_silence_the_file() {
        let (collector, seen) = host_mirrored(false);
        let poisoner = collector.clone();
        let panicked = std::thread::spawn(move || {
            let _held = poisoner
                .shared
                .file_limiter
                .lock()
                .expect("not poisoned yet");
            panic!("a panic while the limiter is held");
        })
        .join();
        assert!(panicked.is_err());

        collector.record_guest("g", None, Level::Warn, "after".into(), vec![], None);

        assert_eq!(taken(&seen).len(), 1);
    }

    #[test]
    fn a_stuck_operation_warn_reaches_the_file_too() {
        let (collector, seen) = host_mirrored(true);
        collector.track_operation(5, "gadget.execute", Some("g"));
        let later = Instant::now() + Duration::from_secs(10);

        collector.report_stuck_operations(later, Duration::from_secs(5));

        let records = taken(&seen);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].target, "gadget.execute");
        assert_eq!(records[0].gadget.as_deref(), Some("g"));
        assert!(
            records[0].message.contains("is still running after"),
            "{records:?}"
        );
    }

    // ---- which guest records a gadget is asked for ---------------

    /// The answer for trace, debug, info, warn and error, in that order.
    fn wanted(collector: &Collector) -> [bool; 5] {
        Level::ALL.map(|level| collector.wants_guest_record(level))
    }

    #[test]
    fn nothing_is_wanted_while_the_console_is_off_and_nothing_mirrors() {
        let collector = Collector::build(false, Limits::default(), None);
        assert_eq!(wanted(&collector), [false; 5]);
    }

    #[test]
    fn every_level_is_wanted_while_the_console_collects() {
        let collector = Collector::build(true, Limits::default(), None);
        assert_eq!(wanted(&collector), [true; 5]);
    }

    #[test]
    fn the_stderr_mirror_wants_info_and_above_with_the_console_off() {
        let (collector, _) = mirrored(false);
        assert_eq!(wanted(&collector), [false, false, true, true, true]);
    }

    #[test]
    fn the_file_mirror_wants_warn_and_above_with_the_console_off() {
        let (collector, _) = file_mirrored(false);
        assert_eq!(wanted(&collector), [false, false, false, true, true]);
    }

    #[test]
    fn both_mirrors_want_what_the_looser_one_wants() {
        let (collector, _) = mirrored(false);
        assert!(collector.set_file_mirror(|_| {}));
        assert_eq!(wanted(&collector), [false, false, true, true, true]);
    }

    #[test]
    fn a_collecting_console_wants_every_level_whatever_the_mirrors_say() {
        let (collector, _) = file_mirrored(true);
        assert_eq!(wanted(&collector), [true; 5]);
    }

    #[test]
    fn switching_the_console_changes_the_answer_at_once() {
        let (collector, _) = file_mirrored(false);
        assert!(!collector.wants_guest_record(Level::Debug));
        collector.set_enabled(true);
        assert!(collector.wants_guest_record(Level::Debug));
        collector.set_enabled(false);
        assert!(!collector.wants_guest_record(Level::Debug));
    }

    // ---- off: D22 -----------------------------------------------

    #[test]
    fn a_collector_that_is_off_holds_nothing_after_a_burst_of_every_entry() {
        let collector = Collector::new(false);
        for i in 0..5_000 {
            collector.push(record(Level::Error, format!("push {i}")));
            collector.record_guest("g", None, Level::Info, format!("guest {i}"), vec![], None);
            collector
                .log()
                .write(Level::Info, "t", format!("log {i}"), vec![], None);
        }
        assert_eq!(collector.len(), 0);
        assert!(!collector.holds_buffer(), "no ring is allocated while off");
        assert!(collector.subscribe().is_none());
    }

    #[test]
    fn turning_on_allocates_the_buffer_and_says_so_in_one_record() {
        let collector = Collector::new(false);
        collector.set_enabled(true);
        assert!(collector.holds_buffer());
        let held = collector.records();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].target, "console.enabled");
        assert_eq!(held[0].message, "Collecting records from now on");
    }

    #[test]
    fn a_collector_built_on_holds_the_note_from_the_first_instant() {
        assert_eq!(on().records()[0].target, "console.enabled");
    }

    #[test]
    fn turning_off_frees_the_buffer_and_ends_open_subscriptions() {
        let collector = on();
        collector.push(record(Level::Info, "held"));
        let mut subscription = collector.subscribe().expect("on");
        collector.set_enabled(false);
        assert!(!collector.holds_buffer());
        assert_eq!(collector.held_bytes(), 0);
        assert_eq!(subscription.try_next(10).unwrap_err(), Closed);
        collector.set_enabled(true);
        assert_eq!(
            subscription.try_next(10).unwrap_err(),
            Closed,
            "a subscription of the run before stays ended"
        );
    }

    #[test]
    fn seq_keeps_counting_across_off_and_on() {
        let collector = on();
        let before = collector.records().last().expect("note").seq;
        collector.set_enabled(false);
        collector.set_enabled(true);
        let after = collector.records().last().expect("note").seq;
        assert!(after > before, "{after} follows {before}");
    }

    #[tokio::test]
    async fn turning_off_wakes_a_waiting_subscription_with_closed() {
        let collector = on();
        let mut subscription = collector.subscribe().expect("on");
        subscription.next(10).await.expect("the note");
        let waiter = tokio::spawn(async move { subscription.next(10).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        collector.set_enabled(false);
        let result = tokio::time::timeout(Duration::from_secs(5), waiter)
            .await
            .expect("woken")
            .expect("joined");
        assert_eq!(result.unwrap_err(), Closed);
    }

    // ---- the bound ----------------------------------------------

    #[test]
    fn debug_floods_keep_the_newest_8000_and_never_evict_errors() {
        let collector = on();
        for i in 0..10 {
            collector.push(record(Level::Error, format!("error {i}")));
        }
        for i in 0..20_000 {
            collector.push(record(Level::Debug, format!("debug {i}")));
        }
        let held = collector.records();
        let errors = held.iter().filter(|r| r.level == Level::Error).count();
        let debugs: Vec<_> = held.iter().filter(|r| r.level == Level::Debug).collect();
        assert_eq!(errors, 10);
        assert_eq!(debugs.len(), 8_000);
        assert_eq!(debugs[0].message, "debug 12000");
        assert_eq!(debugs[7_999].message, "debug 19999");
    }

    #[test]
    fn records_of_maximum_size_keep_the_payload_at_or_under_16_mib() {
        let collector = on();
        let mut fields: Vec<(String, Value)> = Vec::new();
        for i in 0..16 {
            fields.push((format!("k{i}"), Value::Text("v".repeat(1000))));
        }
        for level in [Level::Info, Level::Error] {
            for i in 0..12_000 {
                let mut r = record(level, "m".repeat(10_000));
                r.fields = fields.clone();
                r.target = format!("target-{i}");
                collector.push(r);
            }
        }
        assert!(
            collector.held_bytes() <= 16 * 1024 * 1024,
            "{}",
            collector.held_bytes()
        );
        assert!(
            collector.len() < 20_000,
            "the byte limit evicted before the count did"
        );
    }

    #[test]
    fn a_message_of_one_mebibyte_is_stored_cut_with_head_and_tail() {
        let collector = on();
        collector.push(record(
            Level::Info,
            format!("first{}last", "x".repeat(1 << 20)),
        ));
        let held = collector.records();
        let message = &held.last().expect("record").message;
        assert!(message.len() <= MAX_MESSAGE_BYTES);
        assert!(message.starts_with("first") && message.ends_with("last"));
    }

    // ---- reading ------------------------------------------------

    #[tokio::test]
    async fn the_first_read_is_the_history_and_later_reads_are_what_came_after() {
        let collector = on();
        collector.push(record(Level::Info, "one"));
        let mut subscription = collector.subscribe().expect("on");
        let first = subscription.next(100).await.expect("history");
        let messages: Vec<_> = first.records.iter().map(|r| r.message.as_str()).collect();
        assert_eq!(messages, ["Collecting records from now on", "one"]);
        collector.push(record(Level::Warn, "two"));
        let second = subscription.next(100).await.expect("live");
        assert_eq!(second.records.len(), 1);
        assert_eq!(second.records[0].message, "two");
        assert_eq!(second.missed, 0);
    }

    #[tokio::test]
    async fn the_two_rings_come_back_merged_by_seq() {
        let collector = on();
        collector.push(record(Level::Info, "a"));
        collector.push(record(Level::Error, "b"));
        collector.push(record(Level::Debug, "c"));
        collector.push(record(Level::Warn, "d"));
        let mut subscription = collector.subscribe().expect("on");
        let batch = subscription.next(100).await.expect("history");
        let seqs: Vec<_> = batch.records.iter().map(|r| r.seq).collect();
        assert!(seqs.windows(2).all(|w| w[0] + 1 == w[1]), "{seqs:?}");
    }

    #[test]
    fn max_limits_a_read_and_the_rest_comes_next() {
        let collector = on();
        for i in 0..10 {
            collector.push(record(Level::Info, format!("{i}")));
        }
        let mut subscription = collector.subscribe().expect("on");
        let first = subscription.try_next(4).expect("open");
        let second = subscription.try_next(100).expect("open");
        assert_eq!(first.records.len(), 4);
        assert_eq!(second.records.len(), 7);
        assert_eq!(second.records[0].seq, first.records[3].seq + 1);
    }

    #[tokio::test]
    async fn a_waiting_read_returns_when_a_record_arrives() {
        let collector = on();
        let mut subscription = collector.subscribe().expect("on");
        subscription.next(10).await.expect("the note");
        let writer = collector.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            writer.push(record(Level::Info, "late"));
        });
        let batch = tokio::time::timeout(Duration::from_secs(5), subscription.next(10))
            .await
            .expect("woken")
            .expect("open");
        assert_eq!(batch.records[0].message, "late");
        handle.await.expect("writer joined");
    }

    #[test]
    fn a_reader_15000_debug_records_behind_misses_7000() {
        let collector = on();
        let mut subscription = collector.subscribe().expect("on");
        subscription.try_next(10).expect("the note");
        for i in 0..15_000 {
            collector.push(record(Level::Debug, format!("{i}")));
        }
        let batch = subscription.try_next(100_000).expect("open");
        assert_eq!(batch.missed, 7_000);
        assert_eq!(batch.records.len(), 8_000);
        assert_eq!(subscription.try_next(10).expect("open").missed, 0);
    }

    #[test]
    fn a_subscription_that_starts_late_does_not_count_what_was_gone_before() {
        let collector = on();
        for i in 0..9_000 {
            collector.push(record(Level::Debug, format!("{i}")));
        }
        let mut subscription = collector.subscribe().expect("on");
        assert_eq!(subscription.try_next(100_000).expect("open").missed, 0);
    }

    #[test]
    fn a_subscription_started_mid_stream_reads_every_record_of_a_running_writer_once() {
        const TOTAL: usize = 50_000;
        let collector = Collector::with_limits(
            true,
            Limits {
                important: RingLimits {
                    max_records: 10,
                    max_bytes: 1 << 20,
                },
                other: RingLimits {
                    max_records: 2 * TOTAL,
                    max_bytes: 1 << 30,
                },
            },
        );
        let writer = collector.clone();
        let started = Arc::new(AtomicBool::new(false));
        let writer_started = Arc::clone(&started);
        let handle = std::thread::spawn(move || {
            for i in 0..TOTAL {
                writer.push(record(Level::Info, format!("{i}")));
                if i == 1_000 {
                    writer_started.store(true, Ordering::Release);
                }
            }
        });
        while !started.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        let mut subscription = collector.subscribe().expect("on");
        let mut seen: Vec<u64> = Vec::new();
        let mut missed = 0;
        loop {
            let batch = subscription.try_next(777).expect("open");
            missed += batch.missed;
            seen.extend(batch.records.iter().map(|r| r.seq));
            let done = seen.last().is_some_and(|seq| *seq as usize == TOTAL + 1);
            if done {
                break;
            }
            if batch.records.is_empty() {
                std::thread::yield_now();
            }
        }
        handle.join().expect("writer joined");
        assert_eq!(missed, 0);
        assert!(
            seen.windows(2).all(|w| w[1] == w[0] + 1),
            "consecutive with no repeat and no gap"
        );
    }

    #[test]
    fn dropping_a_subscription_brings_the_count_back_to_zero() {
        let collector = on();
        assert_eq!(collector.subscriber_count(), 0);
        let one = collector.subscribe().expect("on");
        let two = collector.subscribe().expect("on");
        assert_eq!(collector.subscriber_count(), 2);
        drop(one);
        drop(two);
        assert_eq!(collector.subscriber_count(), 0);
    }

    #[test]
    fn clear_during_a_subscription_hides_what_came_before_without_a_miss() {
        let collector = on();
        let mut subscription = collector.subscribe().expect("on");
        for i in 0..100 {
            collector.push(record(Level::Info, format!("old {i}")));
            collector.push(record(Level::Error, format!("old error {i}")));
        }
        collector.clear();
        collector.push(record(Level::Info, "new"));
        let batch = subscription.try_next(1_000).expect("open");
        assert_eq!(batch.missed, 0);
        let messages: Vec<_> = batch.records.iter().map(|r| r.message.as_str()).collect();
        assert_eq!(messages, ["new"]);
        assert_eq!(collector.len(), 1);
    }

    // ---- locks and operations -----------------------------------

    #[test]
    fn a_record_written_while_the_lock_is_poisoned_is_stored_and_nothing_panics() {
        let collector = on();
        let poisoner = collector.clone();
        let result = std::thread::spawn(move || {
            let _guard = poisoner.shared.state.lock().expect("fresh lock");
            panic!("poison the state lock");
        })
        .join();
        assert!(result.is_err());
        assert!(collector.shared.state.is_poisoned());
        collector.push(record(Level::Error, "from the panic hook"));
        assert!(
            collector
                .records()
                .iter()
                .any(|r| r.message == "from the panic hook")
        );
    }

    #[test]
    fn guest_records_carry_gadget_origin_and_operation() {
        let collector = on();
        collector.record_guest(
            "hello-world",
            Some(17),
            Level::Info,
            "Enabled".into(),
            vec![("count".into(), Value::Int(3))],
            Some(Duration::from_millis(2)),
        );
        let held = collector.records();
        let record = held.last().expect("record");
        assert_eq!(record.origin, Origin::Guest);
        assert_eq!(record.gadget.as_deref(), Some("hello-world"));
        assert_eq!(record.op, Some(17));
        assert_eq!(record.target, "gadget.log");
        assert_eq!(record.duration, Some(Duration::from_millis(2)));
    }

    #[test]
    fn an_operation_open_for_five_seconds_is_reported_once_with_its_op() {
        let collector = on();
        collector.track_operation(9, "gadget.task", Some("hello-world"));
        let start = Instant::now();
        collector.report_stuck_operations(start + Duration::from_secs(4), STUCK_AFTER);
        assert!(collector.records().iter().all(|r| r.level != Level::Warn));
        collector.report_stuck_operations(start + Duration::from_secs(6), STUCK_AFTER);
        collector.report_stuck_operations(start + Duration::from_secs(9), STUCK_AFTER);
        let warns: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|r| r.level == Level::Warn)
            .collect();
        assert_eq!(warns.len(), 1);
        assert_eq!(warns[0].op, Some(9));
        assert_eq!(warns[0].gadget.as_deref(), Some("hello-world"));
        assert!(
            warns[0]
                .message
                .contains("gadget.task for hello-world is still running after")
        );
    }

    #[test]
    fn an_operation_that_ended_is_not_reported() {
        let collector = on();
        collector.track_operation(3, "gadget.task", None);
        collector.untrack_operation(3);
        collector.report_stuck_operations(Instant::now() + Duration::from_secs(60), STUCK_AFTER);
        assert!(collector.records().iter().all(|r| r.level != Level::Warn));
    }

    #[test]
    fn at_most_256_operations_are_tracked() {
        let collector = on();
        for id in 0..300 {
            collector.track_operation(id, "gadget.task", None);
        }
        assert_eq!(collector.open_operation_count(), 256);
    }

    // ---- operations watched for the log file ---------------------

    /// A collector with a file mirror whose lines it returns, and
    /// whose console starts as `enabled` says.
    fn watched(enabled: bool) -> (Collector, SeenRecords) {
        host_mirrored(enabled)
    }

    /// A time at which an operation started just now counts as stuck.
    fn when_stuck() -> Instant {
        Instant::now() + STUCK_AFTER + Duration::from_secs(1)
    }

    fn still_running(seen: &SeenRecords) -> Vec<FileRecord> {
        taken(seen)
            .into_iter()
            .filter(|r| r.message.contains("is still running after"))
            .collect()
    }

    #[test]
    fn a_hung_operation_with_the_console_off_and_a_file_mirror_writes_one_still_running_line() {
        let (collector, seen) = watched(false);
        let op = collector.log().for_gadget("g").op("gadget.search");

        let now = when_stuck();
        collector.watchdog_tick(now);
        collector.watchdog_tick(now);

        let lines = still_running(&seen);
        assert_eq!(lines.len(), 1, "{:?}", taken(&seen));
        assert_eq!(lines[0].target, "gadget.search");
        assert_eq!(lines[0].gadget.as_deref(), Some("g"));
        drop(op);
    }

    #[test]
    fn with_no_mirror_and_the_console_off_nothing_is_tracked() {
        let collector = Collector::build(false, Limits::default(), None);
        let _op = collector.log().op("gadget.search");
        assert_eq!(collector.open_operation_count(), 0);
        collector.watchdog_tick(when_stuck());
    }

    #[test]
    fn every_way_an_operation_ends_stops_its_watch() {
        type End = fn(crate::console::Operation);
        let endings: [(&str, End); 6] = [
            ("finish", |op| op.finish("done")),
            ("finish_at", |op| op.finish_at(Level::Warn, "slow")),
            ("fail", |op| op.fail("broke", &"why")),
            ("discard", |op| op.discard()),
            ("drop", drop),
            ("unwind", |op| {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    let _held = op;
                    panic!("unwinding through the operation");
                }));
                assert!(outcome.is_err());
            }),
        ];
        for (name, end) in endings {
            let (collector, _seen) = watched(false);
            let op = collector.log().op("gadget.search");
            assert_eq!(collector.open_operation_count(), 1, "{name}: watched");
            end(op);
            assert_eq!(collector.open_operation_count(), 0, "{name}: unwatched");
        }
    }

    #[test]
    fn an_end_line_is_written_after_the_watch_of_its_operation_is_gone() {
        type End = fn(crate::console::Operation);
        let endings: [(&str, End); 3] = [
            ("finish_at", |op| op.finish_at(Level::Warn, "slow")),
            ("fail", |op| op.fail("broke", &"why")),
            ("drop", drop),
        ];
        for (name, end) in endings {
            let collector = Collector::build(false, Limits::default(), None);
            let open_at_line = Arc::new(Mutex::new(Vec::new()));
            let asked = collector.clone();
            let sink = Arc::clone(&open_at_line);
            assert!(collector.set_file_mirror(move |_| {
                sink.lock()
                    .expect("a test sink is never poisoned")
                    .push(asked.open_operation_count());
            }));
            end(collector.log().op("gadget.search"));
            assert_eq!(
                *open_at_line.lock().expect("never poisoned"),
                [0],
                "{name}: the entry is gone when the line is written"
            );
        }
    }

    #[test]
    fn at_most_256_operations_are_watched_with_the_console_off() {
        let (collector, _seen) = watched(false);
        let log = collector.log();
        let ops: Vec<_> = (0..300).map(|_| log.op("gadget.search")).collect();
        assert_eq!(collector.open_operation_count(), 256);
        drop(ops);
        assert_eq!(collector.open_operation_count(), 0);
    }

    #[test]
    fn switching_the_console_off_keeps_every_watch_when_a_mirror_is_set() {
        let (collector, seen) = watched(true);
        let began_on = collector.log().for_gadget("g").op("gadget.search");
        collector.set_enabled(false);
        let began_off = collector.log().for_gadget("h").op("gadget.search");
        assert_eq!(collector.open_operation_count(), 2);

        collector.watchdog_tick(when_stuck());

        let gadgets: Vec<_> = still_running(&seen)
            .into_iter()
            .filter_map(|r| r.gadget)
            .collect();
        assert_eq!(gadgets.len(), 2, "{gadgets:?}");
        assert!(gadgets.contains(&"g".to_owned()) && gadgets.contains(&"h".to_owned()));
        drop((began_on, began_off));
    }

    #[test]
    fn switching_the_console_off_without_a_mirror_forgets_every_operation() {
        let collector = Collector::build(true, Limits::default(), None);
        let _op = collector.log().op("gadget.search");
        assert_eq!(collector.open_operation_count(), 1);
        collector.set_enabled(false);
        assert_eq!(collector.open_operation_count(), 0);
    }

    #[test]
    fn the_watchdog_reports_only_when_something_listens() {
        // Nothing listens: console off, no mirror.
        let nobody = Collector::build(false, Limits::default(), None);
        nobody.track_operation(1, "gadget.search", None);
        nobody.watchdog_tick(when_stuck());
        assert!(nobody.records().is_empty());

        // The console listens.
        let console = on();
        console.track_operation(1, "gadget.search", None);
        console.watchdog_tick(when_stuck());
        assert!(console.records().iter().any(|r| r.level == Level::Warn));

        // The log file listens.
        let (file, seen) = watched(false);
        let _op = file.log().op("gadget.search");
        file.watchdog_tick(when_stuck());
        assert_eq!(still_running(&seen).len(), 1);
    }

    #[test]
    fn a_watched_warn_that_reaches_the_console_later_names_no_operation() {
        let (collector, seen) = watched(false);
        let _op = collector.log().for_gadget("g").op("gadget.search");
        collector.set_enabled(true);

        collector.watchdog_tick(when_stuck());

        let warns: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|r| r.level == Level::Warn)
            .collect();
        assert_eq!(warns.len(), 1, "{warns:?}");
        assert_eq!(warns[0].op, None);
        assert_eq!(still_running(&seen).len(), 1);
    }

    // ---- the level of the log file --------------------------------

    fn takes(collector: &Collector) -> [bool; 5] {
        Level::ALL.map(|level| collector.wants(level))
    }

    #[test]
    fn the_file_takes_warn_and_error_until_a_level_is_set() {
        let (collector, _seen) = host_mirrored(false);

        assert_eq!(collector.file_level(), Level::Warn);
        assert_eq!(takes(&collector), [false, false, false, true, true]);
    }

    #[test]
    fn each_level_takes_itself_and_everything_above_it() {
        let (collector, _seen) = host_mirrored(false);
        let expected = [
            (Level::Error, [false, false, false, false, true]),
            (Level::Warn, [false, false, false, true, true]),
            (Level::Info, [false, false, true, true, true]),
            (Level::Debug, [false, true, true, true, true]),
            (Level::Trace, [true, true, true, true, true]),
        ];

        for (level, table) in expected {
            collector.set_file_level(level);
            assert_eq!(takes(&collector), table, "{level:?}");
            assert_eq!(
                Level::ALL.map(|asked| collector.wants_guest_record(asked)),
                table,
                "a gadget asks the same: {level:?}"
            );
        }
    }

    #[test]
    fn a_host_info_reaches_the_file_at_level_info_and_not_at_warn() {
        let (collector, seen) = host_mirrored(false);
        let log = collector.log();

        crate::record!(log, Info, "t", n = 1; "at warn");
        collector.set_file_level(Level::Info);
        crate::record!(log, Info, "t", n = 2; "at info");
        crate::record!(log, Debug, "t"; "below");

        let records = taken(&seen);
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].message, "at info");
        assert_eq!(records[0].fields, [("n".to_owned(), "2".to_owned())]);
        assert!(!collector.holds_buffer());
    }

    #[test]
    fn a_warn_stays_out_of_the_file_at_level_error() {
        let (collector, seen) = host_mirrored(false);
        collector.set_file_level(Level::Error);

        collector
            .log()
            .write(Level::Warn, "t", "slow", vec![], None);
        collector.record_guest("g", None, Level::Warn, "slow".into(), vec![], None);
        collector
            .log()
            .write(Level::Error, "t", "failed", vec![], None);

        let records = taken(&seen);
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].message, "failed");
    }

    #[test]
    fn a_gadget_debug_record_reaches_the_file_at_level_debug() {
        let (collector, seen) = host_mirrored(false);
        collector.set_file_level(Level::Debug);

        collector.record_guest("g", None, Level::Debug, "chatty".into(), vec![], None);
        collector.record_guest("g", None, Level::Trace, "too much".into(), vec![], None);

        let records = taken(&seen);
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].message, "chatty");
        assert_eq!(records[0].level, Level::Debug);
    }

    #[test]
    fn verbose_levels_carry_no_stack() {
        let _serial = serial();
        let (collector, seen) = host_mirrored(false);
        collector.set_file_level(Level::Trace);
        let before = Stack::captured_by_this_thread();

        for level in [Level::Trace, Level::Debug, Level::Info] {
            collector.log().write(level, "t", "m", vec![], None);
        }

        assert_eq!(stacks_of(&seen), [false, false, false]);
        assert_eq!(Stack::captured_by_this_thread(), before);
    }

    #[test]
    fn a_gadget_that_floods_debug_lines_still_gets_its_error_into_the_file() {
        let (collector, seen) = host_mirrored(false);
        collector.set_file_level(Level::Debug);

        for n in 0..FILE_LINES_PER_WINDOW * 2 {
            collector.record_guest(
                "g",
                None,
                Level::Debug,
                format!("chatter {n}"),
                vec![],
                None,
            );
        }
        collector.record_guest(
            "g",
            None,
            Level::Error,
            "the real problem".into(),
            vec![],
            None,
        );

        let records = taken(&seen);
        assert!(
            records.iter().any(|r| r.message == "the real problem"),
            "{} records",
            records.len()
        );
        let chatter = records.iter().filter(|r| r.level == Level::Debug).count();
        assert_eq!(chatter, FILE_LINES_PER_WINDOW as usize, "the flood is cut");
    }

    // ---- stacks of host records ----------------------------------

    use super::super::stack::serial;

    fn stacks_of(seen: &SeenRecords) -> Vec<bool> {
        taken(seen).iter().map(|r| r.stack.is_some()).collect()
    }

    #[test]
    fn a_host_error_with_the_console_off_hands_its_stack_to_the_file_mirror() {
        let _serial = serial();
        let (collector, seen) = host_mirrored(false);

        collector
            .log()
            .write(Level::Error, "app.update", "failed", vec![], None);

        assert_eq!(stacks_of(&seen), [true]);
        let stack = taken(&seen).remove(0).stack.expect("a stack");
        assert!(
            stack
                .text()
                .contains("a_host_error_with_the_console_off_hands_its_stack_to_the_file_mirror")
        );
    }

    #[test]
    fn an_error_with_the_console_off_and_no_file_mirror_captures_nothing() {
        let _serial = serial();
        let collector = Collector::build(false, Limits::default(), None);
        let before = Stack::captured_by_this_thread();

        // `Log::write` asks `wants` first and never gets here; the answer of
        // `capture_stack` must not depend on its callers' checks.
        assert!(collector.capture_stack(Level::Error, false).is_none());

        assert_eq!(
            Stack::captured_by_this_thread(),
            before,
            "nobody takes the stack: no console and no file"
        );
    }

    #[test]
    fn an_error_about_a_gadget_with_the_console_off_captures_nothing() {
        let _serial = serial();
        let (collector, seen) = host_mirrored(false);
        let before = Stack::captured_by_this_thread();

        collector.log().for_gadget("g").write(
            Level::Error,
            "gadget.enable",
            "failed",
            vec![],
            None,
        );

        assert_eq!(stacks_of(&seen), [false]);
        assert_eq!(
            Stack::captured_by_this_thread(),
            before,
            "no capture nobody reads"
        );
    }

    #[test]
    fn an_error_about_a_gadget_with_the_console_on_has_its_stack_on_the_console_only() {
        let _serial = serial();
        let (collector, seen) = host_mirrored(true);

        collector.log().for_gadget("g").write(
            Level::Error,
            "gadget.enable",
            "failed",
            vec![],
            None,
        );

        assert_eq!(stacks_of(&seen), [false], "the file takes no gadget stack");
        let record = collector.records().pop().expect("the record");
        assert_eq!(record.details.len(), 1);
        assert_eq!(record.details[0].name(), "stack");
    }

    #[test]
    fn a_host_warn_with_a_file_mirror_hands_its_stack_to_the_file_with_the_console_off() {
        let _serial = serial();
        let (collector, seen) = host_mirrored(false);

        collector
            .log()
            .write(Level::Warn, "app.update", "slow", vec![], None);

        assert_eq!(stacks_of(&seen), [true]);
        assert!(!collector.holds_buffer());
    }

    #[test]
    fn a_warn_without_a_file_mirror_captures_only_for_the_console() {
        let _serial = serial();
        let collector = Collector::build(false, Limits::default(), None);
        let before = Stack::captured_by_this_thread();
        assert!(collector.capture_stack(Level::Warn, false).is_none());
        assert_eq!(Stack::captured_by_this_thread(), before);

        collector.set_enabled(true);
        collector
            .log()
            .write(Level::Warn, "app.update", "slow again", vec![], None);

        let record = collector.records().pop().expect("the record");
        assert_eq!(record.details.len(), 1);
    }

    #[test]
    fn a_warn_about_a_gadget_hands_no_stack_to_the_file_and_captures_nothing_with_the_console_off()
    {
        let _serial = serial();
        let (collector, seen) = host_mirrored(false);
        let before = Stack::captured_by_this_thread();

        collector
            .log()
            .for_gadget("g")
            .write(Level::Warn, "gadget.enable", "slow", vec![], None);

        assert_eq!(stacks_of(&seen), [false]);
        assert_eq!(Stack::captured_by_this_thread(), before);
    }

    #[test]
    fn info_and_below_carry_no_stack() {
        let _serial = serial();
        let collector = on();
        for level in [Level::Trace, Level::Debug, Level::Info] {
            collector.log().write(level, "t", "m", vec![], None);
        }
        assert!(collector.records().iter().all(|r| r.details.is_empty()));
    }

    #[test]
    fn a_burst_of_errors_captures_its_budget_and_then_declines() {
        let _serial = serial();
        let collector = on();
        for n in 0..200 {
            collector
                .log()
                .write(Level::Error, "t", format!("e{n}"), vec![], None);
        }
        let with: Vec<_> = collector
            .records()
            .iter()
            .filter(|r| r.level == Level::Error)
            .map(|r| !r.details.is_empty())
            .collect();
        assert_eq!(with.len(), 200);
        assert!(with[..20].iter().all(|has| *has), "{with:?}");
        // The burst takes a few milliseconds: it can cross at most one
        // second boundary, which gives the budget twice.
        let stacks = with.iter().filter(|has| **has).count();
        assert!(stacks <= 2 * 20, "{stacks} stacks of 200 errors");
    }

    #[test]
    fn a_failed_operation_with_the_console_off_hands_its_stack_to_the_file() {
        let _serial = serial();
        let (collector, seen) = host_mirrored(false);

        collector
            .log()
            .op("app.update")
            .fail("update failed", &"why");

        assert_eq!(stacks_of(&seen), [true]);
    }

    #[test]
    fn a_failed_live_operation_keeps_its_stack_as_a_detail() {
        let _serial = serial();
        let collector = on();

        collector
            .log()
            .op("app.update")
            .fail("update failed", &"why");

        let record = collector.records().pop().expect("the record");
        assert_eq!(record.level, Level::Error);
        assert_eq!(record.details.len(), 1);
    }

    #[test]
    fn a_log_crate_record_with_a_stack_stores_it_as_a_detail() {
        let _serial = serial();
        let collector = on();
        let record = log::Record::builder()
            .level(log::Level::Error)
            .target("torchsnap_app")
            .args(format_args!("failed"))
            .build();

        collector.record_log_with_stack(&record, Some(Stack::capture_unbudgeted()));
        collector.record_log(&record);

        let kept = collector.records();
        let last_two = &kept[kept.len() - 2..];
        assert_eq!(last_two[0].details.len(), 1);
        assert!(last_two[1].details.is_empty());
    }
}
