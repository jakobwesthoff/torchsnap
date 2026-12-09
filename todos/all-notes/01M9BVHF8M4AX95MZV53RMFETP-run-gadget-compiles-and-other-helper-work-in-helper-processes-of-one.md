---
title: "Run gadget compiles and other helper work in helper processes of one generic kind"
kind: feature
component: gadget-host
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
helper reuses. Jakob decided every open question on 2026-12-09. The crate
restructure it waited for landed the same day (`torchsnap-base`,
`torchsnap-gadget-services`, no `torchsnap-core`); section 2 of the plan
still names the crates before it, so read `host-api`, `caps`, `console`
and `settings` as modules of those two crates.

## Decisions

- 2026-12-08, asqr rounds 277 and 279: switch the gadget compiler from
  Winch to Cranelift right after 0.17.0, together with this helper; each
  gets its own ADR. One generic interface for helper processes; compile
  and SQL are its first two users.
- 2026-12-09, asqr sessions 01M9D5C7GT, 01M9DA7K1X, 01M9DBBY9X and
  01M9DBKY5A: the plan below as v4. In short: each kind its own
  executable; no in-process compile fallback (a helper that does not start
  is a broken installation and fails the gadget's start with a reinstall
  text); no progress events until a helper needs them; the trait is
  `Helper`, identities are newtypes, `PROTOCOL` stays separate; `Killer`
  is in the generic part now; one compile helper per compile, at most
  `min(cores, 4)` at once; the SQL crate is `torchsnap-helper-sql`; step 0
  on the Mac goes first; no malloc-trim A/B.
- 2026-12-09: the Tauri updater of 0.16.0 keeps the execute bit of a
  second executable (section 2.3 of the plan).
- 2026-12-09, step 0 done on the Mac with Jakob's Developer ID: the
  installed 0.17.0 accepts an update with a nested helper, and Apple
  notarizes it (section 11 of the plan). Own executables stand.

The plan's earlier versions, the review ledger, the spike report and its
fixtures are in the rewrite logbook on mother:
`~/playground/2026_11_25_torchsnap-rewrite-linux/design/helper-process/`
(`plan-v3.md`, `review/ledger.md`, `assumptions.md`, `spike/`).

## Plan (v4, 2026-12-09)

v4 folds in Jakob's answers from the asqr sessions 01M9D5C7GT, 01M9DA7K1X, 01M9DBBY9X and 01M9DBKY5A (2026-12-09).

v2 was the plan for Jakob's round 279 (kept as `plan-v2.md`). v3 (kept as `plan-v3.md`) applied the adversarial review of 2026-12-09: four reviewers (Sonnet, Opus, Fable, Haiku), 35 findings, no disagreement left. The ledger is `review/ledger.md`; each change names its finding id in brackets. The spike of the same night (`assumptions.md`, marked [A1] to [A9]) is folded in. Nothing of this goes into 0.17; it starts after the crate restructure (decided 2026-12-09).

### 0. Summary

- **One interface for every helper kind.** The interface has three parts:
  1. A Rust trait `Helper` that one crate per kind implements.
  2. A generic crate `torchsnap-helper`. On the app side it provides `Supervisor<H>` (spawn, handshake, call, kill, close). On the helper side it provides `serve::<H>` (the frame loop, an exit when stdin closes, panic reporting).
  3. One table, `packaging/helpers.toml`. The build recipes, `tools/bundle-app`, `just sign-bundle`, `tools/verify-bundle`, `tools/update-rehearsal` and an architecture test all read it.

  Adding a kind means one crate (a library plus a bin of about five lines), one table row, one `CORE_FAMILY_LAYERS` row and the workspace member. The six leaf rules of the architecture test ban `torchsnap-*` with a short `may_use` list, so a helper crate needs no edit there [S2].
