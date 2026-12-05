// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// A block SQLite's allocator handed out, as an address a test can send to
/// another thread.
#[derive(Clone, Copy)]
struct Block(usize);

impl Block {
    fn ptr(self) -> *mut c_void {
        self.0 as *mut c_void
    }
}

fn malloc(size: c_int) -> Option<Block> {
    ensure_installed().expect("the memory bound installs");
    // SAFETY: SQLite's public allocator; the block is freed by the test.
    let ptr = unsafe { ffi::sqlite3_malloc(size) };
    (!ptr.is_null()).then_some(Block(ptr as usize))
}

fn free(block: Block) {
    // SAFETY: the block came from `sqlite3_malloc` or `sqlite3_realloc`.
    unsafe { ffi::sqlite3_free(block.ptr()) };
}

fn realloc(block: Block, size: c_int) -> Option<Block> {
    // SAFETY: as in `free`; a null answer leaves the old block in place.
    let ptr = unsafe { ffi::sqlite3_realloc(block.ptr(), size) };
    (!ptr.is_null()).then_some(Block(ptr as usize))
}

/// Runs `work` on a thread whose SQLite allocations are charged to `owner`.
fn as_owner<T: Send + 'static>(owner: &Arc<Owner>, work: impl FnOnce() -> T + Send + 'static) -> T {
    let owner = Arc::clone(owner);
    std::thread::spawn(move || {
        let _charge = charge_thread_to(owner);
        work()
    })
    .join()
    .expect("the owner's thread does not panic")
}

#[test]
fn a_block_is_charged_to_the_owner_of_its_thread_and_credited_on_any_thread() {
    let owner = Owner::new(1 << 20);

    let block = as_owner(&owner, || malloc(1000)).expect("the block fits");
    assert_eq!(owner.used(), 1000);

    free(block);
    assert_eq!(owner.used(), 0);
}

#[test]
fn a_realloc_on_another_thread_moves_the_size_in_the_owner_s_record() {
    let owner = Owner::new(1 << 20);
    let block = as_owner(&owner, || malloc(1000)).expect("the block fits");

    let grown = realloc(block, 5000).expect("the growth fits");
    assert_eq!(owner.used(), 5000);
    let shrunk = realloc(grown, 96).expect("shrinking fits");
    assert_eq!(owner.used(), 96);

    free(shrunk);
    assert_eq!(owner.used(), 0);
}

#[test]
fn an_allocation_past_the_budget_is_refused_and_counted() {
    let owner = Owner::new(4096);

    let (kept, refused) = as_owner(&owner, || (malloc(3000), malloc(2000)));

    assert!(refused.is_none(), "the second block passes the budget");
    assert_eq!(owner.refusals(), 1);
    assert_eq!(owner.used(), 3000);
    free(kept.expect("the first block fits"));
}

#[test]
fn a_refused_growth_leaves_the_old_block_as_it_was() {
    let owner = Owner::new(4096);
    let block = as_owner(&owner, || malloc(1000)).expect("the block fits");
    // SAFETY: the block holds 1000 bytes.
    unsafe { std::ptr::write_bytes(block.ptr().cast::<u8>(), 7, 1000) };

    let grown = realloc(block, 8000);

    assert!(grown.is_none(), "the growth passes the budget");
    assert_eq!(owner.used(), 1000);
    // SAFETY: a refused realloc leaves the block in place.
    let kept = unsafe { std::slice::from_raw_parts(block.ptr().cast::<u8>(), 1000) };
    assert!(kept.iter().all(|byte| *byte == 7));
    free(block);
}

#[test]
fn each_owner_is_charged_for_its_own_blocks_only() {
    let first = Owner::new(1 << 20);
    let second = Owner::new(1 << 20);

    let a = as_owner(&first, || malloc(3000)).expect("fits");
    let b = as_owner(&second, || malloc(504)).expect("fits");

    assert_eq!((first.used(), second.used()), (3000, 504));
    free(a);
    free(b);
}

#[test]
fn a_block_of_a_thread_without_owner_is_charged_to_nobody() {
    let owner = Owner::new(1 << 20);

    let block = malloc(1000).expect("fits");

    assert_eq!(owner.used(), 0);
    free(block);
}

#[test]
fn the_size_sqlite_reads_back_leaves_the_header_out() {
    let block = malloc(1000).expect("fits");

    // SAFETY: the block came from `sqlite3_malloc`.
    let size = unsafe { ffi::sqlite3_msize(block.ptr()) };

    assert!((1000..1000 + HEADER as u64).contains(&size), "{size}");
    free(block);
}

/// The host's own stores are charged to nobody, so a gadget that sits at
/// its budget does not keep them from allocating.
#[test]
fn a_host_store_works_while_a_gadget_sits_at_its_budget() {
    let owner = Owner::new(1 << 20);
    let held = as_owner(&owner, || malloc((1 << 20) - 64)).expect("fits");
    let dir = tempfile::tempdir().expect("create temp dir");
    let store = crate::storage::SqlStorage::open(
        dir.path().join("host.sqlite3"),
        &["CREATE TABLE notes (body BLOB);"],
    )
    .expect("the host store opens");

    store
        .execute(
            "INSERT INTO notes VALUES (?)",
            &[crate::storage::SqlValue::Blob(vec![1; 4_000_000])],
        )
        .expect("the host store writes");
    let lengths: Vec<i64> = store
        .query_map("SELECT length(body) FROM notes", &[], |row| row.get(0))
        .expect("the host store reads");

    assert_eq!(lengths, [4_000_000]);
    assert!(
        owner.used() > (1 << 20) - 128,
        "the gadget still sits at its budget"
    );
    free(held);
}

