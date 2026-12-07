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
    let store = crate::SqlStorage::open(
        dir.path().join("host.sqlite3"),
        &["CREATE TABLE notes (body BLOB);"],
    )
    .expect("the host store opens");

    store
        .execute(
            "INSERT INTO notes VALUES (?)",
            &[crate::SqlValue::Blob(vec![1; 4_000_000])],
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
// Hooks called directly
// =========================================================

#[test]
fn a_negative_size_is_refused_by_malloc_and_realloc() {
    // SAFETY: the size is refused before any pointer is read.
    let (malloced, realloced) = unsafe { (x_malloc(-1), x_realloc(std::ptr::null_mut(), -1)) };

    assert!(malloced.is_null());
    assert!(realloced.is_null());
}

#[test]
fn freeing_a_null_pointer_changes_no_charge() {
    let owner = Owner::new(1 << 20);
    let block = as_owner(&owner, || malloc(1000)).expect("the block fits");
    let held = owner.used();

    // SAFETY: free of null is a no-op for the wrapper.
    unsafe { x_free(std::ptr::null_mut()) };

    assert_eq!(owner.used(), held);
    free(block);
    assert_eq!(owner.used(), 0);
}

#[test]
fn the_size_of_a_null_pointer_is_zero() {
    // SAFETY: a null pointer is answered before the header is read.
    assert_eq!(unsafe { x_size(std::ptr::null_mut()) }, 0);
}

/// A charge races with others on the same owner. Every thread retries when
/// another one got in between its read and its swap, so nothing is lost
/// and nothing is refused below the budget.
#[test]
fn threads_charging_one_owner_together_lose_no_charge() {
    const THREADS: usize = 8;
    const CHARGES: usize = 50_000;
    let owner = Owner::new(usize::MAX);

    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                for _ in 0..CHARGES {
                    assert!(owner.charge(3));
                }
            });
        }
    });

    assert_eq!(owner.used(), THREADS * CHARGES * 3);
    assert_eq!(owner.refusals(), 0);
}

// =========================================================
// Base allocators of their own, in a process each
//
// The base allocator is read once per process, so a test that gives the
// wrapper a different one runs in a process of its own. Nothing here
// installs the wrapper into SQLite except the test that must.
// =========================================================

/// Set in the child process of [`in_a_process_of_its_own`].
const CHILD: &str = "TORCHSNAP_ALLOC_CHILD";

