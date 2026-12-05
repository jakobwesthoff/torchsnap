// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SQLite memory counted per gadget
//
// SQLite keeps one memory counter for the whole process and offers no
// limit per connection. A process-wide limit would let one gadget make
// every other database in the app fail. So every SQLite allocation goes
// through a wrapper around SQLite's own allocator that writes a 16-byte
// header in front of the block: the owner the block is charged to, and
// the size charged. The size charged is what the block takes of the heap,
// the header and the allocator's rounding included: SQLite asks how large
// a block came out and uses all of it. The owner is whatever the
// allocating thread names in a thread-local; a gadget's database worker
// names its gadget's owner for its whole life, so everything SQLite
// allocates for that connection is the gadget's, and the host's own
// threads name nobody. A free or realloc credits the owner in the header,
// on whatever thread it runs.
//
// An allocation that would take an owner past its budget fails, which
// SQLite reports as out of memory to that statement only.
//
// The wrapper must be installed before SQLite initializes, which rusqlite
// does in its first open. Every connection in the app opens through
// `open_confined`, which installs it first.
// =========================================================

use std::cell::Cell;
use std::ffi::{CStr, c_int, c_void};
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use rusqlite::ffi;

/// Room in front of each block for the owner and the charged size. 16
/// bytes keep the 16-byte alignment the base allocator gives.
const HEADER: usize = 16;

/// What one gadget's connection may hold of SQLite's memory.
pub const MAX_GADGET_MEMORY_BYTES: usize = 128 * 1024 * 1024;

// =========================================================
// Owner
// =========================================================

/// The memory one gadget's connection holds, charged by its worker thread.
#[derive(Debug)]
pub(crate) struct Owner {
    used: AtomicUsize,
    budget: usize,
    refusals: AtomicUsize,
}

impl Owner {
    pub(crate) fn new(budget: usize) -> Arc<Self> {
        Arc::new(Self {
            used: AtomicUsize::new(0),
            budget,
            refusals: AtomicUsize::new(0),
        })
    }

    /// Bytes of SQLite memory charged to this owner and not freed.
    #[cfg(test)]
    pub(crate) fn used(&self) -> usize {
        self.used.load(Ordering::SeqCst)
    }

    /// Charges `bytes` that no block holds, for a test that brings the
    /// owner near its budget.
    #[cfg(test)]
    pub(crate) fn hold(&self, bytes: usize) {
        self.used.fetch_add(bytes, Ordering::SeqCst);
    }

    /// Takes back what [`Owner::hold`] charged.
    #[cfg(test)]
    pub(crate) fn unhold(&self, bytes: usize) {
        self.credit(bytes);
    }

    /// How many allocations this owner's budget refused so far.
    pub(crate) fn refusals(&self) -> usize {
        self.refusals.load(Ordering::SeqCst)
    }

    pub(crate) fn budget(&self) -> usize {
        self.budget
    }

    /// Charges `size` unless it would pass the budget.
    fn charge(&self, size: usize) -> bool {
        let mut used = self.used.load(Ordering::Relaxed);
        loop {
            let Some(next) = used.checked_add(size).filter(|next| *next <= self.budget) else {
                self.refusals.fetch_add(1, Ordering::SeqCst);
                return false;
            };
            match self
                .used
                .compare_exchange_weak(used, next, Ordering::SeqCst, Ordering::Relaxed)
            {
                Ok(_) => return true,
                Err(actual) => used = actual,
            }
        }
    }

    /// Turns the `held` charge of a block that is already allocated into
    /// what it takes of the heap, `charged`, whatever the budget says: the
    /// difference is the allocator's rounding.
    fn settle(&self, held: usize, charged: usize) {
        if charged > held {
            self.used.fetch_add(charged - held, Ordering::SeqCst);
        } else {
            self.credit(held - charged);
        }
    }

    fn credit(&self, size: usize) {
        self.used.fetch_sub(size, Ordering::SeqCst);
    }
}