/// Every connection in the app opens through `open_confined`, which
/// installs the memory bound before SQLite initializes. A connection opened
/// elsewhere could initialize SQLite first, and gadget databases would no
/// longer open.
#[test]
fn every_connection_opens_through_the_storage() {
    let opener = ["Connection::", "open"].concat();
    let in_memory = ["open_in", "_memory"].concat();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    let mut pending = vec![root.join("src"), root.join("tests")];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).expect("read the source directory") {
            let path = entry.expect("read a directory entry").path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name == "fixtures") {
                    continue;
                }
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).expect("read a source file");
                if text.contains(&opener) || text.contains(&in_memory) {
                    found.push(path.strip_prefix(root).expect("below the root").to_owned());
                }
            }
        }
    }

    found.sort();
    // The memory test opens SQLite without the bound on purpose, in a
    // process of its own. The bundled gadget test opens the gadget's and
    // the host's databases only after it enabled the gadget, which opened
    // its stores through the storage and so installed the bound.
    assert_eq!(
        found,
        [
            std::path::PathBuf::from("src/storage/sql_storage.rs"),
            std::path::PathBuf::from("tests/bundled_gadget_wasm.rs"),
            std::path::PathBuf::from("tests/sql_gadget_memory.rs"),
        ],
        "open SQLite through the storage, or call `ensure_installed` first"
    );
}

// =========================================================
// Measurements
//
// Run by hand with `--ignored --nocapture`; their numbers are in ADR
// 0118.
// =========================================================

/// The cost of the wrapper per SQLite allocation: a million small blocks
/// through the base allocator alone and through the wrapper, on a thread
/// without owner and with one, all called directly, without SQLite's own
/// bookkeeping around them.
#[test]
#[ignore = "a measurement, run by hand"]
fn measure_the_cost_of_the_wrapper() {
    const ROUNDS: u32 = 1_000_000;
    ensure_installed().expect("the memory bound installs");
    let base = base();
    let (base_malloc, base_free) = (
        base.xMalloc.expect("the base allocates"),
        base.xFree.expect("the base frees"),
    );
    let time = |label: &str, round: &dyn Fn()| {
        let started = std::time::Instant::now();
        for _ in 0..ROUNDS {
            round();
        }
        let per_round = started.elapsed() / ROUNDS;
        println!("{label}: {per_round:?} per malloc and free");
    };

    // SAFETY: a block of the base allocator, freed by it at once.
    time("base", &|| unsafe { base_free(base_malloc(64)) });
    // SAFETY: a block of the wrapper, freed by it at once.
    time("wrapper, no owner", &|| unsafe { x_free(x_malloc(64)) });
    let owner = Owner::new(1 << 30);
    as_owner(&owner, move || {
        // SAFETY: as above.
        time("wrapper, owner", &|| unsafe { x_free(x_malloc(64)) });
    });
}

/// SQLite's high-water mark while the clipboard history lists 2 000
/// entries of 128 000 characters each, the most the clipboard keeps of a
/// text for display.
#[test]
#[ignore = "a measurement, run by hand"]
fn measure_the_memory_of_the_clipboard_listing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let store = crate::storage::SqlStorage::open(
        dir.path().join("listing.sqlite3"),
        &["CREATE TABLE entries (id INTEGER PRIMARY KEY, captured_at TEXT, display_text TEXT);"],
    )
    .expect("open");
    let text = "x".repeat(128_000);
    store
        .transaction(|tx| {
            for i in 0..2_000 {
                tx.execute(
                    "INSERT INTO entries (captured_at, display_text) VALUES (?, ?)",
                    &[
                        crate::storage::SqlValue::Text(format!("{i:08}")),
                        crate::storage::SqlValue::Text(text.clone()),
                    ],
                )?;
            }
            Ok(())
        })
        .expect("fill");
    let mut current = 0;
    let mut highwater = 0;
    // SAFETY: resets SQLite's high-water mark to the current use.
    unsafe {
        ffi::sqlite3_status64(
            ffi::SQLITE_STATUS_MEMORY_USED,
            &mut current,
            &mut highwater,
            1,
        )
    };

    let rows: Vec<String> = store
        .query_map(
            "SELECT id, captured_at, display_text FROM entries ORDER BY captured_at DESC",
            &[],
            |row| row.get(2),
        )
        .expect("list");

    // SAFETY: reads SQLite's own counters.
    unsafe {
        ffi::sqlite3_status64(
            ffi::SQLITE_STATUS_MEMORY_USED,
            &mut current,
            &mut highwater,
            0,
        )
    };
    println!(
        "{} rows; SQLite used {} MiB at most while listing, {} MiB after",
        rows.len(),
        highwater / (1024 * 1024),
        current / (1024 * 1024)
    );
}