/// Runs `scenario` in a child process that runs only the test `name` of
/// this module, and fails when the child fails or did not run it.
fn in_a_process_of_its_own(name: &str, scenario: impl FnOnce()) {
    if std::env::var_os(CHILD).is_some() {
        scenario();
        return;
    }
    let module = module_path!()
        .split_once("::")
        .expect("the module path starts with the crate")
        .1;
    let output = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", &format!("{module}::{name}"), "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("the child runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "the child failed: {}\n{stdout}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

/// SQLite's own allocator, as SQLite hands it out before anything is
/// installed.
fn sqlite_defaults() -> ffi::sqlite3_mem_methods {
    let mut methods = std::mem::MaybeUninit::<ffi::sqlite3_mem_methods>::zeroed();
    // SAFETY: GETMALLOC fills the struct; SQLite is not initialized in the
    // child, or the call reports it.
    let read = unsafe { ffi::sqlite3_config(ffi::SQLITE_CONFIG_GETMALLOC, methods.as_mut_ptr()) };
    assert_eq!(read, ffi::SQLITE_OK);
    // SAFETY: GETMALLOC succeeded and filled every field.
    unsafe { methods.assume_init() }
}

static DEFAULTS: OnceLock<Base> = OnceLock::new();
static FAIL_MALLOC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FAIL_REALLOC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SHUTDOWNS: AtomicUsize = AtomicUsize::new(0);

fn defaults() -> &'static ffi::sqlite3_mem_methods {
    &DEFAULTS.get().expect("set before the wrapper runs").0
}

unsafe extern "C" fn failing_malloc(n: c_int) -> *mut c_void {
    if FAIL_MALLOC.load(Ordering::SeqCst) {
        return std::ptr::null_mut();
    }
    let forward = defaults().xMalloc.expect("SQLite's allocator allocates");
    // SAFETY: SQLite's own allocator, asked as the wrapper asks it.
    unsafe { forward(n) }
}

unsafe extern "C" fn failing_realloc(block: *mut c_void, n: c_int) -> *mut c_void {
    if FAIL_REALLOC.load(Ordering::SeqCst) {
        return std::ptr::null_mut();
    }
    let forward = defaults().xRealloc.expect("SQLite's allocator reallocates");
    // SAFETY: SQLite's own allocator, asked as the wrapper asks it.
    unsafe { forward(block, n) }
}

unsafe extern "C" fn counting_shutdown(_: *mut c_void) {
    SHUTDOWNS.fetch_add(1, Ordering::SeqCst);
}

unsafe extern "C" fn failing_init(_: *mut c_void) -> c_int {
    ffi::SQLITE_ERROR
}

/// Makes SQLite's allocator the base of the wrapper, with the hooks the
/// tests switch: `malloc` and `realloc` fail while their flag is set, and
/// `shutdown` is counted.
fn use_a_switchable_base() {
    let own = sqlite_defaults();
    let init = own.xInit.expect("SQLite's allocator has a setup");
    // SAFETY: SQLite's own setup with its own data, which SQLite runs
    // itself before first use.
    assert_eq!(unsafe { init(own.pAppData) }, ffi::SQLITE_OK);
    let switchable = ffi::sqlite3_mem_methods {
        xMalloc: Some(failing_malloc),
        xRealloc: Some(failing_realloc),
        xShutdown: Some(counting_shutdown),
        ..own
    };
    assert!(DEFAULTS.set(Base(own)).is_ok());
    assert!(BASE.set(Base(switchable)).is_ok());
}

#[test]
fn a_base_allocator_that_fails_leaves_the_owner_charged_for_nothing() {
    in_a_process_of_its_own(
        "a_base_allocator_that_fails_leaves_the_owner_charged_for_nothing",
        || {
            use_a_switchable_base();
            let owner = Owner::new(1 << 20);
            let _charge = charge_thread_to(Arc::clone(&owner));

            FAIL_MALLOC.store(true, Ordering::SeqCst);
            // SAFETY: the wrapper allocates through the switchable base.
            let refused = unsafe { x_malloc(100) };
            FAIL_MALLOC.store(false, Ordering::SeqCst);
            assert!(refused.is_null());
            assert_eq!(owner.used(), 0, "the block was charged before it failed");
            assert_eq!(owner.refusals(), 0, "the budget refused nothing");

            // SAFETY: as above.
            let block = unsafe { x_malloc(100) };
            assert!(!block.is_null());
            let held = owner.used();
            assert!(held >= 100 + HEADER);
            // SAFETY: the block has 100 bytes.
            unsafe { std::ptr::write_bytes(block.cast::<u8>(), 9, 100) };

            FAIL_REALLOC.store(true, Ordering::SeqCst);
            // SAFETY: the block came from the wrapper.
            let grown = unsafe { x_realloc(block, 5000) };
            FAIL_REALLOC.store(false, Ordering::SeqCst);
            assert!(grown.is_null());
            assert_eq!(owner.used(), held, "the growth was charged but not undone");
            // SAFETY: a failed realloc leaves the block in place.
            let kept = unsafe { std::slice::from_raw_parts(block.cast::<u8>(), 100) };
            assert!(kept.iter().all(|byte| *byte == 9));

            // SAFETY: the block came from the wrapper and is freed once.
            unsafe { x_free(block) };
            assert_eq!(owner.used(), 0);
        },
    );
}

#[test]
fn the_shutdown_of_the_wrapper_runs_the_shutdown_of_the_base_allocator() {
    in_a_process_of_its_own(
        "the_shutdown_of_the_wrapper_runs_the_shutdown_of_the_base_allocator",
        || {
            use_a_switchable_base();

            // SAFETY: the switchable base only counts.
            unsafe { x_shutdown(std::ptr::null_mut()) };

            assert_eq!(SHUTDOWNS.load(Ordering::SeqCst), 1);
        },
    );
}

#[test]
fn installing_over_a_base_allocator_that_is_set_fails_and_says_so() {
    in_a_process_of_its_own(
        "installing_over_a_base_allocator_that_is_set_fails_and_says_so",
        || {
            use_a_switchable_base();

            assert_eq!(
                install(),
                Err("the SQLite memory bound was installed twice".to_owned())
            );
        },
    );
}

#[test]
fn a_sqlite_that_does_not_initialize_fails_the_install_and_says_so() {
    in_a_process_of_its_own(
        "a_sqlite_that_does_not_initialize_fails_the_install_and_says_so",
        || {
            let failing = ffi::sqlite3_mem_methods {
                xInit: Some(failing_init),
                ..sqlite_defaults()
            };
            // SAFETY: SQLite copies the struct and is not initialized yet.
            let set = unsafe { ffi::sqlite3_config(ffi::SQLITE_CONFIG_MALLOC, &raw const failing) };
            assert_eq!(set, ffi::SQLITE_OK);

            assert_eq!(
                install(),
                Err(format!("SQLite did not initialize ({})", ffi::SQLITE_ERROR))
            );
        },
    );
}

/// A base allocator without the optional hooks: the wrapper charges what
/// it asked for, and reports what the missing hooks cannot.
#[test]
fn a_base_allocator_without_hooks_is_charged_as_asked_and_fails_where_it_must() {
    in_a_process_of_its_own(
        "a_base_allocator_without_hooks_is_charged_as_asked_and_fails_where_it_must",
        || {
            // SAFETY: the all-zero struct holds no function: every hook is
            // missing.
            let bare = unsafe { std::mem::zeroed::<ffi::sqlite3_mem_methods>() };
            assert!(BASE.set(Base(bare)).is_ok());
            let owner = Owner::new(1 << 20);
            let _charge = charge_thread_to(Arc::clone(&owner));

            // SAFETY: the wrapper reads only the base's hooks, all missing.
            let malloced = unsafe { x_malloc(100) };
            assert!(malloced.is_null());
            assert_eq!(owner.used(), 0, "the charge of the failed block is back");

            // A block as the wrapper would have made it: the owner, the
            // charged size, then the bytes.
            let mut storage = [0u64; 8];
            let raw = storage.as_mut_ptr().cast::<c_void>();
            let old_charged = 32usize;
            // SAFETY: the storage has room for the header in front of the
            // block; the owner outlives the block.
            let user = unsafe {
                raw.cast::<*const Owner>().write(Arc::as_ptr(&owner));
                raw.cast::<u8>().add(8).cast::<usize>().write(old_charged);
                raw.cast::<u8>().add(HEADER).cast::<c_void>()
            };
            owner.hold(old_charged);

            // SAFETY: the header sits in front of `user`.
            let grown = unsafe { x_realloc(user, 1000) };
            assert!(grown.is_null());
            assert_eq!(owner.used(), old_charged, "the growth is back");
            assert_eq!(owner.refusals(), 0);
            // SAFETY: as above.
            assert_eq!(unsafe { x_size(user) }, 0);
            // SAFETY: the base has no hooks to call.
            assert_eq!(unsafe { heap_size(std::ptr::null_mut(), 77) }, 77);
            // SAFETY: as above.
            assert_eq!(unsafe { x_roundup(100) }, 100);
            // SAFETY: as above.
            assert_eq!(unsafe { x_init(std::ptr::null_mut()) }, ffi::SQLITE_OK);
        },
    );
}

// =========================================================
// Source scans
//
// The scans read the sources and tests of every crate below `crates/` and
// the sources of `torchsnap-gadget-sql`, which the app builds into the same
// binary. That crate's own tests (its `tests.rs` files) run in the gadgets
// workspace, in a test binary of their own, so they are left out.
// =========================================================

/// Each Rust file the scans read, by its path below the `crates/`
/// directory, with its text.
fn scanned_sources() -> Vec<(std::path::PathBuf, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let sql_rules = root.join("../gadgets/gadget-sql/src");
    let mut sources = Vec::new();
    let mut pending = vec![sql_rules.clone()];
    for crate_dir in std::fs::read_dir(&root).expect("read the crates directory") {
        let crate_dir = crate_dir.expect("read a directory entry").path();
        pending.extend([crate_dir.join("src"), crate_dir.join("tests")]);
    }
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("read a directory entry").path();
            if path.is_dir() {
                if path
                    .file_name()
                    .is_some_and(|name| name == "fixtures" || name == "target")
                {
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
                    path.strip_prefix(&root).expect("below the root").to_owned(),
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
    // process of its own. The bundled gadget test and the dictionary
    // measurement open the gadget's and the host's databases only after
    // they enabled the gadget, which opened its stores through the storage
    // and so installed the bound.
    assert_eq!(
        found,
        [
            std::path::PathBuf::from("torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs"),
            std::path::PathBuf::from(
                "torchsnap-gadget-runtime/tests/dictionary_import_measurement.rs"
            ),
            std::path::PathBuf::from("torchsnap-storage/src/sql_storage.rs"),
            std::path::PathBuf::from("torchsnap-storage/tests/sql_gadget_memory.rs"),
        ],
        "open SQLite through the storage, or call `ensure_installed` first"
    );
}

/// Nothing frees SQLite's memory from outside a connection: with SQLite's
/// page caches apart, a call that frees another connection's pages is
/// gone from the build, and a soft heap limit would make SQLite free them
/// on its own. Test files are left out, so a test that names a pragma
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
        let in_test_file = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().ends_with("_tests.rs"));
        if in_test_file {
            continue;
        }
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
            std::path::PathBuf::from("../gadgets/gadget-sql/src/confine.rs"),
            ["soft_heap", "_limit"].concat()
        )],
        "SQLite frees no memory on request; see `alloc.rs`"
    );
}