thread_local! {
    /// The owner this thread's SQLite allocations are charged to. Const
    /// and without a destructor, so it can be read during thread exit,
    /// when SQLite may still free memory.
    static OWNER: Cell<*const Owner> = const { Cell::new(std::ptr::null()) };
}

fn current_owner() -> *const Owner {
    OWNER.try_with(Cell::get).unwrap_or(std::ptr::null())
}

/// Charges this thread's SQLite allocations to `owner` until the returned
/// guard drops. The guard keeps the owner alive.
pub(crate) fn charge_thread_to(owner: Arc<Owner>) -> ThreadCharge {
    OWNER.with(|slot| slot.set(Arc::as_ptr(&owner)));
    ThreadCharge { _owner: owner }
}

pub(crate) struct ThreadCharge {
    _owner: Arc<Owner>,
}

impl Drop for ThreadCharge {
    fn drop(&mut self) {
        torchsnap_base::best_effort::discard(
            OWNER.try_with(|slot| slot.set(std::ptr::null())),
            "a thread that is exiting allocates nothing more",
        );
    }
}

// =========================================================
// The wrapper
// =========================================================

/// SQLite's own allocator, read before the wrapper replaced it.
struct Base(ffi::sqlite3_mem_methods);

// SAFETY: the methods are plain function pointers of SQLite's built-in
// allocator, and `pAppData` is null for it; both are read-only after
// installation.
unsafe impl Send for Base {}
unsafe impl Sync for Base {}

static BASE: OnceLock<Base> = OnceLock::new();

fn base() -> &'static ffi::sqlite3_mem_methods {
    &BASE
        .get()
        .expect("the wrapper is installed only after BASE is set")
        .0
}

/// The header of the block at `user`, which the wrapper returned.
///
/// SAFETY: `user` must be a pointer the wrapper's `x_malloc` or
/// `x_realloc` returned and not yet freed.
unsafe fn header(user: *mut c_void) -> (*mut c_void, *mut *const Owner, *mut usize) {
    // SAFETY: the wrapper allocated HEADER bytes in front of `user`.
    let raw = unsafe { user.cast::<u8>().sub(HEADER) }.cast::<c_void>();
    let owner = raw.cast::<*const Owner>();
    // SAFETY: the size sits after the owner pointer, inside the header.
    let size = unsafe { raw.cast::<u8>().add(8) }.cast::<usize>();
    (raw, owner, size)
}

/// What the block at `raw`, which the base allocator returned, takes of
/// the heap; `fallback` when the base allocator cannot tell.
///
/// SAFETY: `raw` must be a live block of the base allocator.
unsafe fn heap_size(raw: *mut c_void, fallback: usize) -> usize {
    match base().xSize {
        // SAFETY: the caller's.
        Some(base_size) => usize::try_from(unsafe { base_size(raw) }).unwrap_or(fallback),
        None => fallback,
    }
}

unsafe extern "C" fn x_malloc(n: c_int) -> *mut c_void {
    let Ok(size) = usize::try_from(n) else {
        return std::ptr::null_mut();
    };
    let asked = size + HEADER;
    let owner = current_owner();
    // SAFETY: a non-null owner pointer comes from a live `ThreadCharge`
    // on this thread, or from a header whose block holds a strong count.
    let owner_ref = unsafe { owner.as_ref() };
    // The block is charged before it is allocated, so a refused one never
    // reaches the heap; the allocator's rounding is only known afterwards
    // and charged then.
    if let Some(owner) = owner_ref
        && !owner.charge(asked)
    {
        return std::ptr::null_mut();
    }
    let Some(base_malloc) = base().xMalloc else {
        if let Some(owner) = owner_ref {
            owner.credit(asked);
        }
        return std::ptr::null_mut();
    };
    // SAFETY: SQLite's own allocator, asked for the block plus the header.
    let raw = unsafe { base_malloc(n.saturating_add(HEADER as c_int)) };
    if raw.is_null() {
        if let Some(owner) = owner_ref {
            owner.credit(asked);
        }
        return std::ptr::null_mut();
    }
    // SAFETY: `raw` is the block just allocated.
    let charged = unsafe { heap_size(raw, asked) };
    if let Some(record) = owner_ref {
        record.settle(asked, charged);
        // SAFETY: the block keeps its owner alive until it is freed.
        unsafe { Arc::increment_strong_count(owner) };
    }
    // SAFETY: `raw` has room for the header in front of the block.
    unsafe {
        raw.cast::<*const Owner>().write(owner);
        raw.cast::<u8>().add(8).cast::<usize>().write(charged);
        raw.cast::<u8>().add(HEADER).cast::<c_void>()
    }
}

