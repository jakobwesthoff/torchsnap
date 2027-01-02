// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::runtime::wiring::InstanceWiring;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use torchsnap_base::blob::{Blob, ReadBounds};
use torchsnap_base::console::Collector;
use torchsnap_base::console::testing::quiet_console;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::caps::{ProvisionedCaps, SqlStorageCap};
use torchsnap_gadget_services::host_api::search_order::SearchOrder;
use torchsnap_gadget_ui::limits::MAX_READ_BYTES;
use torchsnap_storage::{DatabaseLimits, GuestDatabase, StatementBounds};

use super::super::test_support::{failures, state_with_console};
use super::*;
use crate::runtime::WasmRuntime;
use crate::runtime::instance::WasmGadgetInstance;
use crate::runtime::limits::{GuestLimiter, GuestLimits, MAX_HELD_BLOB_BYTES};

const BLOBS_GADGET_WASM: &[u8] =
    include_bytes!("../../../tests/fixtures/blobs-gadget/blobs_gadget.wasm");

const MIB: usize = 1024 * 1024;

// =========================================================
// Host imports
// =========================================================

/// A blob that only claims to hold `held` bytes, and answers every read with
/// `failure`.
struct Claimed {
    held: u64,
    failure: fn() -> ContentError,
}

impl Blob for Claimed {
    fn size_bytes(&self) -> u64 {
        self.held
    }

    fn held_bytes(&self) -> u64 {
        self.held
    }

    fn read_at(&self, _: u64, _: usize, _: &ReadBounds) -> Result<Vec<u8>, ContentError> {
        Err((self.failure)())
    }
}

fn claimed(held: u64) -> Arc<dyn Blob> {
    Arc::new(Claimed {
        held,
        failure: || ContentError::Gone,
    })
}

fn failing(failure: fn() -> ContentError) -> Arc<dyn Blob> {
    Arc::new(Claimed { held: 0, failure })
}

/// A second handle to the resource `blob`, as the guest's borrow is.
fn borrowed(blob: &Resource<BlobEntry>) -> Resource<BlobEntry> {
    Resource::new_borrow(blob.rep())
}

#[test]
fn a_read_gives_up_to_the_limit_and_names_it_past_that() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);
    let limit = u32::try_from(MAX_READ_BYTES).expect("the limit fits");
    let blob = HostBlob::new(&mut state, vec![7; limit as usize + 1]).expect("fits the memory");

    let read = state
        .read_at(borrowed(&blob), 0, limit)
        .expect("no trap")
        .expect("the limit is read");
    let refused = state
        .read_at(borrowed(&blob), 0, limit + 1)
        .expect("no trap");

    assert_eq!(read.len(), limit as usize);
    assert!(
        matches!(refused, Err(BlobError::TooLarge(named)) if named == MAX_READ_BYTES),
        "{refused:?}"
    );
    let records = failures(&collector, "gadget.cap.blobs");
    assert_eq!(
        records
            .iter()
            .map(|r| r.message.as_str())
            .collect::<Vec<_>>(),
        ["Could not complete blobs read_at: too large: one read gives at most 16777216 bytes"]
    );
}

#[test]
fn a_failed_read_reaches_the_gadget_as_its_case() {
    let mut state = GadgetState::default_for_test();
    let gone = state
        .hold_blob(failing(|| ContentError::Gone))
        .expect("held");
    let failed = state
        .hold_blob(failing(|| ContentError::Failed("disk on fire".into())))
        .expect("held");

    let gone = state.read_at(gone, 0, 1).expect("no trap");
    let failed = state.read_at(failed, 0, 1).expect("no trap");

    assert!(matches!(gone, Err(BlobError::Gone)), "{gone:?}");
    assert!(
        matches!(&failed, Err(BlobError::Other(text)) if text == "disk on fire"),
        "{failed:?}"
    );
}

#[test]
fn a_stopped_read_traps_as_a_stopped_call() {
    let mut state = GadgetState::default_for_test();
    let blob = state
        .hold_blob(failing(|| ContentError::Stopped))
        .expect("held");

    let trap = state.read_at(blob, 0, 1).expect_err("the call ends");

    assert!(matches!(
        trap.downcast_ref::<wasmtime::Trap>(),
        Some(wasmtime::Trap::Interrupt)
    ));
}

/// A blob that keeps the bounds of its last read.
#[derive(Default)]
struct Bounded {
    bounds: Mutex<Option<(Instant, Option<Arc<AtomicBool>>)>>,
}