- **Every kind is its own executable** in `Contents/MacOS/torchsnap-helper-<name>` (decided 2026-12-09). It is signed with the hardened runtime and without entitlements, and it links only the dependencies of its kind. This matches the SQL decision of 2026-11-23 and makes the two kinds uniform. Step 0 checks on the Mac, first thing in the package, that the installed 0.17.0 accepts an update with such a nested executable. If it does not, the launch question goes back to Jakob, with the hidden mode of section 8 as the prepared escape hatch [F5].
- **A helper lives from `start` to `close`.** It may answer many calls in between and keep state across them; one request is in flight per helper. Compile starts one helper per compile. SQL starts one per gadget instance.
- **What stays per kind.** The generic part stays thin where the two users really differ:
  - lifetime (one compile vs. a whole gadget instance);
  - deadline arithmetic;
  - failure policy (compile fails that gadget's start; SQL traps and turns the gadget off);
  - concurrency (a limit on parallel compiles; one SQL helper per instance);
  - mapping errors to texts the user sees.

  The generic crate gives the mechanism; the caller decides the policy.
- **Compile helper.** The app sends the WASM bytes it has already read and hashed. The helper runs `Engine::precompile_component` and returns the serialized component in its answer. The app writes it into the `.cwasm` through the existing staging tempfile and rename, then maps it with `deserialize_file`. From the app's side a cold start is then a warm start: the measured warm idle is about 22 MB `phys_footprint` on the Mac and about 60 MB RSS on Linux. The cold compile peak of Cranelift (201 MB on the Mac) stays in the helper, which exits.
- **The app never compiles in its own process.** A compile helper that fails in any way, at start or during the call, fails that gadget's start (ADR 0012). A helper that does not start at all means a broken installation, and Settings says so: "Torchsnap could not start its compiler process. The installation is incomplete; please reinstall."
- **What the review simplified.** No `Log` frame and no parent watch: diagnostics travel on stderr, and a helper ends when its stdin closes [H6, O14, O2]. Quit does not kill a running compile; it waits as today [O8]. A few rare failures are named as deliberate gaps in section 8 instead of being handled [H4, O3].

### 1. Facts from the code (checked)

- **Engine and cache.** `WasmRuntime::with_limits` builds the only wasmtime `Config` (`crates/torchsnap-gadget-runtime/src/runtime/engine.rs`, lines 83-124: Winch, wide arithmetic, epoch interruption) and starts an `EpochTicker`. `CachedComponent::first_acquire` (`runtime/cached_component.rs`, lines 250-324) handles a cache miss in-process: compile, serialize, drop, write the tempfile, `persist`, `deserialize_file`. The cache name is `<blake3(wasm)>.<precompile_compatibility_hex>.cwasm`.
- **Parallel compiles.** One `WasmRuntime` per load (`crates/torchsnap-gadget-host/src/gadget_loader.rs`). One `CachedComponent` per bridge (`crates/torchsnap-gadget-runtime/src/bridge.rs`, line 871). The compile runs in `InstanceSlot::ensure_instance` (`bridge.rs`, line 387), each gadget on its own blocking thread, so they compile in parallel.
- **Quit during a compile.** The compile runs with the slot's `instance` mutex held. Quit and switch-off go through `disable_by` (`bridge.rs`, line 1394), which calls `take_instance` (line 483) and blocks on that mutex until the compile returns; `abort_start` (line 1349) only sets a flag [O8].
- **wasmtime 51.0.0.**
  - `Engine::precompile_component` returns `Vec<u8>` and publishes no code memory (`src/compile/code_builder.rs`, line 823).
  - `precompile_compatibility_hash` exists only with `cranelift` or `winch`. It hashes the compiler triple and flags, the tunables, the features, `wmemcheck` and `module_version` (lines 846-866).
  - `Config::new` sets `wasm_backtrace_details(Environment)` (`src/config.rs`, line 321), which reads `WASMTIME_BACKTRACE_DETAILS` into a tunable (lines 549-566). Tunables are part of the hash, so this variable changes the hex. No other environment read in wasmtime 51 or Cranelift reaches the hash (reviewer O checked the sources) [O16].
  - Deserialization checks compatibility again (`engine/serialization.rs`, `check_compatible`).
  - `Component` has no `deserialize_open_file`.
- **SQL seam.** `GuestDatabase` (`crates/torchsnap-storage/src/guest_sql/mod.rs`, line 408) is synchronous and owns a worker thread. It has `open`, `execute`, `execute_batch`, `begin`, `commit`, `rollback`, `end_dropped`, `query`, `vacuum`, `database_bytes`, `rollback_open_transaction` (lines 424-759) and `GuestSqlError::Abandoned { turned_off }`. The transaction methods came with the gadget API cut at 0.13 [O9].
- **Process code in the core family.** The command capability spawns and kills by process group (`crates/torchsnap-gadget-services/src/caps/command.rs` `process_group(0)`). `Command::spawn`, `status` and `output` are banned by clippy only in app, platform and ui; the ban's reason text ("process starts belong in the platform crate") applies to those crates. A core-family crate may spawn, as the command capability shows [H8].
- **Dropped results.** `let_underscore_must_use` is denied workspace-wide (`Cargo.toml`, line 40). The one sanctioned way to drop a result is `torchsnap_base::best_effort::discard`. `torchsnap-base` depends on tokio and `torchsnap-gadget-manifest` [O15].
- **Update verification.** The installed app checks a staged update with `codesign --verify --deep --strict -R=<its own designated requirement>` (`crates/torchsnap-platform/src/macos/bundle.rs`, lines 282-311; `MatchRunningApp` in `engine.rs`, line 140). The update rehearsal uses `AnyValid` instead, so a nested executable with another identifier was never tested against the real check [F5].
- **Packaging.** `tools/bundle-app` copies one binary. `tools/verify-bundle --signed` checks the `runtime` flag and the two entitlements of ADR 0017. `just sign-bundle` makes one `codesign` call; its comment says "Code added later is signed before the bundle, and `--deep` stays out of signing." `tools/list-bundled-gadgets` and `gadgets/bundled.toml` are the pattern for a table that the tools read. `tools/update-rehearsal` builds and signs its own bundles (lines 261-334) [F3].
- **Building.** `just/bundle.just` builds `-p torchsnap-app --bin torchsnap` (release on line 84, smoke on line 128; `bundle-smoke` runs on macOS only, line 114). `just start` runs `cargo run --package torchsnap-app --bin torchsnap`.
- **Architecture test.** `CORE_FAMILY_LAYERS` (`crates/torchsnap-architecture/tests/architecture/dependencies.rs`, line 632) fails until a new `torchsnap-*` crate has a row. The six leaf rules ban `torchsnap-*` except their `may_use` lists, so they need no edit for a new crate [S2]. `check-portable` covers gadget-runtime and storage for Linux and Windows.
- **Re-executing the test binary** is an existing test pattern: `crates/torchsnap-app/tests/crash_hook.rs`, `crates/torchsnap-storage/src/guest_sql/tests.rs` (line 1295). Both read only the exit status and stderr. libtest writes its own lines ("running 1 test") to stdout, which is the frame channel of a helper [S1].

### 2. The generic mechanism

#### 2.1 Crates

| Crate | Holds | May depend on |
|---|---|---|
| `crates/torchsnap-helper` (new, core family, above `torchsnap-base`) | `Helper`, wire frames, `Supervisor<H>` and `Killer` (app side), `serve::<H>` (helper side), `Program`, the `test-support` feature | `torchsnap-base`, std, serde, postcard plus serde_bytes (licence check first; postcard was already decided for SQL), libc on unix |
| `crates/torchsnap-helper-compile` (new) | Library: the kind `Compile`, its message types, `engine_config()` (the one wasmtime `Config` of the app and the helper), the plain function `compile` that turns WASM bytes into a serialized component, `CompileServer`. Bin `torchsnap-helper-compile`. | `torchsnap-helper`, `torchsnap-base`, wasmtime with the app's features listed exactly |
| `crates/torchsnap-helper-sql` (with the SQL work) | Library: the kind `Sql`, the `guest_sql` worker code, `SqlServer`. Bin `torchsnap-helper-sql`. | `torchsnap-helper`, `torchsnap-base`, rusqlite, `torchsnap-gadget-sql`, `torchsnap-gadget-manifest` |

- The app-side clients live with their users: `torchsnap-gadget-runtime` uses `Supervisor<Compile>` and `torchsnap-storage` uses `Supervisor<Sql>`. Each depends only on the library of its kind crate.
- The SQL crate is `torchsnap-helper-sql`. Jakob agreed on 2026-12-09 to rename it from the earlier decided `torchsnap-sql-helper`, so every helper crate shares the prefix.
- **Architecture rules.**
  - `torchsnap-helper` depends on `torchsnap-base` only among the `torchsnap-*` crates, so `best_effort::discard` stays the one exception to the dropped-result lint [O15].
  - A `torchsnap-helper-*` crate may use `torchsnap-helper`, `torchsnap-base` and the crates of its own row. It never uses `gpui*` or any other `torchsnap-*` crate (the architecture test bans them in every leaf rule except those named in its `may_use` list); the SQL kind also never uses wasmtime.
  - Through `torchsnap-base`, tokio is in the helpers' dependency graph, but no helper code uses it. The SQL todo's option A says the helper links "none of GPUI, wasmtime or tokio"; that becomes "uses none of" [O15].
  - A new test reads `packaging/helpers.toml` and fails when a `torchsnap-helper-*` crate with a bin has no row, or a row names no such crate.

#### 2.2 Rust API

```rust
// torchsnap-helper
pub trait Helper: 'static {
    /// Table row and executable suffix: `torchsnap-helper-<NAME>`.
    const NAME: &'static str;
    /// Bumped when the messages change. Sent first in `Hello`, outside
    /// `Identity`, so every app version can read it (see below).
    const PROTOCOL: u32;
    /// What both sides must agree on beyond the protocol: compile's
    /// `EngineHash`, SQL's `BuildId`. Compared for equality in the handshake.
    type Identity: Serialize + DeserializeOwned + PartialEq + Debug + Send;
    type Request: Serialize + DeserializeOwned + Send;
    type Answer: Serialize + DeserializeOwned + Send;
}

/// The helper writes these 8 bytes (the first one non-ASCII) before its
/// first frame. The Supervisor skips up to 4 KiB of other output before
/// them, and only before them: a re-executed test binary prints libtest's
/// own lines to stdout first. [S1]
const MAGIC: [u8; 8];

/// One frame on the wire: u32 LE length + postcard payload.
/// `Hello` is variant 0 with `protocol` first, frozen for every protocol
/// version, so an old app can always read a new helper's protocol. [O6]
enum Frame<H: Helper> {
    Hello { protocol: u32, identity: H::Identity },
    Request(H::Request),
    Answer(Result<H::Answer, Failure>),
}
pub struct Failure { pub code: u16, pub text: String } // `code` is the kind's own error enum

// App side
pub struct Program { /* path, args, env allowlist */ }
impl Program {
    /// `Contents/MacOS/torchsnap-helper-<H::NAME>` next to `current_exe()`;
    /// outside a bundle, next to the binary in `target/<profile>/` or one
    /// level up from `examples/`. Never `PATH`, never an env override in
    /// release builds. [F2: no `deps/` branch]
    pub fn bundled<H: Helper>() -> Option<Program>;
}
/// Given to each `start`, so every user sets its own values.
/// `hello` defaults to `HELLO_LIMIT` (10 s): a late Hello costs only
/// waiting, a false timeout costs a failed gadget start. Tests inject
/// smaller values. [O7, F7]
/// `max_frame` bounds every frame the helper sends: compile 256 MiB,
/// SQL about 16 MiB plus slack (sections 3 and 4).
pub struct Limits { pub hello: Duration, pub max_frame: u32, pub stderr_tail: usize }

pub struct Supervisor<H: Helper> { /* Arc<Mutex<Child>>, frame reader thread, stderr thread */ }
impl<H: Helper> Supervisor<H> {
    /// `stderr_line`, when given, gets each stderr line on the stderr
    /// thread, so it must not block long. The bounded tail is kept either
    /// way. Compile passes `None`; SQL passes the gadget console. [H6, O14]
    /// On any `StartError` the child is killed and reaped. [O7]
    pub fn start(
        program: &Program,
        expect: &H::Identity,
        limits: Limits,
        stderr_line: Option<Box<dyn FnMut(String) + Send>>,
    ) -> Result<Self, StartError>;
    /// One request in flight per helper; a helper may serve many calls
    /// between `start` and `close`. Kills and reaps at `deadline`.
    pub fn call(&mut self, request: &H::Request, deadline: Instant) -> Result<H::Answer, CallError>;
    /// The thread blocked in `call` holds `&mut self`, so no other thread
    /// can reach the Supervisor. The `Killer` shares only the `Child`.
    /// `Send + Sync`. It calls `Child::kill`, which is a no-op once the
    /// child was reaped, so a late kill never hits a reused pid. [O11]
    pub fn killer(&self) -> Killer;
    /// Close stdin, wait up to `wait`, then kill. Always reaps.
    pub fn close(self, wait: Duration) -> Ended;
}
/// Dropping a Supervisor kills and reaps the child, as `close(ZERO)`. [O12]
impl<H: Helper> Drop for Supervisor<H>;

pub enum StartError { Spawn(io::Error), HelloTimeout, Mismatch { protocol: u32, identity: String }, Exited(Ended) }
pub enum CallError { TimedOut(Ended), Killed(Ended), Crashed(Ended), Protocol(String, Ended), Failed(Failure) }
pub struct Ended { pub status: ExitStatus, pub stderr_tail: String }

// Helper side: the whole `main` of a helper bin
pub trait Serve<H: Helper> {
    fn identity(&self) -> H::Identity;
    /// `&mut self`: a long-lived helper keeps its state across requests.
    fn handle(&mut self, request: H::Request) -> Result<H::Answer, Failure>;
}
pub fn serve<H: Helper>(server: impl Serve<H>) -> ExitCode;
```

**Why `PROTOCOL` is not part of `Identity`.** `Hello` is frozen with the protocol number first, so every app version can read it. The shape of `Identity` belongs to the kind and may change with a protocol bump. The case that needs this: an update swaps the bundle while the old app still runs, and the old app then starts a new SQL helper. That has to come back as `Mismatch`, a version mismatch the caller can report, and not as a decode error.

**What `serve` does in every helper.** It writes `MAGIC` and `Hello`, then loops over requests, each followed by its answer. A thread reads stdin the whole time and hands requests over. On stdin EOF, a read error or a stdout write error the helper exits at once, also in the middle of `handle`. When the app dies, its end of the pipe closes, so the helper ends without a parent watch; the SQL todo's `getppid`/kqueue backstop is not needed [O2]. The one exception on macOS is a deliberate gap (section 8) [A5]. A panic writes to stderr and exits 101; the parent turns that into `Crashed`.

**What `Supervisor` does in every app.**
- It spawns with `env_clear()` plus a per-program allowlist, working directory `/`, and all three stdio streams piped: stdin carries requests, stdout carries frames, stderr goes to the sink and the tail. Pipes serve both kinds, also SQL, where the todo planned a socketpair [H3].
- One reader thread decodes frames from stdout into a `sync_channel(1)`; `call` loops on `recv_timeout` until the deadline. The reader ends when the receiver is dropped, on EOF or on the first decode error, so no thread outlives its Supervisor [H2]. A frame that arrives outside a call makes the next call return `Protocol` [O5]. Once `close` starts, the Supervisor stops parsing stdout: a re-executed test binary may print libtest's result line after the last frame [A9].
- A length over the `max_frame` of this `start` is refused before allocating. The helper's frames are untrusted.
- **How a call ends badly** [O13]:
  - EOF or a read error on stdout: wait for the child's exit until the call's deadline and report `Crashed` with its real status (so the text can say "signal 11"); at the deadline kill and report `TimedOut`.
  - A decode error or an oversized frame from a live helper: kill, reap, `Protocol`.
- Nothing calls the blocking `Child::wait` while holding the shared `Child` mutex, or a `Killer` would block until the child exits by itself. `close` and the wait above poll `try_wait` under a short lock, about every 5 ms [O11].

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
name = "compile"                      # = Helper::NAME
package = "torchsnap-helper-compile"  # cargo package; its bin is torchsnap-helper-<name>
identifier = "app.torchsnap.helper.compile"
```

The tools that read it:

- **`tools/list-helpers`.** New, written like `tools/list-bundled-gadgets`. It prints the names, the cargo arguments (`-p torchsnap-helper-compile --bin torchsnap-helper-compile`) or the executable names.
- **Builds.** `just bundle`, `bundle-smoke` and `start` build the app and every helper in **one** `cargo build`, so wasmtime's features unify and the engine hash matches:

  ```bash
  cargo build --release -p torchsnap-app --bin torchsnap $(tools/list-helpers --cargo-args)
  ```

  The same goes for the test recipes in `just/workspace.just` that need real binaries. `just start` builds first and then runs `target/debug/torchsnap`. `bundle-smoke` ends with `Contents/MacOS/torchsnap --check-helpers` [F2].
- **`tools/bundle-app --helpers <table> --helper-dir <target/profile>`.** Copies each helper to `Contents/MacOS/` with mode 0755. A helper that is missing fails the assembly.
- **`just sign-bundle`.** Signs the helpers first, then the app:

  ```bash
  codesign --force --options runtime $timestamp --identifier <identifier> --sign "$identity" Contents/MacOS/torchsnap-helper-<name>
  ```

  Helpers get no `--entitlements`. `--deep` stays out.
- **`tools/verify-bundle`.**
  - Per row: the helper is present, arm64 only, its `minos` equals `min-macos`, and `--check-paths` covers its strings.
  - With `--signed`, per helper: the `runtime` flag, an empty entitlement set, the identifier, and the same `TeamIdentifier` as the app.
  - With `--signed` it also runs `Contents/MacOS/torchsnap --check-helpers`, a hidden mode of the app next to `--verify-update` and checked before `single_instance::guard`. It starts each kind, compares the handshake, and runs the kind's self-check. Compile: build a 142-byte component with one export (`answer() -> 42`, the spike's `trivial.wasm`), map it with the app's `deserialize_file`, instantiate it and call the export. Only a call runs mapped code, so only this check fails when the app lost its entitlements; the empty component would prove loading only [A4]. SQL: open an in-memory database and run `select 1`. This covers the full signed path: the helper runs under the hardened runtime without entitlements, and the app maps the result with its own entitlements.
  - `--check-helpers` works in a `tempfile::tempdir()` like `verify_mode::check` (`crates/torchsnap-app/src/update/verify_mode.rs`, line 84), reads no settings or profile, removes the directory, and prints its failure reason [F6]. It runs three times per release (`just/release.just`, lines 313, 382, 410-412), once on the read-only DMG mount.
- **Update rehearsal.** `tools/update-rehearsal` builds the helpers, signs them before the app, and runs `--check-helpers` after the install [F3]. Step 0 adds the check it cannot make: a Developer-ID-signed bundle with a helper verified against the installed 0.17.0's designated requirement [F5].
- **Update archive.** `crates/torchsnap-updates/src/extract.rs` masks modes to 0755 and checks only the executable named in `Info.plist`, so helpers ship in `Torchsnap.app.tar.gz` without changes. The spike's unit test confirms it: an extra executable in `Contents/MacOS/` unpacks with mode 0755, and the staged bundle then passes `codesign --verify --deep --strict` (`bundle.rs`, line 283), which covers nested code [A6]. The Tauri updater of 0.16.0 keeps it too: tauri-plugin-updater 2.14.1 unpacks each entry with tar 0.4.46's `Entry::unpack` without `preserve_permissions`, which masks the mode to `0o777`. Checked on the Mac 2026-12-09 with that loop on an archive packed by `release-build`'s `tar` command: the helper unpacks as `-rwxr-xr-x` and runs (`spike/tauri-extract/`). One rehearsal from a real 0.16.x install stays before the first release with a helper.
- **Notarization.** The project has not notarized a nested executable yet. Do a dry run (`just bundle sign-bundle notarize-app` with credentials) before the release that ships it.
- **Linux.** No packaging. `Program::bundled` finds the helper next to `target/<profile>/torchsnap`, and the headless example finds it from `examples/`.
- **Windows.** The client compiles there (`check-portable`). `Supervisor` uses only `std::process`.
- **ADR 0024** gets an amendment: the bundle holds helper executables named by `packaging/helpers.toml`, signed inside out without entitlements.

#### 2.4 Adding a helper kind

1. Create a crate `crates/torchsnap-helper-<name>`: a library with a type that implements `Helper`, the messages, and a `Serve` implementation; a `[[bin]]` with the five-line `main`.
2. Add one row to `packaging/helpers.toml`, one row to `CORE_FAMILY_LAYERS`, and the workspace member. The leaf rules already ban it through `torchsnap-*`.
3. In the user crate, write `Supervisor::<Kind>::start(&Program::bundled::<Kind>()?, &identity, limits, sink)` and put the policy (deadlines, `max_frame`, failure handling) there.
4. Write tests with the `test-support` feature (2.6).

Build, bundle, sign, verify, the rehearsal and the release gate pick the kind up from the table.

#### 2.5 Where compile and SQL differ, so the generic part stays thin

| Concern | Compile | SQL | In the generic part |
|---|---|---|---|
| Lifetime | One helper per compile: start, one call, close | One helper per gadget instance: start at gadget start, many calls, close at instance end | `start` / `call` / `close`; `handle(&mut self)` keeps state between calls |
| Deadline | Whole compile, `COMPILE_LIMIT` (120 s) | `time_left` in the request; kill at deadline plus `GRACE` (250 ms) | `call(deadline)` kills at the deadline the caller computes |
| Kill from elsewhere | None. Quit or switch-off waits for a running compile, as today, now bounded by `COMPILE_LIMIT`. If the app dies, the helper ends on stdin EOF [O8]. | Turn-off, quit, given-up statement | `Killer` from `Supervisor::killer()` |
| Failure policy | Any failure, at start or during the call, fails that gadget's start (ADR 0012). A start failure shows the reinstall text in Settings. | Trap, gadget off, text shown in Settings (decided) | None: it returns `StartError` / `CallError`, the caller decides |
| Answer size | The whole compiled component in one `Answer`; `max_frame` 256 MiB | Answers up to 16 MiB; `max_frame` about 16 MiB plus slack | `Limits.max_frame`, set per `start` |
| Concurrency | Semaphore in `WasmRuntime`, `min(cores, 4)` (decided) | One helper per instance | None |
| Identity | `EngineHash`, the engine compatibility hex | `BuildId`, checked together with `PROTOCOL` for the update swap | `Identity` equality in `Hello` |
| Crash detail | Stderr tail into the `gadget.compile` record | Stderr lines into the gadget console (decided) | `Ended.stderr_tail`, optional stderr sink |
| Environment | Empty allowlist | `TMPDIR`, so SQLite's temp files land in the user's temp directory and not in `/var/tmp` [O18] | `Program`'s allowlist |
| Memory bounds | none for now | Per-owner allocator now, `hard_heap_limit` later | None |

The generic part does **not** contain: retries, pools of spare helpers (the SQL todo rejects them, and section 3 rejects a compile pool), user texts, log frames, progress messages or the deadline arithmetic.

#### 2.6 Test support

The `torchsnap-helper` `test-support` feature (dev-dependencies only, like the other crates' features) adds:
- `Program::test_binary(entry_test, env)`, which re-executes the running test binary with `--exact`. It passes `LLVM_PROFILE_FILE` through when set, so `just coverage` counts the helper side [O17];
- `serve_test_entry::<H>(server)` for the entry test. It calls `process::exit` right after `serve`, so libtest prints nothing after the last frame [O1].

Users of the mechanism then test the real process path without the real bin: gadget-runtime runs the real `CompileServer` in a re-executed test binary. The real bins are covered by integration tests in their own crate through `env!("CARGO_BIN_EXE_torchsnap-helper-compile")`.

### 3. The compile kind in detail

- **Messages.** `Identity = EngineHash(String)`, the engine compatibility hex. `Request = Compile { wasm: ByteBuf }`, capped at `MAX_WASM_BYTES` (64 MiB) plus slack. `Answer = CompileAnswer { compiled: ByteBuf }`, the whole serialized component. `Failure.code` is one of `Compile` (wasmtime's outer message, shown as "compile WASM component: …" like today's `CompileFailed::reason`), `Request` or `Internal`.
- **Answer size.** The spike's Cranelift outputs on the Mac are 4,899,448 bytes for the calculator (2,307,832 bytes of WASM) and 2,371,240 bytes for the dictionary (1,063,739 bytes of WASM), 2.1 and 2.2 times the input [A1]. At `MAX_WASM_BYTES` that ratio gives about 140 MiB, so the compile client starts its helper with `max_frame` 256 MiB.
- **The compile function.** Step 1 switches today's in-process path to `precompile_component`; `Component::new`, `serialize` and the explicit drop go away. Step 3 moves that code into `torchsnap-helper-compile` as the plain library function `compile`. `CompileServer` calls it in the helper, and the runtime's tests call it directly through `Compiler::InProcess`, so not every test spawns a process. It is the same code, not a second compile path.
- **Server.** Builds a bare `Engine::new(&engine_config())`, without the `EpochTicker`, and calls `compile`. The helper never reads the gadget source; it compiles exactly the bytes the cache name was hashed from.
- **App side.** `enum Compiler { Helper(Program), InProcess }` goes into `WasmRuntime::with_compiler`. `InProcess` exists only under `cfg(test)` and the `test-support` feature, so production code cannot select it; the app's loader passes `Helper`.

  `CachedComponent::first_acquire` on a miss:
  1. takes a semaphore permit and holds it until the compile returns [H5];
  2. `Supervisor::<Compile>::start(program, &own_hash, limits, None)` with `max_frame` 256 MiB;
  3. `call(Compile { wasm }, now + COMPILE_LIMIT)`;
  4. `close(2 s)`;
  5. writes `compiled` into the staging tempfile; a write error keeps today's context text, so a full disk does not read as a compiler crash [O4];
  6. `persist`, `deserialize_file`, prune, as today.

  `COMPILE_LIMIT` becomes a field of `GuestLimits`, so tests can inject it. The `gadget.compile` record gets the helper's start time, spawn to Hello [F7]; a production compile always runs in the helper, so no field names the compiler.
- **Failure rule.** Every helper failure, before or after the WASM is sent, is a failed start of that gadget (ADR 0012).
  - A `StartError` (the helper is missing, the spawn fails, the identity does not match, no `Hello` within `HELLO_LIMIT`) means a broken installation. Settings shows "Torchsnap could not start its compiler process. The installation is incomplete; please reinstall." A debug build run without its helper fails the same way; `just start` builds the helpers in the same cargo call (section 2.3).
  - A `CallError` fails the start as a compile failure does today, with "<name> could not be compiled: the compiler process ended unexpectedly (signal 11)" or "...: compiling took longer than 120 s".
  - In the release gate, `--check-helpers` turns any mismatch into a hard failure, so a build with drifted engine hashes cannot ship.
- **`engine_config()`** moves to `torchsnap-helper-compile`, and `WasmRuntime` uses it. It sets `wasm_backtrace_details(WasmBacktraceDetails::Disable)` explicitly, with a comment that the helper runs with a cleared environment, so the config must read nothing from it [O16]. The Cranelift switch is a change there plus the `cranelift` feature in that crate's `Cargo.toml`, after a licence check.
- **Concurrency.** One helper per compile (decided), bounded by the semaphore at `min(cores, 4)` (decided). Starting a helper that links wasmtime costs about 2.6 ms median, 3.8 ms max (spawn to first byte, release, Mac and Linux) [A8]; step 0 measures the first exec of a Developer-ID-signed one. A pool of long-lived compile helpers was considered and rejected: it is more code to save 2.6 ms per start, and a long-lived helper would keep Cranelift's peak memory. A batch helper would need a coordinator for lazy, per-slot compiles, and one hostile WASM would fail every gadget in its batch.

### 4. The SQL kind in this mechanism (later work package)

- `Request` covers the whole seam: `Migration`, `Open`, `Execute`, `ExecuteBatch`, `Query`, `Begin`, `Commit`, `Rollback`, `EndDropped`, `RollbackOpenTransaction`, `Vacuum`, `DatabaseBytes`, `Close` [O9]. The transaction state moves into the helper with the connection; the app keeps only the given-up flag. `Identity = BuildId(String)`; with `PROTOCOL` in `Hello` it catches a helper from a swapped bundle (2.2). `Failure.code` carries what the host downcasts today.
- One long-lived helper per gadget instance. `SqlServer::handle` keeps the connection and the transaction state across calls. `max_frame` is about 16 MiB plus slack, for answers up to 16 MiB.
- `GuestDatabase` holds a `Supervisor<Sql>` and a `Killer`, and keeps the decided policy: kill at deadline plus `GRACE`, then `Abandoned`; kill at turn-off; close all at quit with one shared 500 ms wait.
- The environment allowlist is `TMPDIR` [O18].
- What changes against the SQL todo: pipes instead of the socketpair [H3]; no `getppid`/kqueue backstop, as stdin EOF ends the helper [O2]; "links no tokio" becomes "uses no tokio" [O15]; the crate is `torchsnap-helper-sql`. Step 8 rewrites the todo's lines.
- What the generic part takes off that plan: step 1 (framing and codec), the start, handshake, kill and reap parts of step 3, and all of step 5 (packaging) apart from one table row. A very rough estimate is 600 to 800 fewer lines than its +2,500 / −900; the transaction half was missing from the todo's message list, so the estimate is loose [O9].

### 5. Security (todo `01KWH4J9BPTRAYF451YZD2145J`)

- **The cache's threat model does not change.** The app still runs `unsafe deserialize_file` on a predictable path. The compile helper is no integrity boundary, because no one can check the native code it emits.
- **The helper is the natural place for the MAC.** The app writes the compiled bytes at one point, so it can compute `blake3::Hasher::new_keyed` over them, store the tag, and verify it before `deserialize_file`. The key stays in the app process, so a keychain ACL bound to the signed app works and the helper never sees the key.
- **What the helper adds.** A compiler crash, hang or memory blow-up from a hostile WASM now ends a disposable process. Helpers run without entitlements and with a cleared environment; the hardened runtime ignores `DYLD_*`. The program path comes only from `current_exe()`. Frame sizes are capped.
- **Option c of that todo (no disk cache)** conflicts with the helper: without a file the app would have to take the code as bytes, which ADR 0017 rejected. Decide the two separately.

### 6. Test plan (test first)

- **`torchsnap-helper`, pure functions.** Frame round trip; a frame length over the cap is refused before allocating (a reader that announces 4 GiB); truncated and zero-length frames; up to 4 KiB of text before `MAGIC` is skipped, more fails, text after it fails [S1]; an undecodable `Hello` or another protocol gives `Mismatch` [O6]; `Program::bundled` over fake layouts (bundle, `target/<profile>`, `examples/`, missing); the stderr tail is bounded.
- **`torchsnap-helper`, processes.** A toy kind `Echo` inside the test module, run by re-executing the test binary:
  - handshake passes, and the first frame after `MAGIC` is a valid `Hello` [H1]; protocol or identity mismatch → `StartError::Mismatch`, child reaped;
  - several calls on one helper answer in order, and the helper keeps its state between them; stderr lines reach the sink;
  - a blocked helper → `TimedOut`, killed and reaped at an injected deadline, no zombie;
  - abort (not panic) → `Crashed` with the signal and the stderr tail [O1, O13];
  - garbage or a frame over the `max_frame` given to `start` → `Protocol`;
  - `Killer` from another thread during a blocked `call`; `Killer` after `close` does nothing [O11];
  - `close` waits, then kills; dropping a Supervisor kills and reaps [O12];
  - the helper exits when its stdin closes, also while `handle` blocks [O2];
  - the environment arrives cleared.

  No sleeps: the deadline is the only timer.
- **`torchsnap-helper-compile`.**
  - `compile` and `CompileServer` in-process: the identity equals the hex of `Engine::new(&engine_config())`; the answer for a fixture equals `precompile_component`'s output; invalid WASM gives the `Compile` failure text.
  - Integration tests with `CARGO_BIN_EXE_torchsnap-helper-compile`: the real bin answers; its identity equals the hex of `Engine::new(&engine_config())` [F4].
- **gadget-runtime.**
  - `WasmRuntime::new()`'s hex equals `Engine::new(&engine_config())`'s [F4].
  - `CachedComponent` with `Compiler::Helper(Program::test_binary(..))`:
    - a miss writes the `.cwasm` and the record carries the helper's start time;
    - a missing or mismatched helper fails the start with the reinstall text and writes no `.cwasm`;
    - a crash or timeout after sending fails the start with the `GadgetMessage` and writes no `.cwasm`;
    - a failed write of the staging file keeps today's context text [O4];
    - two concurrent first acquires each write their file.
  - The compile bound, in-process on the semaphore type: N+1 threads acquire, N pass, the last waits until one releases [O10].
- **Core and app.**
  - `gadget_loader_tests.rs`: the loader passes the `Compiler` on.
  - The hidden-mode dispatcher runs before the single-instance guard (`run_with(args)`, like `verify_mode`).
  - `--check-helpers` in-process against fake programs. The end-to-end run is `bundle-smoke` on the Mac; Linux has the crate's `CARGO_BIN_EXE` test [F2].
- **Tools (Python, `tools/tests/`).**
  - `test_list_helpers.py`: the table is checked like `bundled.toml`.
  - `test_bundle_app.py`: helpers are copied with 0755; a missing helper fails.
  - `test_verify_bundle.py`, macOS only and ad-hoc signed like the existing cases: a missing helper, the wrong architecture, wrong `minos`, a helper with entitlements, a helper without the `runtime` flag, and a `--check-helpers` stub that exits 1 all fail.
  - `test_bundle_recipe.py`: the app and the helpers are built in one cargo call.
- **Architecture.** The table and the crates agree, and the helper crates' bans hold.
- **Manual on the Mac before the release.**
  - `just bundle sign-bundle verify-signed`, then the notarization dry run.
  - A signed bundle on an empty profile as an ADR 0032 test instance shows a helper start time in the `gadget.compile` record of every gadget.

### 7. Steps and sizes

Each step is test first, and `just fullcycle` stays green. Step 0 goes first (decided).

| # | Step | Production lines | Test lines |
|---|---|---|---|
| 0 | Mac spike: a hardened-runtime helper without entitlements runs Cranelift `precompile_component`; size of the release helper bin (DMG growth: Cranelift is linked twice); spawn-to-Hello on the first and the second exec of the signed helper [F7]; a Developer-ID bundle with a helper passes the installed 0.17.0's update check (needs Jakob's signing identity) [F5] | throwaway | none |
| 1 | `CachedComponent`: delete `ResolvedCache`/`ReAcquire` (todo `01KWFZ4KKAQ7SPWNM2NCKET1GF`), switch the in-process path to `precompile_component` | −60 / +40 | +80 |
| 2 | `torchsnap-helper` with `test-support`; architecture rows and the ban glob; licence check of postcard and serde_bytes | below +450, not re-estimated | below +650, not re-estimated |
| 3 | `torchsnap-helper-compile`: the kind, `engine_config()` moved and pinned, the `compile` function, server, bin | +200 | +250 |
| 4 | gadget-runtime client: `Compiler`, semaphore, failure rule with the Settings text, record fields | below +180, not re-estimated | below +330, not re-estimated |
| 5 | Packaging: `helpers.toml`, `tools/list-helpers`, recipes, `bundle-app`, `sign-bundle`, `verify-bundle`, `update-rehearsal`; app `--check-helpers` | +260 (Python, just) / +90 (Rust) | +380 / +80 |
| 6 | Wiring: loader parameter, app adapter, headless example | +40 | +60 |
| 7 | Cranelift: `engine_config()`, the feature, licence check | +5 | +20 |
| 8 | Measurement (section 9); ADRs; `docs/development.md` (crate table, "Helper processes" with "Adding a helper kind", environment); READMEs; CHANGELOG `Changed`; todos, including the SQL todo's IPC, backstop and tokio lines | about +350 docs | none |

The v3 total was about 1,000 production lines of Rust, about 260 lines of Python and just, about 1,850 test lines and about 350 lines of docs: roughly 8 commits after 0.17.0. v4 removes the event channel from step 2, and from step 4 the rule that compiled in the app when the helper did not start, together with its tests. Those two steps and the totals are smaller by an amount not estimated yet. These are estimates.

**Todos.**
- `01M95CHXBRZ3BBQSEHGAC49RHP` (compile one at a time) stays open until the measurement is in; Jakob closes it then [H5].
- Rewrite `01M7Z8WH0599Y3F6FBFASW40BH` (SQL helper): steps 1, 3 and 5 are now the generic part; pipes, no backstop, "uses no tokio"; the crate is `torchsnap-helper-sql`.
- Add a note to `01KWH4J9BPTRAYF451YZD2145J`: the MAC is computed while the app writes the helper's answer.

**ADRs.**
1. "Run helper work in helper processes of one generic kind; compile gadget components in one". Amends 0017 (where the compile happens; the app keeps its entitlements) and 0024 (helper executables in the bundle, named by `helpers.toml`, signed inside out without entitlements). It records that a helper that fails to start fails the gadget start. The SQL ADR later amends this one.
2. "Compile gadgets with Cranelift". Amends 0017's "Winch is the compiler" and cites ADR 1 as the reason the cold peak stays out of the app.

Both ship in the same release, right after 0.17. They are two records because the SQL ADR will amend the first, and the compiler choice stands on its own.

### 8. Risks and deliberate gaps

**Risks.**
- **The installed 0.17.0 rejects an update with a nested helper.** Its check uses its own designated requirement (section 1). Step 0 tests it with a Developer-ID bundle. If it fails, the launch question goes back to Jakob, with the hidden mode below as the prepared option [F5].
- **Engine hashes drift between the separately linked binaries.** Mitigations: one cargo build per recipe; the pinned backtrace setting; `Identity` in `Hello`; a hard failure in `--check-helpers`, so it cannot ship. If it still happens at run time, every gadget that needs a compile fails its start with the reinstall text.
- **A broken installation stops every gadget that needs a compile.** A missing or unstartable helper is not worked around. Gadgets whose `.cwasm` is already cached still start, because a cache hit starts no helper.
- **The answer sits in app memory.** The app receives the whole compiled component before it writes the file: about 2.4 MB and 4.9 MB for the two measured gadgets, up to about 140 MiB for a WASM at `MAX_WASM_BYTES`. Up to four compiles run at once. The measurement (section 9) shows whether this moves the app's cold peak.
- **DMG size.** The app links Cranelift for the cache name's hash, so the compile helper is a second copy: 15.1 MB on disk, about 4.2 MB compressed, against 25.8 MB compressed for the 0.17.0 app binary (arm64, release) [A2]. The app's own growth from linking Cranelift is not measured yet. The escape hatch, if the size is unacceptable: the kind runs as a hidden mode of the app (`Program` = `current_exe` plus a flag, `serve::<Compile>` called from the app's mode dispatcher). The rest of the interface stays as it is.
- **First notarization of nested executables.** Dry run in step 5. The spike signed ad-hoc only [A1].
- **Single-instance ordering** of the hidden modes. Covered by a test.
- **Memory peak across the system.** Parallel Cranelift helpers add up; the semaphore bounds them, and the measurement checks it.
- **Process tests under nextest load.** Deadlines are injected.
- **Crash reports.** A helper crash writes a crash report named `torchsnap-helper-compile`, which can look like an app crash at first glance.

**Deliberate choices.**
- **No streaming in the protocol.** A call sends one request and gets one answer; nothing travels in between. The compile answer is 2 to 5 MB for the gadgets measured, which one frame carries. All users of the mechanism are in this workspace, and the app and its helpers ship in one bundle, so a helper that needs streaming later adds it with a protocol bump.

**Deliberate gaps.** Each is rare and not security-relevant, so the plan names it instead of handling it:
- **Leaked pipe ends on macOS.** Rust std on macOS creates pipes with `pipe()` and sets `CLOEXEC` in a second syscall (`sys/pipe/unix.rs`, lines 30-38); Linux uses `pipe2` [A5]. A command-capability spawn on another thread inside that window inherits the helper's pipe ends. Then a crash gives no EOF, and the app notices at the deadline and reports it like a timeout [H4]. And if the app dies, the helper sees no stdin EOF and lives until that command child exits. The spike recommends the kqueue parent watch for this; I leave it out: the window is two syscalls, it needs a command spawn at that moment plus an app death, and the orphan ends with that child. Worst case: an orphaned SQL helper inside a transaction keeps that gadget's database locked until then, and the gadget's statements fail with a busy error after a restart.
- **The request write is not covered by the deadline.** A helper that stops reading stdin hangs the call. That needs a helper bug; the stdin thread of `serve` reads all the time [O3].
- **Quit waits for a running compile** for up to `COMPILE_LIMIT`, as today [O8].

### 9. Measurement plan (reuses `design/engine-memory/scripts/` and `mac-scripts/`)

- **Builds.** Baseline: the main checkout at the 0.17.0 tag (Winch, in-process). Candidate: the branch (Cranelift, helper). For the compiler comparison, the branch with the throwaway `TORCHSNAP_ENGINE` patch applied to `engine_config()`. That patch must add `TORCHSNAP_ENGINE` to the compile helper's environment allowlist; otherwise the hashes differ and every gadget fails to start. Every run must show helper start times in the `gadget.compile` records.
- **Build scripts.** `mac-scripts/build.sh` and the Linux build add `$(tools/list-helpers --cargo-args)` to the cargo call that builds the example or the app, so `target/release/torchsnap-helper-compile` is found.
- **Harnesses.** Linux: `scripts/run.py app` and `headless`. Mac: `mac-scripts/run_mac.py`, headless only. 5 repetitions, the variant order alternating, a fresh profile per cold run.
- **Metrics.**
  - Mac: the app process's `phys_footprint` at 10, 30, 35, 40, 45, 60 and 90 s after all `.cwasm` exist, plus `phys_footprint_peak` from `footprint -p`, which is per process.
  - Linux: per-process `VmRSS`, `VmHWM` and `Pss_Anon` from `smaps_rollup`.
  - Do not use the peaks from `/usr/bin/time`: `ru_maxrss` includes the largest reaped descendant on Linux and macOS (the max, not the sum). The Mac footprint figure of `time -l` does not include descendants [A7].
  - Helper peaks: a 20 ms poller over the app's children (`pgrep -P`, then `/proc/<child>/status` `VmHWM` on Linux, `ps -o rss=` on the Mac). This is approximate; report the largest single helper and the largest sum at any one time.
  - Time until all gadgets are enabled (Linux log) or until all `.cwasm` exist (Mac); user CPU; the helper start times from the records; after ready, no helper process left and no zombie.
- **Acceptance.**
  - Mac cold idle is within 3 MB of warm (about 22 MB) and flat to 90 s.
  - Linux app cold idle RSS is within about 5 MB of warm (about 61 MB), with `Pss_Anon` close to 12 MB.
  - The app's cold peak is near its warm peak.
  - The cold time to all-enabled is reported. With Cranelift it is driven by compile time (1.05 s on the Mac, 2.8 s on mother); the helper's own cost should stay under 5 %.
  - The figures go into ADRs 1 and 2. Jakob makes one manual run on the signed bundle (`footprint` 60 s after a first start on an empty profile).

### 10. Questions for the asqr session (answered 2026-12-09)

Jakob answered the question on the smaller points ("defaults") with "with changes, see note". The note's changes are folded in above; every other default stands.

1. **Launch rule:** every kind its own executable (about 4.2 MB more per download), with the app-mode escape hatch only if the 0.17.0 update check rejects the helper? Answered "own": own executables. If step 0 shows that this does not work, the question goes back to Jakob.
2. **Table location:** `packaging/helpers.toml`, or `crates/helpers.toml` since Linux reads it too? `packaging/helpers.toml` (default stands).
3. **SQL crate name:** `torchsnap-helper-sql` instead of the decided `torchsnap-sql-helper`? Answered "rename": `torchsnap-helper-sql`.
4. **Compiling in the app when the helper fails:** only before the WASM was sent? Changed by the note: the app never compiles in its own process. Every helper failure, before or after the WASM is sent, fails that gadget's start, and a helper that does not start shows the reinstall text (section 3).
5. **Compile concurrency:** `min(cores, 4)`, tuned by measurement; todo `01M95CHX` (compile one at a time) is closed only after the measurement and with Jakob's OK? Answered "four": yes.
6. **`COMPILE_LIMIT`:** 120 s (default stands).
7. **Release gate:** `--check-helpers` in `verify-bundle --signed`, in `bundle-smoke` and in the rehearsal? Yes (default stands).
8. **Step 1:** fold todo `01KWFZ4K…` in as step 1? Yes (default stands).
9. **Step 0 on the Mac with Jakob's signing identity:** the update check of the installed 0.17.0 against a bundle with a helper, about ten minutes at the Mac. Answered "first": first thing of the package.
10. **Update from 0.16.x:** one rehearsal from a real 0.16.x install before the first release with a helper? Yes (default stands). The 0.16.0 updater's handling of the execute bit is already checked (section 2.3).
11. **Measure first ("trim"):** spend an hour on returning freed memory to the system after the compile (`malloc_zone_pressure_relief` on the Mac, `malloc_trim` on Linux) before building the helper? Answered "skip": straight to the helper.

For information, changes to decided points of the SQL todo (no answer needed unless Jakob objects): pipes instead of a socketpair; no `getppid`/kqueue backstop, with the macOS gap of section 8; "links no tokio" becomes "uses no tokio".

### 11. Assumptions

**Checked by the spike** (`assumptions.md`, 2026-12-09):
- [A1] A helper signed ad-hoc with `--options runtime` and no entitlements runs `Engine::new` (Cranelift) and `precompile_component` on the calculator and dictionary gadgets (946 ms and 473 ms on the Mac). A program with the app's entitlements maps and runs the result; one without them fails with `unable to make memory executable`.
- [A2] Sizes: see section 8, DMG size.
- [A3] The wasmtime features that move the hash are `threads`, `component-model-async` and `gc` (with a collector); `parallel-compilation`, `wmemcheck` and the runtime extras do not. Seven builds proved it; `stack-switching`, `debug`, `pulley` and a few more are untested. A mapper with extra features still loads the output, so the cache name is stricter than `deserialize_file`. The environment is settled: only `WASMTIME_BACKTRACE_DETAILS`, pinned [O16].
- [A4] The empty 8-byte component compiles and deserializes on both systems; it has no export to call.
- [A5] Pipes: atomic `CLOEXEC` on Linux, not on macOS (section 8, deliberate gaps). Read in the std source, not reproduced.
- [A6] `extract.rs` lets an extra executable through (section 2.3).
- [A7] rusage includes the largest reaped descendant (section 9).
- [A8] Start cost 2.6 ms median (section 3).
- [A9] libtest writes 16 bytes before the test body and about 100 after it, far below the 4 KiB skip.

**Checked by step 0** (Mac, macOS 27.0.1, Jakob's Developer ID, 2026-12-09; log `spike/logs/mac-step0.log`, script `spike/scripts/mac_step0.sh`). The test bundle was the released 0.17.0 plus the spike's compile helper (15.2 MB, minos 12.0), signed inside out like section 2.3:
- The installed 0.17.0's update check (`codesign --verify --deep --strict -R` with the running app's designated requirement) accepts the bundle with the helper, before and after notarization [F5].
- Apple notarized the bundle with the nested executable; the stapled ticket validates, Gatekeeper reports "Notarized Developer ID" [A1].
- The helper runs from the signed bundle under the hardened runtime without entitlements: its first run 491 ms, its second 11 ms. The first exec of a never-run binary costs about half a second once, so the first compile after each update pays it [F7].
- The check does not look at who signed nested code: the same bundle with the helper signed ad hoc passes too, since `-R` applies to the outer bundle and `--deep` checks only that nested signatures are valid. The update archive's own signature is checked before, so this is not a gap; `verify-bundle --signed` checks the helper's team itself (section 2.3).
- Not measured: a helper started with a quarantine flag. Exec'ing a quarantined helper from a terminal shows a Gatekeeper dialog, which matches neither real path (the updater's download, a Finder install that approves the app).

**Still open:**
- The app binary's growth from linking Cranelift [A2] (measurement, step 8).

#### Critical files for implementation
- /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs
- /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-gadget-runtime/src/runtime/engine.rs
- /home/jakob/Development/github/jakobwesthoff/torchsnap/tools/verify-bundle (with `tools/bundle-app`, `tools/update-rehearsal`, `just/bundle.just`, `just/sign.just`, `tools/list-bundled-gadgets` as the pattern for `tools/list-helpers`)
- /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-architecture/tests/architecture/dependencies.rs
- /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-app/src/main.rs (hidden modes; `src/update/verify_mode.rs` as the pattern) and /home/jakob/Development/github/jakobwesthoff/torchsnap/crates/torchsnap-storage/src/guest_sql/mod.rs (the second user's seam)

## Relations

- Relates to: [Run gadget SQL in a helper process so a statement can be stopped for good](01M7Z8WH0599Y3F6FBFASW40BH-run-gadget-sql-in-a-helper-process-so-a-statement-can-be-stopped-for.md), the second user of the mechanism
- Relates to: [Authenticate the compiled-component cache before unsafe deserialization](01KWH4J9BPTRAYF451YZD2145J-authenticate-the-compiled-component-cache-before-unsafe-deserialization.md), the MAC is computed over the helper's answer bytes
- Relates to: [The compile cache name hashes the engine's compatibility with DefaultHasher](01KWFZ4KKAQ7SPWNM2NCKET1GF-the-compile-cache-name-hashes-the-engines-compatibility-with.md), what step 1 left of its todo; the engine hash moves in step 3
- Relates to: [Compile the gadgets of a first start one at a time](01M95CHXBRZ3BBQSEHGAC49RHP-compile-the-gadgets-of-a-first-start-one-at-a-time.md), made unnecessary by this
- Relates to: [Decide whether a gadget view call does less work per keystroke](01M9BJ5A6PXFPAX6JFKJ1GKV4J-decide-whether-a-gadget-view-call-does-less-work-per-keystroke.md), option 3 (Cranelift)