unsafe extern "C" fn x_free(user: *mut c_void) {
    if user.is_null() {
        return;
    }
    // SAFETY: SQLite frees only blocks this allocator returned.
    let (raw, owner, size) = unsafe { header(user) };
    // SAFETY: the header was written at allocation.
    let (owner, size) = unsafe { (owner.read(), size.read()) };
    if !owner.is_null() {
        // SAFETY: the block held a strong count of its owner.
        unsafe {
            (*owner).credit(size);
            Arc::decrement_strong_count(owner);
        }
    }
    if let Some(base_free) = base().xFree {
        // SAFETY: `raw` is the block the base allocator returned.
        unsafe { base_free(raw) };
    }
}

unsafe extern "C" fn x_realloc(user: *mut c_void, n: c_int) -> *mut c_void {
    let Ok(new_size) = usize::try_from(n) else {
        return std::ptr::null_mut();
    };
    // SAFETY: SQLite reallocates only blocks this allocator returned.
    let (raw, owner_slot, size_slot) = unsafe { header(user) };
    // SAFETY: the header was written at allocation.
    let (owner, old_charged) = unsafe { (owner_slot.read(), size_slot.read()) };
    // SAFETY: the block holds a strong count of its owner.
    let owner = unsafe { owner.as_ref() };
    // A block keeps the owner it was charged to. Its growth is charged
    // before the block moves, so a refusal leaves the old block as it was;
    // the allocator's rounding is only known afterwards and charged then.
    let growth = (new_size + HEADER).saturating_sub(old_charged);
    if let Some(owner) = owner
        && growth > 0
        && !owner.charge(growth)
    {
        return std::ptr::null_mut();
    }
    let Some(base_realloc) = base().xRealloc else {
        if let Some(owner) = owner {
            owner.credit(growth);
        }
        return std::ptr::null_mut();
    };
    // SAFETY: `raw` is the block the base allocator returned.
    let moved = unsafe { base_realloc(raw, n.saturating_add(HEADER as c_int)) };
    if moved.is_null() {
        if let Some(owner) = owner {
            owner.credit(growth);
        }
        return std::ptr::null_mut();
    }
    // SAFETY: `moved` is the block just reallocated.
    let charged = unsafe { heap_size(moved, new_size + HEADER) };
    if let Some(owner) = owner {
        owner.settle(old_charged + growth, charged);
    }
    // SAFETY: `moved` starts with the header the old block carried.
    unsafe {
        moved.cast::<u8>().add(8).cast::<usize>().write(charged);
        moved.cast::<u8>().add(HEADER).cast::<c_void>()
    }
}

unsafe extern "C" fn x_size(user: *mut c_void) -> c_int {
    if user.is_null() {
        return 0;
    }
    // SAFETY: SQLite asks only for blocks this allocator returned.
    let (raw, _, _) = unsafe { header(user) };
    let Some(base_size) = base().xSize else {
        return 0;
    };
    // SAFETY: `raw` is the block the base allocator returned.
    unsafe { base_size(raw) }.saturating_sub(HEADER as c_int)
}

unsafe extern "C" fn x_roundup(n: c_int) -> c_int {
    match base().xRoundup {
        // SAFETY: SQLite's own rounding, which the header does not change.
        Some(base_roundup) => unsafe { base_roundup(n) },
        None => n,
    }
}

unsafe extern "C" fn x_init(_: *mut c_void) -> c_int {
    let base = base();
    match base.xInit {
        // SAFETY: the base allocator's own setup with its own data.
        Some(init) => unsafe { init(base.pAppData) },
        None => ffi::SQLITE_OK,
    }
}

