---
title: "Run gadget compiles and other helper work in helper processes of one generic kind"
kind: feature
component: gadget-host
status: needs-discussion
horizon: next
origin: discussion
tags: [memory, api-design, tooling, security]
---
# Run gadget compiles and other helper work in helper processes of one generic kind

A cold start (first launch, and presumably every update, as the bundled
gadgets are rebuilt and the compile cache is keyed by the WASM's BLAKE3)
compiles every gadget inside the app, and the compiler's heap stays in the
process until restart. Measured on 2026-12-08: on the Mac the app's
`phys_footprint` stays about 53 MB (Winch) or 64 MB (Cranelift) above the
warm idle of about 22 MB, flat for at least 90 s in 9 of 10 runs; on Linux
RSS stays near 200 MB against 60 MB warm. Cranelift's cold peak is 201 MB
footprint on the Mac against 114 MB with Winch. The plan below moves the
compile into a short-lived helper process and builds one generic helper
mechanism (build, package, ship, spawn, control, feedback) that the SQL
helper reuses. Nothing of this is decided in detail yet: Jakob wants to go
through it in an asqr session right after the 0.17.0 release.

## Decisions so far

- 2026-12-08, asqr rounds 277 and 279: switch the gadget compiler from
  Winch to Cranelift right after 0.17.0, together with this helper; each
  gets its own ADR. The numbers are in the todo on gadget view calls
  (option 3).
- 2026-12-08, asqr round 279: one generic interface for helper processes,
  covering building them, packaging and shipping them in the bundle,
  spawning, controlling and getting feedback; compile and SQL are the
  first two users. Jakob: "das fühlt sich so an, als wäre das quasi das
  Gleiche, was wir hier brauchen."
- 2026-12-08, asqr round 284 was cancelled by Jakob before answering: he
  did not want to discuss it before the release. Every question below is
  open.

## For the session after 0.17.0

Go through the plan with Jakob in an asqr session like round 284, one
question per open point, each with a recommendation. The questions and
the planner's defaults (section 10 of the plan has the full list):

1. Every helper kind its own executable `Contents/MacOS/torchsnap-helper-<name>`,
   signed without entitlements, with "the app runs the compile in a hidden
   mode of its own binary" only as the escape hatch if the DMG grows too
   much? [own executables; matches the SQL decision of 2026-11-23]
2. Table location: `packaging/helpers.toml`? [yes]
3. Rename the decided SQL crate `torchsnap-sql-helper` to
   `torchsnap-helper-sql` for the family? [rename]
4. Compile fallback in-process only before the WASM was sent? [yes]
5. Compile concurrency `min(cores, 4)`, tuned by measurement? [yes]
6. `COMPILE_LIMIT` 120 s? [yes; the longest compile today is 2.8 s with
   Cranelift on mother]
7. `verify-bundle --signed` runs `torchsnap --check-helpers` as release
   gate? [yes]
8. Generic `Log` frames into the gadget console? [yes]
9. Fold `CachedComponent`'s re-acquire todo in as step 1? [yes]
10. First a one-hour A/B of a malloc trim (`malloc_zone_pressure_relief`,
    `malloc_trim`) instead of the helper? [skip: a 20 MB block stayed in
    every run of the 2026-12-05 memory analysis, and it does nothing for
    Cranelift's peak]

The first version of the plan (compile helper only, run as a hidden mode of
the app binary, with its own reasons) and this version are in the rewrite
logbook on mother:
`~/playground/2026_11_25_torchsnap-rewrite-linux/design/helper-process/`
(`plan-v1-compile-only.md`, `plan.md`); the measurements in
`design/engine-memory/` (`results.md`, `mac-results.md`); the prepared but
cancelled asqr round in `asqr/make-283.py` (`helper` session).

## Plan (2026-12-08, planning agent, read-only; line numbers drift)

This replaces the plan I sent earlier. What changed: one generic helper mechanism is now the main option, and it covers building, packaging, shipping, spawning, controlling and reporting. Compile and SQL are its first two users. The Cranelift switch ships with the helper right after 0.17. Nothing of this goes into 0.17.

### 0. Summary

- **One interface for every helper kind.** The interface has three parts:
  1. A Rust trait `HelperKind` that one crate per kind implements.
  2. A generic crate `torchsnap-helper`. On the app side it provides `Supervisor<K>` (spawn, handshake, call, events, kill, close). On the helper side it provides `serve::<K>` (the frame loop, an exit when the parent goes away, panic reporting).
  3. One table, `packaging/helpers.toml`. The build recipes, `tools/bundle-app`, `just sign-bundle`, `tools/verify-bundle` and an architecture test all read it.

  Adding a kind means one crate (a library plus a bin of about five lines), one table row and one architecture row. Nothing else changes.
- **Every kind is its own executable** in `Contents/MacOS/torchsnap-helper-<name>`. It is signed with the hardened runtime and without entitlements, and it links only the dependencies of its kind. This matches the SQL decision of 2026-11-23 and makes the two kinds uniform.
- **What stays per kind.** The generic part stays thin where the two users really differ:
  - lifetime (one compile vs. a whole gadget instance);
  - deadline arithmetic;
  - failure policy (the compile may fall back to compiling in the app; SQL traps and turns the gadget off);
  - whether progress events exist (compile streams its output; SQL has none);
  - concurrency (a limit on parallel compiles; one SQL helper per instance);
  - mapping errors to texts the user sees.

  The generic crate gives the mechanism; the caller decides the policy.
- **Compile helper.** The app sends the WASM bytes it has already read and hashed. The helper runs `Engine::precompile_component` and streams the serialized component back as events. The app writes it into the `.cwasm` through the existing staging tempfile and rename, then maps it with `deserialize_file`. From the app's side a cold start is then a warm start: the measured warm idle is about 22 MB `phys_footprint` on the Mac and about 60 MB RSS on Linux. The cold compile peak of Cranelift (201 MB on the Mac) stays in the helper, which exits.

### 1. Facts from the code (checked)

- **Engine and cache.** `WasmRuntime::with_limits` builds the only wasmtime `Config` (`crates/torchsnap-gadget-runtime/src/runtime/engine.rs`, lines 83-124: Winch, wide arithmetic, epoch interruption) and starts an `EpochTicker`. `CachedComponent::first_acquire` (`runtime/cached_component.rs`, lines 250-324) handles a cache miss in-process: compile, serialize, drop, write the tempfile, `persist`, `deserialize_file`. The cache name is `<blake3(wasm)>.<precompile_compatibility_hex>.cwasm`.
- **Parallel compiles.** One `WasmRuntime` per load (`crates/torchsnap-core/src/gadget_loader.rs`, line 186). One `CachedComponent` per bridge (`bridge.rs`, line 871). The compile runs in `InstanceSlot::ensure_instance` (`bridge.rs`, line 387), each gadget on its own blocking thread, so they compile in parallel.
- **wasmtime 51.0.0.**
  - `Engine::precompile_component` returns `Vec<u8>` and publishes no code memory (`src/compile/code_builder.rs`, line 823).
  - `precompile_compatibility_hash` exists only with `cranelift` or `winch`. It hashes the compiler triple and flags, the tunables, the features, `wmemcheck` and `module_version` (lines 846-866).
  - Deserialization checks compatibility again (`engine/serialization.rs`, `check_compatible`).
  - `Component` has no `deserialize_open_file`.
- **SQL seam.** `GuestDatabase` (`crates/torchsnap-storage/src/guest_sql/mod.rs`, line 408) is synchronous and owns a worker thread. It has `open`, `execute`, `execute_batch`, `query`, `vacuum`, `database_bytes`, `rollback_open_transaction` and `GuestSqlError::Abandoned { turned_off }`.
- **Process code in the core family.** The command capability kills by process group (`crates/torchsnap-caps/src/command.rs`, line 1269, `process_group(0)`). `Command::spawn`, `status` and `output` are banned by clippy only in app, platform and ui. A core-family crate may spawn.
- **Packaging.** `tools/bundle-app` copies one binary. `tools/verify-bundle --signed` checks the `runtime` flag and the two entitlements of ADR 0017. `just sign-bundle` makes one `codesign` call; its comment says "Code added later is signed before the bundle, and `--deep` stays out of signing." `tools/list-bundled-gadgets` and `gadgets/bundled.toml` are the pattern for a table that the tools read.
- **Building.** `just/bundle.just` builds `-p torchsnap-app --bin torchsnap` (release on line 84, smoke on line 128). `just start` runs `cargo run --package torchsnap-app --bin torchsnap`.
- **Architecture test.** `CORE_FAMILY_LAYERS` (`crates/torchsnap-architecture/tests/architecture/dependencies.rs`, line 632) fails until a new `torchsnap-*` crate has a row and appears in the ban lists. `check-portable` covers gadget-runtime and storage for Linux and Windows.
- **Re-executing the test binary** is an existing test pattern: `crates/torchsnap-app/tests/crash_hook.rs`, `crates/torchsnap-storage/src/guest_sql/tests.rs` (line 1295).

### 2. The generic mechanism

#### 2.1 Crates

| Crate | Holds | May depend on |
|---|---|---|
| `crates/torchsnap-helper` (new, core family, bottom layer) | `HelperKind`, wire frames, `Supervisor<K>` (app side), `serve::<K>` (helper side), `Program`, the `test-support` feature | std, serde, postcard plus serde_bytes (licence check first; postcard was already decided for SQL), libc on unix |
| `crates/torchsnap-helper-compile` (new) | Library: the kind `Compile`, its message types, `engine_config()` (the one wasmtime `Config` of the app and the helper), `CompileServer`. Bin `torchsnap-helper-compile`. | `torchsnap-helper`, wasmtime with the app's features listed exactly |
| `crates/torchsnap-helper-sql` (with the SQL work) | Library: the kind `Sql`, the `guest_sql` worker code, `SqlServer`. Bin `torchsnap-helper-sql`. | `torchsnap-helper`, rusqlite, `torchsnap-gadget-sql` |

- The app-side clients live with their users: `torchsnap-gadget-runtime` uses `Supervisor<Compile>` and `torchsnap-storage` uses `Supervisor<Sql>`. Each depends only on the library of its kind crate.
- Jakob decided the crate name `torchsnap-sql-helper`. The family name `torchsnap-helper-sql` needs his OK (asqr question 3).
- **Architecture rules.**
  - `torchsnap-helper` depends on no `torchsnap-*` crate.
  - A `torchsnap-helper-*` crate may use `torchsnap-helper` and the crates of its own row only. It never uses `gpui*`, `tokio`, `torchsnap-core`, `-platform`, `-ui`, `-app`, `-gadget-runtime`, `-storage` or `-caps`.
  - A new test reads `packaging/helpers.toml` and fails when a `torchsnap-helper-*` crate with a bin has no row, or a row names no such crate.

#### 2.2 Rust API

```rust
// torchsnap-helper
pub trait HelperKind: 'static {
    /// Table row and executable suffix: `torchsnap-helper-<NAME>`.
    const NAME: &'static str;
    /// Bumped when the messages change.
    const PROTOCOL: u32;
    /// What both sides must agree on beyond the protocol, e.g. the engine's
    /// compatibility hex. Compared for equality in the handshake.
    type Identity: Serialize + DeserializeOwned + PartialEq + Debug + Send;
    type Request: Serialize + DeserializeOwned + Send;
    /// Progress and partial results during one request (compile: output
    /// chunks; SQL: `Never`).
    type Event: Serialize + DeserializeOwned + Send;
    type Answer: Serialize + DeserializeOwned + Send;
}

/// One frame on the wire: u32 LE length + postcard payload.
enum Frame<K: HelperKind> {
    Hello { protocol: u32, identity: K::Identity },
    Request(K::Request),
    Event(K::Event),
    Log { level: Level, text: String },           // generic feedback: goes to the caller's console handle
    Answer(Result<K::Answer, Failure>),
}
pub struct Failure { pub code: u16, pub text: String } // `code` is the kind's own error enum

// App side
pub struct Program { /* path, args, env allowlist */ }
impl Program {
    /// `Contents/MacOS/torchsnap-helper-<K::NAME>` next to `current_exe()`;
    /// outside a bundle, next to the binary in `target/<profile>/`, also
    /// from `deps/` and `examples/`. Never `PATH`, never an env override in
    /// release builds.
    pub fn bundled<K: HelperKind>() -> Option<Program>;
}
pub struct Limits { pub hello: Duration, pub max_frame: u32, pub stderr_tail: usize }

pub struct Supervisor<K: HelperKind> { /* Child, frame reader thread, stderr tail thread */ }
impl<K: HelperKind> Supervisor<K> {
    pub fn start(program: &Program, expect: &K::Identity, limits: Limits) -> Result<Self, StartError>;
    /// One request in flight at a time (true for both users). Kills and reaps
    /// at `deadline`.
    pub fn call(
        &mut self,
        request: &K::Request,
        deadline: Instant,
        on_event: impl FnMut(K::Event) -> io::Result<()>,
        on_log: impl FnMut(Level, String),
    ) -> Result<K::Answer, CallError>;
    /// `Send + Sync`: lets a turn-off or a quit kill the helper while another
    /// thread waits in `call`.
    pub fn killer(&self) -> Killer;
    /// Close stdin, wait up to `wait`, then kill. Always reaps.
    pub fn close(self, wait: Duration) -> Ended;
}
pub enum StartError { Spawn(io::Error), HelloTimeout, Mismatch { protocol: u32, identity: String }, Exited(Ended) }
pub enum CallError { TimedOut(Ended), Killed(Ended), Crashed(Ended), Protocol(String, Ended), Failed(Failure) }
pub struct Ended { pub status: ExitStatus, pub stderr_tail: String }

// Helper side: the whole `main` of a helper bin
pub trait Serve<K: HelperKind> {
    fn identity(&self) -> K::Identity;
    fn handle(&mut self, request: K::Request, out: &mut Feedback<K>) -> Result<K::Answer, Failure>;
}
pub fn serve<K: HelperKind>(server: impl Serve<K>) -> ExitCode;
// `Feedback<K>` has `event(K::Event)` and `log(Level, text)`.
```

What `serve` does in every helper: it writes `Hello` and loops over requests, each followed by events and an answer. It exits on stdin EOF. It watches the parent: a `getppid()` check on unix, and kqueue `NOTE_EXIT` on macOS where the SQL todo asks for it. A panic writes to stderr and exits 101; the parent turns that into `Crashed`.

What `Supervisor` does in every app:
- It spawns with `env_clear()` plus a per-program allowlist, working directory `/`, and all three stdio streams piped.
- A length over `max_frame` is refused before allocating. Any decode error counts as a dead helper, and the helper's frames are treated as untrusted.
- Frames have an explicit end, so nothing waits for EOF. That covers the descriptor race with concurrent spawns from the command capability that the SQL todo describes [unverified whether Rust std on macOS creates its pipes with atomic `CLOEXEC`].

A bin is five lines:

```rust
fn main() -> std::process::ExitCode {
    torchsnap_helper::serve(torchsnap_helper_compile::CompileServer::new())
}
```

#### 2.3 Building, packaging, shipping

**One table**, `packaging/helpers.toml`:

```toml
[[helper]]
name = "compile"                      # = HelperKind::NAME
package = "torchsnap-helper-compile"  # cargo package; its bin is torchsnap-helper-<name>
identifier = "app.torchsnap.helper.compile"
```

The tools that read it:

- **`tools/list-helpers`.** New, written like `tools/list-bundled-gadgets`. It prints the names, the cargo arguments (`-p torchsnap-helper-compile --bin torchsnap-helper-compile`) or the executable names.
- **Builds.** `just bundle`, `bundle-smoke` and `start` build the app and every helper in **one** `cargo build`, so wasmtime's features unify and the engine hash matches:

  ```bash
  cargo build --release -p torchsnap-app --bin torchsnap $(tools/list-helpers --cargo-args)
  ```

  The same goes for the test recipes in `just/workspace.just` that need real binaries. `just start` builds first and then runs `target/debug/torchsnap`.
- **`tools/bundle-app --helpers <table> --helper-dir <target/profile>`.** Copies each helper to `Contents/MacOS/` with mode 0755. A helper that is missing fails the assembly.
- **`just sign-bundle`.** Signs the helpers first, then the app:

  ```bash
  codesign --force --options runtime $timestamp --identifier <identifier> --sign "$identity" Contents/MacOS/torchsnap-helper-<name>
  ```

  Helpers get no `--entitlements`. `--deep` stays out.
- **`tools/verify-bundle`.**
  - Per row: the helper is present, arm64 only, its `minos` equals `min-macos`, and `--check-paths` covers its strings.
  - With `--signed`, per helper: the `runtime` flag, an empty entitlement set, the identifier, and the same `TeamIdentifier` as the app.
  - With `--signed` it also runs `Contents/MacOS/torchsnap --check-helpers`, a hidden mode of the app next to `--verify-update` and checked before `single_instance::guard`. It starts each kind, compares the handshake, and runs the kind's self-check. Compile: build the empty component (8 bytes, `\0asm\x0d\0\x01\0`, [unverified that wasmtime 51 accepts it; otherwise a tiny embedded fixture]) and map it with the app's `deserialize_file`. SQL: open an in-memory database and run `select 1`. This covers the full signed path: the helper runs under the hardened runtime without entitlements, and the app maps the result with its own entitlements.
- **Update archive.** `crates/torchsnap-updates/src/extract.rs` masks modes to 0755 and checks only the executable named in `Info.plist`, so helpers ship in `Torchsnap.app.tar.gz` without changes [read in the code, not tried].
- **Notarization.** The project has not notarized a nested executable yet. Do a dry run (`just bundle sign-bundle notarize-app` with credentials) before the release that ships it.
- **Linux.** No packaging. `Program::bundled` finds the helper next to `target/<profile>/torchsnap`, and the headless example finds it from `examples/`.
- **Windows.** The client compiles there (`check-portable`). `Supervisor` uses only `std::process`. The parent watch is `cfg(unix)`.
- **ADR 0024** gets an amendment: the bundle holds helper executables named by `packaging/helpers.toml`, signed inside out without entitlements.

#### 2.4 Adding a helper kind

1. Create a crate `crates/torchsnap-helper-<name>`: a library with a type that implements `HelperKind`, the messages, and a `Serve` implementation; a `[[bin]]` with the five-line `main`.
2. Add one row to `packaging/helpers.toml`, one row to `CORE_FAMILY_LAYERS`, and the workspace member.
3. In the user crate, write `Supervisor::<Kind>::start(&Program::bundled::<Kind>()?, &identity, limits)` and put the policy (deadlines, failure handling) there.
4. Write tests with the `test-support` feature (2.6).

Build, bundle, sign, verify and the release gate pick the kind up from the table.

#### 2.5 Where compile and SQL differ, so the generic part stays thin

| Concern | Compile | SQL | In the generic part |
|---|---|---|---|
| Lifetime | Start, one call, close | Start at gadget start, many calls, close at instance end | `start` / `call` / `close`, nothing more |
| Deadline | Whole compile, `COMPILE_LIMIT` (proposal 120 s) | `time_left` in the request; kill at deadline plus `GRACE` (250 ms) | `call(deadline)` kills at the deadline the caller computes |
| Kill from elsewhere | Quit only | Turn-off, quit, given-up statement | `Killer` |
| Failure policy | Before the WASM is sent: fall back in-process with a `Warn`. After: failed start (ADR 0012), no fallback. | Trap, gadget off, text shown in Settings (decided). No fallback. | None: it returns `StartError` / `CallError`, the caller decides |
| Progress and results | `Event::Chunk` (≤1 MiB), streamed into the staging file | No events; answers up to 16 MiB in `Answer` | The generic `Event` channel; `Never` for SQL |
| Concurrency | Semaphore in `WasmRuntime`, proposal `min(cores, 4)` | One helper per instance | None |
| Identity | Engine compatibility hex | Protocol plus build id (update swap) | `Identity` equality in `Hello` |
| Crash detail | Stderr tail into the `gadget.compile` record | Stderr into the gadget console (decided) | `Ended.stderr_tail`, `Log` frames |
| Memory bounds | none for now | Per-owner allocator now, `hard_heap_limit` later | None |

`serve` gives every kind the parent watch, because it costs almost nothing.

The generic part does **not** contain: retries, pools of spare helpers (the SQL todo rejects them), fallbacks, user texts, or the deadline arithmetic.

#### 2.6 Test support

The `torchsnap-helper` `test-support` feature (dev-dependencies only, like the other crates' features) adds:
- `Program::test_binary(entry_test, env)`, which re-executes the running test binary with `--exact`;
- `serve_test_entry::<K>(server)` for the entry test.

Users of the mechanism then test the real process path without the real bin: gadget-runtime runs the real `CompileServer` in a re-executed test binary. The real bins are covered by integration tests in their own crate through `env!("CARGO_BIN_EXE_torchsnap-helper-compile")`.

### 3. The compile kind in detail

- **Messages.** `Identity = String` (the engine hex). `Request = Compile { wasm: ByteBuf }`, capped at `MAX_WASM_BYTES` (64 MiB) plus slack. `Event = Chunk(ByteBuf)`. `Answer = Compiled { total: u64 }`. `Failure.code` is one of `Compile` (wasmtime's outer message, shown as "compile WASM component: …" like today's `CompileFailed::reason`), `Request` or `Internal`.
- **Server.** Builds a bare `Engine::new(&engine_config())`, without the `EpochTicker`, and calls `precompile_component`. The helper never reads the gadget source; it compiles exactly the bytes the cache name was hashed from.
- **App side.** `enum Compiler { InProcess, Helper(Program) }` goes into `WasmRuntime::with_compiler`; `new()` keeps `InProcess`. `InProcess` is also the production fallback, so it is no test-only variant.

  `CachedComponent::first_acquire` on a miss:
  1. takes a semaphore permit;
  2. `Supervisor::<Compile>::start(program, &own_hex, limits)`;
  3. `call(Compile{wasm}, now + COMPILE_LIMIT, |Chunk| staging.write_all, |log| console)`;
  4. checks `total` against the bytes written;
  5. `close(2 s)`;
  6. `persist`, `deserialize_file`, prune, as today.

  `COMPILE_LIMIT` becomes a field of `GuestLimits`, so tests can inject it. The `gadget.compile` record gets the field `compiler` = `helper` | `in-process` | `in-process (helper unavailable)`.
- **Fallback rule.** On `StartError` (spawn failed, mismatch, no `Hello`) the app compiles in its own process and writes a `Warn` record. No WASM has been sent at that point, so the WASM cannot be the cause. Typical causes are a debug build without the helper, or an update swap that put a new helper next to an old app. On a `CallError` the start fails as a compile failure does today, with "<name> could not be compiled: the compiler process ended unexpectedly (signal 11)" or "...: compiling took longer than 120 s". Running the same bytes in the app could crash or hang it. In the release gate, `--check-helpers` turns any mismatch into a hard failure, so a build with drifted engine hashes cannot ship.
- **The in-process path** switches to `precompile_component` too. `Component::new`, `serialize` and the explicit drop go away.
- **`engine_config()`** moves to `torchsnap-helper-compile`, and `WasmRuntime` uses it. The Cranelift switch is a change there plus the `cranelift` feature in that crate's `Cargo.toml`, after a licence check.
- **Concurrency.** One helper per miss, bounded by the semaphore. Starting a helper costs about 1.4 ms (the SQL todo's stand-in). A batch helper would need a coordinator for lazy, per-slot compiles, and one hostile WASM would fail every gadget in its batch.

### 4. The SQL kind in this mechanism (later work package)

- `Request` takes the SQL todo's messages: `Migration`, `Open`, `Execute`, `Query`, `Vacuum`, `DatabaseBytes`, `Close`. `Event = Never`. `Identity` = build id. `Failure.code` carries what the host downcasts today.
- `GuestDatabase` holds a `Supervisor<Sql>` and a `Killer`, and keeps the decided policy: kill at deadline plus `GRACE`, then `Abandoned`; kill at turn-off; close all at quit with one shared 500 ms wait.
- What the generic part takes off that plan: step 1 (framing and codec), the start, handshake, kill and reap parts of step 3, and all of step 5 (packaging) apart from one table row. A rough estimate is 600 to 800 fewer lines than its +2,500 / −900.

### 5. Security (todo `01KWH4J9BPTRAYF451YZD2145J`)

- **The cache's threat model does not change.** The app still runs `unsafe deserialize_file` on a predictable path. The compile helper is no integrity boundary, because no one can check the native code it emits.
- **The helper is the natural place for the MAC.** The app writes the stream at one point, so it can compute `blake3::Hasher::new_keyed` over the chunks, store the tag, and verify it before `deserialize_file`. The key stays in the app process, so a keychain ACL bound to the signed app works and the helper never sees the key.
- **What the helper adds.** A compiler crash, hang or memory blow-up from a hostile WASM now ends a disposable process. Helpers run without entitlements and with a cleared environment; the hardened runtime ignores `DYLD_*`. The program path comes only from `current_exe()`. Frame sizes are capped.
- **Option c of that todo (no disk cache)** conflicts with the helper: without a file the app would have to take the code as bytes, which ADR 0017 rejected. Decide the two separately.

### 6. Test plan (test first)

- **`torchsnap-helper`, pure functions.** Frame round trip; a frame length over the cap is refused before allocating (a reader that announces 4 GiB); truncated and zero-length frames; `Program::bundled` over fake layouts (bundle, `target/<profile>`, `deps/`, `examples/`, missing); the stderr tail is bounded.
- **`torchsnap-helper`, processes.** A toy kind `Echo` inside the test module, run by re-executing the test binary:
  - handshake passes; protocol or identity mismatch → `StartError::Mismatch`;
  - answers, events in order, `Log` frames reach `on_log`;
  - a blocked helper → `TimedOut`, killed and reaped at an injected deadline, no zombie;
  - abort → `Crashed` with the signal and the stderr tail;
  - garbage or an oversized frame → `Protocol`;
  - `Killer` from another thread during a blocked `call`;
  - `close` waits, then kills;
  - the helper exits when its stdin closes;
  - the environment arrives cleared.

  No sleeps: the deadline is the only timer.
- **`torchsnap-helper-compile`.**
  - `CompileServer` in-process: the identity equals the hex of `engine_config()`; the chunks of a fixture put together equal `precompile_component`; invalid WASM gives the `Compile` failure text.
  - Integration tests with `CARGO_BIN_EXE_torchsnap-helper-compile`: the real bin answers; its identity equals `WasmRuntime::new()`'s hex.
- **gadget-runtime.** `CachedComponent` with `Compiler::Helper(Program::test_binary(..))`:
  - a miss writes the `.cwasm` and the record says `compiler=helper`;
  - an unavailable or mismatched helper falls back with a `Warn`;
  - a crash or timeout after sending fails the start with the `GadgetMessage`, writes no `.cwasm`, and does not fall back;
  - short output (`total` ≠ bytes written) fails the start;
  - two concurrent first acquires each write their file;
  - no more than N helpers run at once (a fake blocks until the test releases it).
- **Core and app.**
  - `gadget_loader_tests.rs`: the loader passes the `Compiler` on.
  - The hidden-mode dispatcher runs before the single-instance guard (`run_with(args)`, like `verify_mode`).
  - `--check-helpers` in-process against fake programs, and end to end with `CARGO_BIN_EXE_torchsnap`.
- **Tools (Python, `tools/tests/`).**
  - `test_list_helpers.py`: the table is checked like `bundled.toml`.
  - `test_bundle_app.py`: helpers are copied with 0755; a missing helper fails.
  - `test_verify_bundle.py`, macOS only and ad-hoc signed like the existing cases: a missing helper, the wrong architecture, wrong `minos`, a helper with entitlements, a helper without the `runtime` flag, and a `--check-helpers` stub that exits 1 all fail.
  - `test_bundle_recipe.py`: the app and the helpers are built in one cargo call.
- **Architecture.** The table and the crates agree, and the helper crates' bans hold.
- **Manual on the Mac before the release.**
  - `just bundle sign-bundle verify-signed`, then the notarization dry run.
  - A signed bundle on an empty profile as an ADR 0032 test instance shows `compiler=helper` for every gadget.
  - `just rehearse-update` with a changed engine shows the fallback after the swap.

### 7. Steps and sizes

Each step is test first, and `just fullcycle` stays green.

| # | Step | Production lines | Test lines |
|---|---|---|---|
| 0 | Mac spike: a hardened-runtime helper without entitlements runs Cranelift `precompile_component` [unverified until then]; size of the release helper bin (DMG growth: Cranelift is linked twice) | throwaway | – |
| 1 | `CachedComponent`: delete `ResolvedCache`/`ReAcquire` (todo `01KWFZ4KKAQ7SPWNM2NCKET1GF`), switch the in-process path to `precompile_component` | −60 / +40 | +80 |
| 2 | `torchsnap-helper` with `test-support`; architecture rows; licence check of postcard and serde_bytes | +450 | +600 |
| 3 | `torchsnap-helper-compile`: the kind, `engine_config()` moved, server, bin | +200 | +250 |
| 4 | gadget-runtime client: `Compiler`, semaphore, fallback rule, record fields | +180 | +350 |
| 5 | Packaging: `helpers.toml`, `tools/list-helpers`, recipes, `bundle-app`, `sign-bundle`, `verify-bundle`; app `--check-helpers` | +230 (Python, just) / +90 (Rust) | +350 / +120 |
| 6 | Wiring: loader parameter, app adapter, headless example | +40 | +60 |
| 7 | Cranelift: `engine_config()`, the feature, licence check | +5 | +20 |
| 8 | Measurement (section 9); ADRs; `docs/development.md` (crate table, "Helper processes" with "Adding a helper kind", environment); READMEs; CHANGELOG `Changed`; todos | about +350 docs | – |

The total is about 1,000 production lines of Rust, about 230 lines of Python and just, about 1,830 test lines and about 350 lines of docs: roughly 8 commits after 0.17.0.

**Todos.**
- Delete `01M95CHXBRZ3BBQSEHGAC49RHP` (compile one at a time): the heap no longer lands in the app, and the semaphore bounds the peak across the system.
- Rewrite `01M7Z8WH0599Y3F6FBFASW40BH` (SQL helper): steps 1, 3 and 5 are now the generic part; the crate is `torchsnap-helper-sql` if Jakob agrees.
- Add a note to `01KWH4J9BPTRAYF451YZD2145J`: the MAC is computed while the helper's stream is written.

**ADRs.**
1. "Run helper work in helper processes of one generic kind; compile gadget components in one". Amends 0017 (where the compile happens; the app keeps its entitlements) and 0024 (helper executables in the bundle, named by `helpers.toml`, signed inside out without entitlements). The SQL ADR later amends this one.
2. "Compile gadgets with Cranelift". Amends 0017's "Winch is the compiler" and cites ADR 1 as the reason the cold peak stays out of the app.

Both ship in the same release, right after 0.17. They are two records because the SQL ADR will amend the first, and the compiler choice stands on its own.

### 8. Risks

- **Engine hashes drift between the separately linked binaries.** Mitigations: one cargo build per recipe; `Identity` in `Hello`; a `Warn` record and the in-process fallback at run time; a hard failure in `--check-helpers`, so it cannot ship.
- **The in-process fallback with Cranelift** brings the cold peak back into the app for that session. It happens only when the helper is unavailable, and it is logged.
- **DMG size.** The app links Cranelift for the cache name's hash and for the fallback, so the compile helper is a second copy [size unmeasured, step 0]. The escape hatch, if the size is unacceptable: the kind runs as a hidden mode of the app (`Program` = `current_exe` plus a flag, `serve::<Compile>` called from the app's mode dispatcher). The rest of the interface stays as it is.
- **First notarization of nested executables.** Dry run in step 5.
- **Single-instance ordering** of the hidden modes. Covered by a test.
- **Descriptor inheritance** from concurrent command spawns. Framing does not depend on EOF.
- **Memory peak across the system.** Parallel Cranelift helpers add up; the semaphore bounds them, and the measurement checks it.
- **Process tests under nextest load.** Deadlines are injected.
- **Crash reports.** A helper crash writes a crash report named `torchsnap-helper-compile`, which can look like an app crash at first glance.

### 9. Measurement plan (reuses `design/engine-memory/scripts/` and `mac-scripts/`)

- **Builds.** Baseline: the main checkout at the 0.17.0 tag (Winch, in-process). Candidate: the branch (Cranelift, helper). For the compiler comparison, the branch with the throwaway `TORCHSNAP_ENGINE` patch applied to `engine_config()`. That patch must add `TORCHSNAP_ENGINE` to the compile helper's environment allowlist; otherwise the hashes differ and the run measures the fallback. Every run must confirm `compiler=helper` in the log or the records.
- **Build scripts.** `mac-scripts/build.sh` and the Linux build add `$(tools/list-helpers --cargo-args)` to the cargo call that builds the example or the app, so `target/release/torchsnap-helper-compile` is found.
- **Harnesses.** Linux: `scripts/run.py app` and `headless`. Mac: `mac-scripts/run_mac.py`, headless only. 5 repetitions, the variant order alternating, a fresh profile per cold run.
- **Metrics.**
  - Mac: the app process's `phys_footprint` at 10, 30, 35, 40, 45, 60 and 90 s after all `.cwasm` exist, plus `phys_footprint_peak` from `footprint -p`, which is per process.
  - Linux: per-process `VmRSS`, `VmHWM` and `Pss_Anon` from `smaps_rollup`.
  - Do not use the peaks from `/usr/bin/time -l`: the rusage of the waited child may include the reaped helpers [likely on Linux, unverified on macOS].
  - Helper peaks: a 20 ms poller over the app's children (`pgrep -P`, then `/proc/<child>/status` `VmHWM` on Linux, `ps -o rss=` on the Mac). This is approximate; report the largest single helper and the largest sum at any one time.
  - Time until all gadgets are enabled (Linux log) or until all `.cwasm` exist (Mac); user CPU; after ready, no helper process left and no zombie.
- **Acceptance.**
  - Mac cold idle is within 3 MB of warm (about 22 MB) and flat to 90 s.
  - Linux app cold idle RSS is within about 5 MB of warm (about 61 MB), with `Pss_Anon` close to 12 MB.
  - The app's cold peak is near its warm peak.
  - The cold time to all-enabled is reported. With Cranelift it is driven by compile time (1.05 s on the Mac, 2.8 s on mother); the helper's own cost should stay under 5 %.
  - The figures go into ADRs 1 and 2. Jakob makes one manual run on the signed bundle (`footprint` 60 s after a first start on an empty profile).

### 10. Questions for the asqr session (defaults in brackets)

1. **Launch rule:** every kind its own executable, with the app-mode escape hatch only if the DMG size is unacceptable? [yes]
2. **Table location:** `packaging/helpers.toml`, or `crates/helpers.toml` since Linux reads it too? [`packaging/helpers.toml`]
3. **SQL crate name:** `torchsnap-helper-sql` instead of the decided `torchsnap-sql-helper`? [rename, for the family]
4. **Compile fallback:** only before the WASM was sent? [yes]
5. **Compile concurrency:** `min(cores, 4)`, tuned by measurement? [yes]
6. **`COMPILE_LIMIT`:** [120 s]
7. **Release gate:** `--check-helpers` in `verify-bundle --signed`? [yes]
8. **Generic `Log` frames:** in the protocol, for structured feedback into the gadget console? [yes]
9. **Step 1:** fold todo `01KWFZ4K…` in as step 1? [yes]

### 11. Assumptions not verified in the code

- A hardened-runtime helper without entitlements can run `Engine::new` plus `precompile_component`.
- Which wasmtime cargo features affect `precompile_compatibility_hash` across separately linked binaries.
- Rust std on macOS creates its pipes with atomic `CLOEXEC`.
- The empty component compiles and deserializes with wasmtime 51.
- `extract.rs` lets the helpers through an update unchanged (read, not tried).
- `/usr/bin/time -l` and `wait4` include the peaks of reaped helpers.
- The size of the release helper bin with Cranelift.
- The start costs (1.4 ms, 1.9 MiB) come from the SQL todo's std-only stand-in, not from a signed helper that links wasmtime.

#### Critical Files for Implementation
- /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs
- /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-gadget-runtime/src/runtime/engine.rs
- /home/jakob/Development/github/jakobwesthoff/torchsnap/tools/verify-bundle (with `tools/bundle-app`, `just/bundle.just`, `just/sign.just`, `tools/list-bundled-gadgets` as the pattern for `tools/list-helpers`)
- /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-architecture/tests/architecture/dependencies.rs
- /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-app/src/main.rs (hidden modes; `src/update/verify_mode.rs` as the pattern) and /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-storage/src/guest_sql/mod.rs (the second user's seam)

## Relations

- Relates to: [Run gadget SQL in a helper process so a statement can be stopped for good](01M7Z8WH0599Y3F6FBFASW40BH-run-gadget-sql-in-a-helper-process-so-a-statement-can-be-stopped-for.md), the second user of the mechanism
- Relates to: [Authenticate the compiled-component cache before unsafe deserialization](01KWH4J9BPTRAYF451YZD2145J-authenticate-the-compiled-component-cache-before-unsafe-deserialization.md), the MAC would be computed while the helper's stream is written
- Relates to: [CachedComponent re-acquire trusts a cache file that can vanish or go stale](01KWFZ4KKAQ7SPWNM2NCKET1GF-cachedcomponent-re-acquire-trusts-a-cache-file-that-can-vanish-or-go.md), step 1 of the plan
- Relates to: [Compile the gadgets of a first start one at a time](01M95CHXBRZ3BBQSEHGAC49RHP-compile-the-gadgets-of-a-first-start-one-at-a-time.md), made unnecessary by this
- Relates to: [Decide whether a gadget view call does less work per keystroke](01M9BJ5A6PXFPAX6JFKJ1GKV4J-decide-whether-a-gadget-view-call-does-less-work-per-keystroke.md), option 3 (Cranelift)