impl Blob for Bounded {
    fn size_bytes(&self) -> u64 {
        0
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(&self, _: u64, _: usize, bounds: &ReadBounds) -> Result<Vec<u8>, ContentError> {
        *self.bounds.lock().expect("not poisoned") = Some((bounds.deadline, bounds.abort.clone()));
        Ok(Vec::new())
    }
}

#[test]
fn a_read_is_bounded_by_the_deadline_and_the_abort_of_the_running_call() {
    let mut state = GadgetState::default_for_test();
    let started = Instant::now();
    state.budget.start(started, Duration::from_secs(60));
    let turn_off = state.budget.abort_handle();
    let content = Arc::new(Bounded::default());
    let blob = state
        .hold_blob(Arc::clone(&content) as Arc<dyn Blob>)
        .expect("held");

    state.read_at(blob, 0, 1).expect("no trap").expect("reads");

    let (deadline, abort) = content
        .bounds
        .lock()
        .expect("not poisoned")
        .take()
        .expect("the blob was read");
    assert_eq!(deadline, started + Duration::from_secs(60));
    turn_off.set();
    assert!(
        abort
            .expect("a flag")
            .load(std::sync::atomic::Ordering::Relaxed),
        "the turn-off reaches the read"
    );
}

#[test]
fn a_made_blob_counts_against_the_memory_budget_until_it_is_dropped() {
    let mut state = GadgetState::default_for_test();
    state.limiter = GuestLimiter::new(&GuestLimits {
        memory_bytes: 10,
        ..GuestLimits::default()
    });
    let first = HostBlob::new(&mut state, vec![0; 8]).expect("8 of 10 bytes");

    let full = HostBlob::new(&mut state, vec![0; 3]).expect_err("11 of 10 bytes");
    HostBlob::drop(&mut state, first).expect("dropped");
    let again = HostBlob::new(&mut state, vec![0; 10]);

    assert!(matches!(
        full.downcast_ref::<BlobBound>(),
        Some(BlobBound::Memory)
    ));
    assert!(again.is_ok(), "the room is back");
}

#[test]
fn handed_over_blobs_are_bounded_until_they_are_dropped() {
    let mut state = GadgetState::default_for_test();
    let all = state
        .hold_blob(claimed(MAX_HELD_BLOB_BYTES))
        .expect("the bound itself fits");

    let past = state.hold_blob(claimed(1)).expect_err("one byte more");
    HostBlob::drop(&mut state, all).expect("dropped");
    let again = state.hold_blob(claimed(MAX_HELD_BLOB_BYTES));

    assert!(matches!(
        past.downcast_ref::<BlobBound>(),
        Some(BlobBound::Held)
    ));
    assert!(again.is_ok(), "the room is back");
}

#[test]
fn the_blobs_left_open_are_drained_with_their_count() {
    let mut state = GadgetState::default_for_test();
    state.limiter = GuestLimiter::new(&GuestLimits {
        memory_bytes: 10,
        ..GuestLimits::default()
    });
    let made = HostBlob::new(&mut state, vec![0; 10]).expect("fits");
    state.hold_blob(claimed(MAX_HELD_BLOB_BYTES)).expect("fits");

    state.drain_blobs();

    assert!(state.blob_reps.is_empty());
    assert_eq!(state.held_blob_bytes, 0);
    assert!(state.wasi_table.get(&borrowed(&made)).is_err());
    assert!(HostBlob::new(&mut state, vec![0; 10]).is_ok());
}

// =========================================================
// The fixture
// =========================================================

/// The fixture under a memory limit of `memory_bytes`, with the grant of an
/// SQL database, which its imports need.
fn instance_within(memory_bytes: usize) -> (Arc<WasmRuntime>, WasmGadgetInstance) {
    instance_with_database(memory_bytes, None)
}

/// [`instance_within`] with `database` as the instance's connection.
fn instance_with_database(
    memory_bytes: usize,
    database: Option<GuestDatabase>,
) -> (Arc<WasmRuntime>, WasmGadgetInstance) {
    let limits = GuestLimits {
        memory_bytes,
        ..GuestLimits::default()
    };
    let runtime = WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits)
        .expect("runtime construction succeeds");
    let component = runtime.compile_shared(BLOBS_GADGET_WASM);
    let caps = Arc::new(ProvisionedCaps {
        sql_storage: Some(Arc::new(SqlStorageCap::new(
            std::path::PathBuf::from("unused.sqlite3"),
            Vec::new(),
            Duration::from_secs(10),
        ))),
        ..ProvisionedCaps::default()
    });
    let instance = runtime
        .instantiate(
            &gid("blobs-gadget"),
            &component,
            &quiet_console(),
            InstanceWiring {
                database,
                ..InstanceWiring::quiet(caps)
            },
        )
        .expect("instantiate the blobs fixture");
    (runtime, instance)
}

fn instance() -> (Arc<WasmRuntime>, WasmGadgetInstance) {
    instance_within(64 * MIB)
}

/// A memory limit a few blobs of the fixture's 128 KiB fill.
fn small_instance() -> (Arc<WasmRuntime>, WasmGadgetInstance) {
    instance_within(2 * MIB)
}

fn search(instance: &WasmGadgetInstance, query: &str) -> anyhow::Result<()> {
    instance
        .search(query, None, SearchOrder::of_a_first_search())
        .map(|_| ())
}

#[test]
fn a_gadget_makes_and_reads_blobs() {
    let (_runtime, instance) = instance();

    search(&instance, "roundtrip").expect("every read answers as expected");
}

#[test]
fn a_gadget_that_keeps_making_blobs_reaches_its_memory_limit() {
    let (_runtime, instance) = small_instance();

    let error = search(&instance, "hold").expect_err("2 MiB of blobs do not fit");

    assert!(
        format!("{error:#}").contains("grew past its memory limit of 2 MiB"),
        "{error:#}"
    );
}

#[test]
fn a_dropped_blob_gives_its_room_back() {
    let (_runtime, instance) = small_instance();

    search(&instance, "cycle").expect("one blob at a time fits");
}

#[test]
fn the_end_of_an_instance_drains_its_blobs() {
    let (_runtime, instance) = instance();
    search(&instance, "keep").expect("a small blob fits");
    assert_eq!(instance.with_state_mut(|state| state.blob_reps.len()), 1);

    instance.clear_caps();

    assert!(instance.with_state_mut(|state| state.blob_reps.is_empty()));
}

// The content has to exceed the memory limit, and an instance needs about
// 1 MiB to run, so the test writes 2 MiB and copies them.
#[test]
fn a_gadget_stores_more_than_its_memory_holds() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        Vec::new(),
        StatementBounds {
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(10),
            max_result_bytes: 1024,
            max_value_bytes: 1024,
            abort: None,
        },
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open database");
    let (_runtime, instance) = instance_with_database(3 * MIB / 2, Some(database));

    search(&instance, "store").expect("2 MiB pass through an instance of 1.5 MiB");

    instance.clear_caps();
}