unsafe extern "C" fn x_shutdown(_: *mut c_void) {
    let base = base();
    if let Some(shutdown) = base.xShutdown {
        // SAFETY: as in `x_init`.
        unsafe { shutdown(base.pAppData) };
    }
}

// =========================================================
// Installation
// =========================================================

static INSTALLED: OnceLock<Result<(), String>> = OnceLock::new();

/// Installs the wrapper once per process, before SQLite initializes. It
/// fails when SQLite was initialized before, by a connection opened
/// outside `open_confined`, or when SQLite was built to share one page
/// cache among all connections; gadget databases then refuse to open.
pub(crate) fn ensure_installed() -> anyhow::Result<()> {
    INSTALLED
        .get_or_init(|| check_page_caches(compile_option_used).and_then(|()| install()))
        .clone()
        .map_err(anyhow::Error::msg)
}

/// Whether the SQLite in this process was built with `option`, named
/// without its `SQLITE_` prefix.
fn compile_option_used(option: &CStr) -> bool {
    // SAFETY: SQLite reads the NUL-terminated name and keeps nothing.
    unsafe { ffi::sqlite3_compileoption_used(option.as_ptr()) != 0 }
}

/// Refuses a SQLite built with `SQLITE_ENABLE_MEMORY_MANAGEMENT`, as
/// `option_used` reports it. That option puts the page caches of all
/// connections into one group, where a cache at its limit takes another
/// connection's oldest page while the page stays charged to the gadget
/// that allocated it. `.cargo/config.toml` builds SQLite without it
/// through `LIBSQLITE3_FLAGS`, which a variable of that name in the
/// environment replaces, so the build is checked here.
fn check_page_caches(option_used: impl Fn(&CStr) -> bool) -> Result<(), String> {
    if option_used(c"ENABLE_MEMORY_MANAGEMENT") {
        return Err(
            "the SQLite memory bound needs a page cache per connection, but SQLite \
                    was built with SQLITE_ENABLE_MEMORY_MANAGEMENT"
                .to_owned(),
        );
    }
    Ok(())
}

fn install() -> Result<(), String> {
    let mut base = std::mem::MaybeUninit::<ffi::sqlite3_mem_methods>::zeroed();
    // SAFETY: GETMALLOC fills the struct it is given; SQLite refuses it
    // once initialized, which the return code reports.
    let read = unsafe { ffi::sqlite3_config(ffi::SQLITE_CONFIG_GETMALLOC, base.as_mut_ptr()) };
    if read != ffi::SQLITE_OK {
        return Err(format!(
            "the SQLite memory bound could not be installed: SQLite was already in use ({read})"
        ));
    }
    // SAFETY: GETMALLOC succeeded and filled every field.
    let base = unsafe { base.assume_init() };
    if BASE.set(Base(base)).is_err() {
        return Err("the SQLite memory bound was installed twice".to_owned());
    }
    let wrapper = ffi::sqlite3_mem_methods {
        xMalloc: Some(x_malloc),
        xFree: Some(x_free),
        xRealloc: Some(x_realloc),
        xSize: Some(x_size),
        xRoundup: Some(x_roundup),
        xInit: Some(x_init),
        xShutdown: Some(x_shutdown),
        pAppData: std::ptr::null_mut(),
    };
    // SAFETY: SQLite copies the struct; it is not initialized yet, as the
    // GETMALLOC above showed.
    let set = unsafe { ffi::sqlite3_config(ffi::SQLITE_CONFIG_MALLOC, &raw const wrapper) };
    if set != ffi::SQLITE_OK {
        return Err(format!(
            "the SQLite memory bound could not be installed ({set})"
        ));
    }
    // SAFETY: initializing SQLite takes no arguments; it runs on a thread
    // that names no owner, so SQLite's own setup is charged to nobody.
    let initialized = unsafe { ffi::sqlite3_initialize() };
    if initialized != ffi::SQLITE_OK {
        return Err(format!("SQLite did not initialize ({initialized})"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
