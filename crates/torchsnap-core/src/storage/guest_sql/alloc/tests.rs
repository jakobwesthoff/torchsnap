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

/// What `block` takes of the heap: the size SQLite reads back, which
/// leaves the header out, and the header.
fn heap_taken(block: Block) -> usize {
    // SAFETY: the block came from `sqlite3_malloc` or `sqlite3_realloc`.
    let size = unsafe { ffi::sqlite3_msize(block.ptr()) };
    usize::try_from(size).expect("a block fits in memory") + HEADER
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

/// The allocator rounds 1000 bytes and the header up, and SQLite uses what
/// it reads back, so the owner is charged all of it.
#[test]
fn a_block_is_charged_the_heap_it_takes_to_the_owner_of_its_thread_and_credited_on_any_thread() {
    let owner = Owner::new(1 << 20);

    let block = as_owner(&owner, || malloc(1000)).expect("the block fits");
    assert!(heap_taken(block) >= 1000 + HEADER);
    assert_eq!(owner.used(), heap_taken(block));

    free(block);
    assert_eq!(owner.used(), 0);
}

#[test]
fn a_realloc_on_another_thread_moves_the_size_in_the_owner_s_record() {
    let owner = Owner::new(1 << 20);
    let block = as_owner(&owner, || malloc(1000)).expect("the block fits");

    let grown = realloc(block, 5000).expect("the growth fits");
    assert_eq!(owner.used(), heap_taken(grown));
    let shrunk = realloc(grown, 96).expect("shrinking fits");
    assert_eq!(owner.used(), heap_taken(shrunk));

    free(shrunk);
    assert_eq!(owner.used(), 0);
}

#[test]
fn an_allocation_past_the_budget_is_refused_and_counted() {
    let owner = Owner::new(4096);

    let (kept, refused) = as_owner(&owner, || (malloc(3000), malloc(2000)));

    let kept = kept.expect("the first block fits");
    assert!(refused.is_none(), "the second block passes the budget");
    assert_eq!(owner.refusals(), 1);
    assert_eq!(owner.used(), heap_taken(kept));
    free(kept);
}

#[test]
fn a_refused_growth_leaves_the_old_block_as_it_was() {
    let owner = Owner::new(4096);
    let block = as_owner(&owner, || malloc(1000)).expect("the block fits");
    // SAFETY: the block holds 1000 bytes.
    unsafe { std::ptr::write_bytes(block.ptr().cast::<u8>(), 7, 1000) };

    let grown = realloc(block, 8000);

    assert!(grown.is_none(), "the growth passes the budget");
    assert_eq!(owner.used(), heap_taken(block));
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

    assert_eq!(
        (first.used(), second.used()),
        (heap_taken(a), heap_taken(b))
    );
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

#[test]
fn a_sqlite_that_shares_one_page_cache_among_connections_is_refused() {
    let asked = std::cell::RefCell::new(Vec::new());

    let refused = check_page_caches(|option| {
        asked.borrow_mut().push(option.to_owned());
        true
    })
    .expect_err("one shared page cache is refused");

    assert_eq!(asked.into_inner(), [c"ENABLE_MEMORY_MANAGEMENT".to_owned()]);
    assert_eq!(
        refused,
        "the SQLite memory bound needs a page cache per connection, but SQLite \
         was built with SQLITE_ENABLE_MEMORY_MANAGEMENT"
    );
}

#[test]
fn a_sqlite_with_a_page_cache_per_connection_is_accepted() {
    assert_eq!(check_page_caches(|_| false), Ok(()));
}

/// A `LIBSQLITE3_FLAGS` in the environment replaces the one in
/// `.cargo/config.toml` and can build SQLite with the option again; this
/// build must not have it, or every gadget database refuses to open.
#[test]
fn this_build_keeps_a_page_cache_per_connection() {
    assert!(!compile_option_used(c"ENABLE_MEMORY_MANAGEMENT"));
    ensure_installed().expect("the memory bound installs");
}

/// The probe reads the build's options, not a fixed answer.
#[test]
fn the_probe_sees_an_option_this_build_has() {
    assert!(compile_option_used(c"ENABLE_FTS5"));
}

// =========================================================
// Source scans
//
// The scans read core's sources and tests and the sources of
// `torchsnap-gadget-sql`, which core builds into the same binary. That
// crate's own tests (its `tests.rs` files) run in the gadgets workspace,
// in a test binary of their own, so they are left out.
// =========================================================

/// Each Rust file the scans read, by its path below core's directory, with
/// its text.
fn scanned_sources() -> Vec<(std::path::PathBuf, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let sql_rules = root.join("../../gadgets/gadget-sql/src");
    let mut sources = Vec::new();
    let mut pending = vec![root.join("src"), root.join("tests"), sql_rules.clone()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).expect("read the source directory") {
            let path = entry.expect("read a directory entry").path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name == "fixtures") {
                    continue;
                }
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let own_test = path.starts_with(&sql_rules)
                    && path.file_name().is_some_and(|name| name == "tests.rs");
                if own_test {
                    continue;
                }
                let text = std::fs::read_to_string(&path).expect("read a source file");
                sources.push((
                    path.strip_prefix(root).expect("below the root").to_owned(),
                    text,
                ));
            }
        }
    }
    sources
}

/// `text` up to its inline test module, which follows the code in each
/// file.
fn without_test_module(text: &str) -> &str {
    text.find("#[cfg(test)]\nmod tests {")
        .map_or(text, |start| &text[..start])
}

/// Every connection in the app opens through `open_confined`, which
/// installs the memory bound before SQLite initializes. A connection opened
/// elsewhere could initialize SQLite first, and gadget databases would no
/// longer open.
#[test]
fn every_connection_opens_through_the_storage() {
    let opener = ["Connection::", "open"].concat();
    let in_memory = ["open_in", "_memory"].concat();
    let mut found: Vec<std::path::PathBuf> = scanned_sources()
        .into_iter()
        .filter(|(_, text)| text.contains(&opener) || text.contains(&in_memory))
        .map(|(path, _)| path)
        .collect();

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

/// Nothing frees SQLite's memory from outside a connection: with SQLite's
/// page caches apart, a call that frees another connection's pages is
/// gone from the build, and a soft heap limit would make SQLite free them
/// on its own. Test modules are left out, so a test that names a pragma
/// does not count.
#[test]
fn nothing_asks_sqlite_to_free_memory_of_other_connections() {
    let calls = [
        ["sqlite3_", "release_memory"].concat(),
        ["sqlite3_db_", "release_memory"].concat(),
        ["soft_heap", "_limit"].concat(),
    ];
    let mut found = Vec::new();
    for (path, text) in scanned_sources() {
        let code = without_test_module(&text);
        for call in &calls {
            if code.contains(call.as_str()) {
                found.push((path.clone(), call.clone()));
            }
        }
    }

    found.sort();
    // The confinement names the pragma to refuse it.
    assert_eq!(
        found,
        [(
            std::path::PathBuf::from("../../gadgets/gadget-sql/src/confine.rs"),
            ["soft_heap", "_limit"].concat()
        )],
        "SQLite frees no memory on request; see `alloc.rs`"
    );
}
