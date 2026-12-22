# Gadget Architecture Overview

Torchsnap gadgets are sandboxed WebAssembly components built against
the `gadget` world in `gadgets/gadget-sdk/wit/torchsnap-gadget.wit`.
The host (`torchsnap-gadget-host` and the crates below it) loads them at runtime, mediates
every capability they reach for, and streams their search results to
the launcher.

The WIT is two packages, both at 0.16.0 (ADR 0026). `torchsnap:host`
(`wit/deps/host/host.wit`) holds the services a gadget imports and uses
no gadget type. `torchsnap:gadget` holds the gadget's exports and the
types they share. Until the packages reach 1.0.0, each change to a
package's WIT takes its next minor, and the bundled gadgets, the other
gadgets of the `gadgets/` workspace and the test fixtures are rebuilt
with it (ADR 0026). `HOST_GADGET_API` (`gadgets/gadget-manifest/src/api.rs`)
holds the version of each package the host registers, and
`GADGET_PACKAGE_API` is the `major.minor` that a manifest's `api` names,
`"0.16"`. The Rust SDK crate `torchsnap-gadget-sdk` and the model crate
`torchsnap-gadget-ui` carry the same version, 0.16.0 (ADR 0026).

A small number of capabilities (clipboard, app launcher, system
preferences, system commands) still ship as **Builtin** native Rust
gadgets compiled into the host binary. Everything new is WASM. Both
kinds implement the same `Gadget` trait
(`crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`), whose supertrait `ErasedSearch`
holds `entries()`, `search()` and `execute()` with action commands
as opaque strings. `execute()` answers a `NativeOutcome`: the effects
on the gadget's own UI and an optional share the host carries out
itself (quit, open Settings, open the developer console). Native
gadgets implement `Gadget` plus the typed `Search` trait, and a blanket
impl turns `Search` into `ErasedSearch`. For WASM gadgets, both traits
are implemented by `WasmGadgetBridge`
(`crates/torchsnap-gadget-runtime/src/bridge.rs`), which forwards `search()`
to the `query.answer` export and `execute()` as the `action` event of
`gadget-events.update`, answers `entries()` from the catalog the gadget
published, and passes command strings through unchanged.

## Component model

- **Target:** `wasm32-wasip2`. The `gadgets/` directory is a virtual
  workspace whose default target is set in `gadgets/.cargo/config.toml`.
- **No `cargo-component`.** Gadgets build with plain
  `cargo build --release`. The single `wit_bindgen::generate!` call
  lives in the `torchsnap-gadget-sdk` crate
  (`gadgets/gadget-sdk/src/lib.rs`); gadget crates pull the generated
  bindings through `use torchsnap_gadget_sdk::prelude::*;` and register
  their type with `define_gadget!(MyGadget)`.
- **Engine:** `wasmtime` with the component model and the
  **Cranelift** compiler (ADR 0017). A single `WasmRuntime`
  (`crates/torchsnap-gadget-runtime/src/runtime/engine.rs`) owns the
  shared `Engine` and instantiates components. Compiles run in the
  compile helper `torchsnap-helper-compile`, one process per compile
  (ADR 0063). Per-gadget `CachedComponent`
  (`crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs`)
  keeps a **disk-backed cache** (ADR 0017): the helper's compiled
  component is written to disk and loaded via `deserialize_file`
  (mmap-backed, OS-pageable).

## The `gadget` world

From `torchsnap-gadget.wit`:

```
world gadget {
  import torchsnap:host/logging@0.16.0;
  import torchsnap:host/clipboard@0.16.0;
  import torchsnap:host/sql-storage@0.16.0;
  import torchsnap:host/frecency@0.16.0;
  import torchsnap:host/settings@0.16.0;
  import torchsnap:host/opener@0.16.0;
  import torchsnap:host/requests@0.16.0;
  import torchsnap:host/http@0.16.0;
  import torchsnap:host/filesystem@0.16.0;
  import torchsnap:host/assets@0.16.0;
  import torchsnap:host/command@0.16.0;
  import torchsnap:host/platform@0.16.0;
  import torchsnap:host/path-resolver@0.16.0;
  import torchsnap:host/website-metadata@0.16.0;
  import tree;             // type-only
  import ui-types;         // type-only
  import catalog;          // publish (the gadget's always-on entries)
  import ui-host;          // notify (a message to the gadget's own views)

  export lifecycle;        // enable / disable (required)
  export gadget-events;    // update / stats
  export query;            // describe / answer
  export ui;               // describe / open / update / close
}
```

Only `lifecycle` is required. The host loads every other export when
the component has it, checks each present interface on its own, and
names the interface in the error when its types differ (ADR 0026).
`instance.exports.check_manifest` (`crates/torchsnap-gadget-runtime/src/runtime/exports.rs`) refuses a
gadget whose manifest declares `[shortcuts]` or a
settings page with `stats` or `action` items without `gadget-events`.
`query` is optional: a component without it claims no prefix.

The host calls `gadget-events` for actions, settings actions, setting
changes, shortcuts, finished requests and timers, `query`
for what the user types, and `ui` for the sessions of the gadget's views.
The Rust SDK's `define_gadget!` implements every export from one
`Gadget` value (`gadgets/gadget-sdk/src/adapter.rs`).

Requests run outside the guest call that starts them (ADR 0044). A guest
starts one through `http.start`, `command.start`,
`website-metadata.start-fetch` or `requests.start-sleep`, which return an
id at once; the host runs the work in the instance's request table
(`crates/torchsnap-gadget-runtime/src/runtime/requests.rs`) and later delivers a `completed(id)` event
through `gadget-events.update` or, for a request a view's task started,
through `ui.update`. The guest then reads the outcome with `http.take`,
`command.take` or `website-metadata.take-fetch`. `requests` holds
`request-id`, `start-error`, `start-sleep` and `cancel`; each interface
that starts work on a capability has the records of its requests.

## API compatibility

A gadget built against one release has to keep loading until the API
declares a new major version (ADR 0026). At 0.x the runtime matches an
import of a package only to the same minor, so every minor refuses the
gadgets of the previous minor. The gadget's `api` decides (required, ADR 0026):
a gadget of an older minor reads "<Gadget> was made for an older version
of Torchsnap. Install an updated version of the gadget.", and one of a
newer minor "<Gadget> needs a newer version of Torchsnap. Update
Torchsnap." (`gadgets/gadget-manifest/src/api.rs`). Both versions go to
the log.

The contract is the WIT of both packages,
`gadgets/gadget-manifest/manifest-schema.json` and a corpus: the manifest
of every gadget and every test fixture. The gadget UI tree is not part of
it (ADR 0050). The released copy of the contract
is `gadgets/released-api/`, and every `just test` compares the live
contract with it (`crates/torchsnap-gadget-host/tests/api_compatibility`). The
rules the check applies are R1 to R6 and M1 to M4, listed in
`gadgets/released-api/README.md` with the way to accept a break on purpose:
an entry with a reason in `gadgets/released-api/accepted-breaks.toml`.
Before 1.0 a new minor is a hard cut that needs no entries (ADR 0026). A
lint on the live WIT (`lint.rs` of the check, R7 in ADR 0026) has no
exception: every variant of the host
package whose name ends in `-error` has a case `other(string)`.
`just api-snapshot` replaces the copy, and `release-build` refuses a copy
that differs from the live contract.

## Distribution

Gadgets ship as `.torchsnap` zip archives, or live as plain
directories during development. Discovery
(`crates/torchsnap-gadget-services/src/gadget_source/discovery.rs`) walks three precedence-ordered
roots:

1. **System** (`<resource_dir>/gadgets/`). Populated from
   `target/bundled-gadgets/` by the `stage-bundled-gadgets` Just
   recipe at build time. Only gadgets whitelisted in
   `gadgets/bundled.toml` end up here. Not uninstallable at runtime.
2. **Dev** (the `gadgets/` directory of the checkout, debug builds only).
   Stripped from release artifacts via `cfg(debug_assertions)`. Tagged
   `GadgetSourceKind::Dev`.
3. **User** (`<app_data_dir>/gadgets/`). Install target for
   `.torchsnap` archives the user installs. Uninstallable.

Within a single root, an archive shadows a sibling directory of the
same stem. Across roots, the earlier root wins and the collision is
logged, also when that copy fails to load: the failure shows and no later
root takes its place. The ids of `gadgets/bundled.toml` are reserved
for the System and Dev roots. A gadget of the User root with such an id
does not load and is recorded as a load failure, whether or not the
bundled gadget loaded, because the id decides whose home, database,
settings and usage history the gadget runs on. The display name of a
bundled gadget is reserved the same way: a gadget of another source that
has a name looking like it does not load, also when the bundled gadget
failed to load. A bundled source that cannot be opened has no readable
name to reserve. Source kinds (`Builtin`, `System`, `User`, `Dev`) are tracked
on `GadgetSourceKind`; only `User` gadgets can be uninstalled. See ADR 0018 for the full distribution flow and
ADR 0019 for the trust model.

The `GadgetSource` trait abstracts directory vs. archive reads.
`DirectorySource` and `ArchiveSource` are the two implementations; the
rest of the host treats them interchangeably.

### Install and uninstall

`crates/torchsnap-install/src/` handles installing, replacing
and uninstalling user gadgets at runtime (ADR 0018). Each
submodule's header comment has the details.

**Entry points.** The settings file picker and drop zone
(`InstallOrigin::SettingsPicker`, `SettingsDrop`), files the OS asks the
app to open (`OsOpenFile`), and `.torchsnap` paths on the command line
(`CommandLine`), including those a second launch hands to the running
instance (`crates/torchsnap-app/src/single_instance.rs`). `intake.rs`
turns each into an absolute archive path.

**Queue** (`queue.rs`). Every path becomes a request in one
`InstallQueue`. The queue exists before the app is ready and buffers
requests until `start` hands it the install context. A request is
`Staging`, `Ready` with a review, or `Failed`. Every change is published
as a snapshot on a `watch` channel (`subscribe`), which the Settings
window observes.

**Staging** (`staging.rs`). Each archive is copied into an app-owned
staging directory and opened there with `ArchiveSource::open`, which
validates the zip, parses the manifest and runs the path guard. The
review and the install both use the staged copy.

**Review** (`review.rs`, `provenance.rs`, `permission_groups.rs`).
Lists every grant of the manifest as its own item with a severity, and
on a replace marks what is new and what the new version drops. It adds
the download origin through the `ProvenanceSource` port, which the app
maps onto the platform's `Downloads` service: on macOS the
`kMDItemWhereFroms` and quarantine extended attributes. `permission_groups.rs` groups the items by what
they touch, in the words the review shows.

**Decision** (`decision.rs`). Pure functions over two views of an id:
the registry snapshot taken at startup (`registered.rs`, frozen like
the host's slot list) and the changes made since (`pending.rs`).
Built-in, bundled and dev ids are rejected, and so is every id of
`gadgets/bundled.toml` (handed to `RegisteredGadgets`), also that of a
bundled gadget that failed to load and has no registration; an installed user archive
is replaced, unless it is a directory form or the incoming manifest
declares fewer SQL migrations. Confirming re-runs the decision under
the queue and pending-changes locks.

**Filesystem steps** (`archive_ops.rs`). A fresh install publishes the
staged copy as `gadgets/<id>.torchsnap`, and a replace renames the new
copy over the old archive. Uninstall removes the archive and writes
`gadgets/.<id>.uninstall`. A loaded gadget keeps reading the file it
opened. At the next startup, before settings are
initialized and before any gadget loads, each marker's
`gadget-home/<id>/` tree and `enabled.<id>` / `gadgets.<id>.*`
settings keys are deleted, and leftover staged copies are removed.

**Pending changes.** `PendingChanges` reports every change since
startup, which the Gadgets page shows with a restart bar.
"Restart now" writes `<app_data_dir>/.reopen-gadget-settings`
(`write_reopen_marker`) and restarts; the next start consumes it
(`take_reopen_marker`) and opens Settings on the Gadgets page.

Every change takes effect only after a restart because the
`GadgetHost` slot list is frozen after app setup.

## Gadget layout

A gadget (whether archived or a directory) contains:

- `manifest.toml`, typed by `wasm::manifest::Manifest`. Declares
  `[gadget]` metadata (with `api`), `[settings]` defaults,
  `[shortcuts]`, `[settings-page]`, `[storage.sql]` migrations,
  and the `[permissions]` grants. `[frontend]` tables still
  parse and are ignored (ADR 0035).
- The compiled WASM component referenced by `[gadget] wasm = "..."`.
- Optional bundled assets readable through the `assets` host
  interface.

## Storage layout

Code and host-managed state are split:

- **Code:** `<app_data_dir>/gadgets/<gadget-id>/` (User-installed) or
  `<resource_dir>/gadgets/<gadget-id>/` (System).
- **Host-managed state:** `<app_data_dir>/gadget-home/<gadget-id>/`.
  Contains the SQLite database at `sql/storage.sqlite3` and reserves
  sibling slots for future blob / cache / files storage.

The `${gadget-data}` substitution variable resolves to the gadget's
`gadget-home` directory; `${gadget-archive}` resolves to the gadget's
code root. See ADR 0010 (SQL storage) and ADR 0018 for the layout
contract.

## Lifecycle (ADR 0017, ADR 0044)

The host splits load and run into two phases so disabled gadgets cost
only a disk-cached compiled artifact, not a live store.

1. **Compile at load.** `WasmGadgetBridge::new`
   (`crates/torchsnap-gadget-runtime/src/bridge.rs`) reads the manifest, reads the
   gadget's WASM bytes via the `GadgetSource`, and creates a
   `CachedComponent` that compiles the bytes, serializes the compiled
   artifact to disk at
   `<app_cache_dir>/compile-cache/<gadget-id>/<blake3>.<engine_hash>.cwasm`,
   then drops the heap allocation and re-loads via `deserialize_file`
   (mmap-backed). Broken components fail fast at startup rather than
   on first enable.
2. **Instantiate on enable.** When the gadget is enabled (at startup
   if its `enabled.<gadget-id>` setting is true, or later when the
   user toggles it on), `WasmGadgetBridge::start_up` checks the
   manifest's `api`. It then instantiates the component: the interface gate
   (`crates/torchsnap-gadget-runtime/src/interface_gate.rs`) checks every import against the
   provisioned capabilities first, and the bridge builds a fresh
   `WasmGadgetInstance` (`crates/torchsnap-gadget-runtime/src/runtime/instance.rs`) with
   its own wasmtime `Store`, materializes the SQL database (creating
   files and running `[storage.sql]` migrations the first time) and
   wires up capability state from the manifest's permissions. After
   `check_manifest`, it invokes the guest's `lifecycle::enable`.
3. **Finish the start.** `finish_start` calls `query.describe` for the
   gadget's prefixes and `ui.describe` for its views, checks them with the
   prefix rules (`crates/torchsnap-gadget-runtime/src/manifest/prefix_rules.rs`), for a gadget that does
   not ship with the app against the bundled prefixes too, and stores them
   as the prefixes and views the host routes by. A component without
   `query` claims no prefix and one without `ui` has no views. The bridge
   then calls `gadget-events.update` with no events, which carries the
   effects of the guest's start, and opens the lane. The subscriptions
   that call returns arm the gadget's timers.
4. **Disable.** `begin_shutdown` cuts a start that still runs and
   closes the lane: queued calls are dropped, timers
   stop and open requests are cancelled. `disable_by` then waits up to
   3 seconds for a running call; a call still running is aborted (an
   abort flag stops a guest loop at the next 50 ms epoch tick, and a
   WASI wait and a SQL statement end on it) and the bridge waits 1
   second more. A call that has run for more than 2 seconds is aborted
   at once. When the gadget went quiet without an abort, the bridge
   calls the guest's `lifecycle::disable`; after an abort it writes the
   warn record "<gadget> did not stop in time and was turned off" and
   releases the capabilities on a thread it waits for at most 1 second.
   Then it drops the instance, reclaiming the store and all guest linear
   memory. The
   `CachedComponent`'s disk-backed mmap stays so a later re-enable
   doesn't re-compile. At quit `GadgetHost` begins the shutdown of every
   gadget first and waits for all of them under one shared deadline of
   3 seconds (`QUIT_TIMEOUT`).
5. **The lane.** Everything that reaches a running gadget goes through
   its lane (`crates/torchsnap-gadget-runtime/src/runtime/lane.rs`, `crates/torchsnap-gadget-runtime/src/guest_lane.rs`): actions,
   settings actions, shortcuts, setting changes, timer ticks and
   request completions. One drain thread feeds them to
   `gadget-events.update` one call at a time. An action, a settings
   action and a shortcut each run alone in their own
   call; ticks, setting changes and completions that wait together run
   in one call, oldest first. `gadget-events.stats` runs on the lane
   too. `query.answer` is a direct call and does not go through it, and
   the catalog needs no call. A caller that waits for a lane call waits at most 3 seconds for
   it to start, then the call's slow time (10 seconds) plus 2 seconds.
6. **Setting changes** flow through a host-side
   `CoalescingDispatcher` (ADR 0013) that deduplicates rapid writes
   to the same key, then reach the lane as a setting event, which the
   guest gets as `setting-changed(key, json)` in `gadget-events.update`.
   `key` is namespace-relative (the `gadgets.<id>.` prefix is
   stripped).
7. **Execute** is invoked when the user runs an action of a result.
   Each action sits in a fixed slot and carries a command, which the
   gadget set in its query answer or its published catalog. The bridge sends the
   command of the triggered slot as an `action` event that runs alone
   on the lane, and the host holds the effects the guest answers
   against the result entry point. See
   [02-data-types.md](02-data-types.md#execution) for the type contract
   and the effects.
8. **Periodic work.** A gadget asks for a timer with `Sub::every` in
   `Gadget::subscriptions`. The subscription list comes back with every
   `gadget-events.update` call, and the lane hands it to the gadget's
   `TimerSet`, which registers each timer with the host's `RecurringWork`
   service under the gadget id and the key. The service runs a spread timer
   on fixed points of the wall clock and an `.exactly()` timer one interval
   after the previous one (ADR 0056). A fire queues a
   `tick(key)` event on the lane without waiting for the guest and the
   service arms the next one, as long as the lane is open. No view or window needs to
   be open (ADR 0056).
9. **Background effects.** A call that no user waits for (a tick, a
   setting change, a completion) still answers with
   effects. `judge_background` (`crates/torchsnap-gadget-runtime/src/judge.rs`) keeps
   `rerun-query`, `report-problem` and `clear-problem`, and `dismiss` and
   `show-message` when the call carries a live user stamp, and the
   bridge hands what it kept to the host's `GadgetEffectSink`. The
   timers a gadget subscribes to run in a `TimerSet`
   (`crates/torchsnap-gadget-runtime/src/timer_set.rs`).

The time and memory bounds of every call are in ADR 0045
(`crates/torchsnap-gadget-runtime/src/runtime/limits.rs`, `epoch.rs`, `wasi_bounds.rs`).

## Enable / disable gating

The host owns the enabled state (ADR 0012). Each gadget is wrapped in
a `GadgetSlot` that holds an `AtomicBool` for the enabled flag plus
the `CoalescingDispatcher` that serializes the gadget's switch changes
and setting changes (ADR 0013). The enabled key
lives at `enabled.<gadget-id>` in the top-level settings namespace,
outside the `gadgets.<id>.*` prefix and unreachable from the gadget
itself. The host intercepts changes to that key and drives
`enable()` / `disable()` directly.

The stored key is the user's choice; the `AtomicBool` says whether the
gadget runs (ADR 0012). When `enable()` fails, the host clears the flag
but leaves the key on, and keeps the error per gadget id in
`EnableFailures` (`crates/torchsnap-gadget-services/src/host_api/gadget_status.rs`). Settings read it
through `GadgetHost::enable_failures` and show it under the gadget's
switch. Turning the gadget off removes the error. The Retry button
next to the error calls `GadgetHost::retry_enable`, which runs `enable()`
again through the same path as switching the gadget on, as long as
its key is on (ADR 0012). For a WASM gadget the kept error is the
guest's own message, or the trap's root cause when the guest trapped;
the log keeps the whole chain.

A gadget whose component crashes (a trap, or a call that runs past a
bound of ADR 0045) is turned off: the crash switches it off in the
stored settings, and `gadget_status.rs` keeps the cause for Settings
until the gadget is turned on again or the app restarts (ADR 0012).

## Search dispatch

Three modes coexist (ADR 0008):

- **Catalog.** A native gadget returns a finite list from `entries()`;
  a WASM gadget publishes its list through the `catalog.publish` import
  whenever it changes, and the host keeps it per instance (ADR 0046).
  The host matches the title and keywords with `ui::Matcher`, without
  a guest call. Suitable for app launchers, system preferences,
  clipboard history.
- **Query.** Every keystroke calls `query.answer(request)` with the
  query and the matched prefix, if any. The gadget scores its own
  results and returns a `query-response`: an optional rows tree and an
  optional inline view (ADR 0035).
- **Prefix-routed query.** A query gadget can declare exclusive
  prefixes (`Gadget::PREFIXES`, such as the template gadget's `tpl:`).
  When the query starts with one, only that gadget's query runs and the
  matched prefix is forwarded so the gadget sees the original
  trigger character (ADR 0008). A WASM gadget's prefixes are the ones
  it described when it started; two running gadgets that claim the same
  prefix are ranked by `prefix_owners` in `crates/torchsnap-gadget-host/src/lib.rs` (ADR 0044).

Results stream to a `ResultSink` as `SearchMessage`s
(`crates/torchsnap-gadget-services/src/host_api/commands/types.rs`). The launcher merges
per-source batches into a single sorted list with the same ordering as
`cmp_sort_key`. Catalog and query results share the `SearchResults`
variant; a gadget's answer to its own rerun arrives as `Refreshed`; the
winning inline view of all gadgets arrives as `Inline`, a refused one
as a `Note` for the footer; `Done` terminates the stream. See
[03-search-pipeline.md](03-search-pipeline.md).

## Gadget views and settings pages

A gadget draws in the launcher in two ways (ADR 0035). Its inline view
stands above the results: a display-only tree in a `card`, behind the
`inline-view` permission, one winner per search (ADR 0035). Its views
take the result list's place: each is a session in the Elm shape that
the gadget lists in `define_gadget!(.., views: [..])` and exports
through the `ui` interface, opened by its prefix, by an action, by a
shortcut or by another view (ADR 0005). Views, inline views and the
rows of a `stats` item are trees of the layout primitives of
[`docs/spec/gadget-ui.md`](../spec/gadget-ui.md), which the launcher
draws with the renderer in `crates/torchsnap-ui/src/primitive/`. A
gadget is Rust plus `manifest.toml`, with no `frontend/` folder (ADR
0035).

A gadget's settings page is data (ADR 0015). Its `stats` items call
`Gadget::stats` and its `action` items `Gadget::settings_action`. For a
WASM gadget the bridge answers them with `gadget-events.stats` and a
`settings-action` event of `gadget-events.update`; a native gadget
answers them in its own `Gadget::stats` and `Gadget::settings_action`. See
[05-gadget-messaging.md](05-gadget-messaging.md).

## Host capabilities

The interface gate (`crates/torchsnap-gadget-runtime/src/interface_gate.rs`) judges every import of a
component by package and interface before the instance is built (ADR
0026). It skips `wasi:` imports, lets the host's `logging`, `platform`,
`assets`, `requests`, `settings` and `frecency` and the gadget
package's `tree`, `ui-types`, `catalog` and `ui-host` through, requires the
capability of the same name for `clipboard`, `command`, `filesystem`,
`http`, `opener`, `path-resolver`, `sql-storage` and `website-metadata`, and
refuses any other name. A component that imports a service its manifest does
not grant does not start, with "gadget `<id>` imports interfaces without
matching permissions: [...]". A request checks the grant of the service it
uses when it starts.

| Interface | Manifest gate | Notes |
|---|---|---|
| `logging` | always | Flat structured log records with typed fields and `logging::op` for timed work, routed to the host's collector. |
| `clipboard` | `[permissions] clipboard = true` | Write-only (`write-text`). Read intentionally not exposed. |
| `settings` | always | Scoped to `gadgets.<id>.*`; JSON-encoded values. |
| `frecency` | always | Read-only top-N by score, of the result list or of one view (`top-items(view, limit)`); tracking happens automatically host-side. |
| `assets` | always | Spatial guarantee: paths validated to stay inside the gadget root. |
| `platform` | always | OS / arch detection, the local time with its UTC offset. |
| `path-resolver` | `[permissions] path-resolver = true` | `${...}` substitution against host-resolved paths. |
| `sql-storage` | `[storage.sql]` | Per-gadget SQLite at `gadget-home/<id>/sql/storage.sqlite3`. |
| `opener` | `[permissions.opener]` | Per-capability flags: `schemes`, `open-path`, `reveal-path`. |
| `filesystem` | `[permissions.filesystem] read` | Globs canonicalized; symlinks resolved before match. |
| `website-metadata` | `[permissions] website-metadata = true` | Host-shared cache; `lookup` reads the cache only, `start-fetch` fetches; a favicon is an optional asset reference. |
| `http` | `[permissions.http] origins` | An allowlist or `"*"`; `start` and `take`. |
| `command` | a matching `[[permissions.command]]` rule | `start` and `take`. |
| `requests` | always | `start-sleep` needs no grant; `cancel` stops any of the gadget's requests. |
| `catalog` | always | `publish` replaces the gadget's catalog with a tree `{"items": [...]}`; the host validates it and keeps it per instance (ADR 0046). |
| `ui-host` | always | `notify` queues a message for one session of the gadget's views, or for all of them. |

The `${gadget-data}`, `${gadget-archive}`, `${home}`,
`${xdg-config}`, `${xdg-data}` substitution variables are recognized
in `[permissions.command]` `path-under` roots, literal argv values,
per-rule `cwd`, and `[permissions.filesystem] read` patterns. See the
relevant ADRs (0010, 0015, 0016, 0020, 0021) for each capability's design
rationale.

## Logging

Three kinds of writers feed one collector in `torchsnap_base::console`: gadgets
through the `logging` import, the gadget runtime in core through a `Log`
handle, and the other crates through the `log` crate. The collector holds
a bounded buffer for the developer console and takes nothing while the
setting `dev_console.enabled` is off, which is the default. A release
build also writes records from the level of the setting `log_file.level`
(`warn` by default), with their fields,
durations and stacks, to `torchsnap.log` in the log directory (`~/Library/Logs/Torchsnap/` on macOS), and a panic that ends the process
writes `crash.log` to the same directory. [The log file](../development.md#the-log-file)
has the record model, the limits and the file formats, and the docs site's
[Developer Tools](https://docs.torchsnap.app/development/devtools/) page
lists the host events.

## SDK ergonomics

`torchsnap-gadget-sdk` (`gadgets/gadget-sdk/src/`) re-exports the
generated bindings and puts its own types in front of the raw WIT
interfaces. The model types it shares with the host (`Cmd`, `Effect`,
`Sub`, `ui::item`, `QueryResponse`) live in the crate
`gadgets/gadget-ui/`, which the host crates take as a path dependency
too. The primitives, the shared components, `InlineTree`, `Actions` and
`Icon` live in `gadgets/ui-kit/` (`torchsnap-ui-kit`), and the decoder
and the checks of every tree in `gadgets/gadget-ui-host/`, which the
host reads trees with and the SDK's `testing` harness calls. The rules of a gadget's SQL connection (allowlists, function
replacements, limits, size bound) live in `gadgets/gadget-sql/`, which
core's gadget connection and the SDK's `testing` SQL fake both call. The
rules of a gadget's manifest (its schema, `Manifest::parse` and every
check it runs) live in `gadgets/gadget-manifest/`, which core
re-exports and the SDK's `testing` harness calls, so a gadget's tests
refuse the manifest the host refuses, with the host's text (ADR 0009).
The rule a link target must pass (`torchsnap_link::parse`) lives in
`gadgets/link/`, which depends on no other crate: `gadgets/gadget-ui/`
re-exports it as `ui::link` and `torchsnap-markdown` applies it to the
links of a Markdown text.

- Each host service has a module of the SDK with the types it shows
  (`assets`, `clipboard`, `command`, `filesystem`, `frecency`, `http`,
  `logging`, `opener`, `path_resolver`, `platform`, `settings`,
  `sql_storage`, `time`, `website_metadata`). The error types and the
  records of the responses and results are `#[non_exhaustive]`, so they
  can grow; the generated bindings are `#[doc(hidden)]`, and
  a test of the crate fails for a public item of the crate root or the
  prelude that names a generated type (`prelude_tests` in
  `gadgets/gadget-sdk/src/lib.rs`).
- A gadget implements `Gadget` (`gadget.rs`) on the type that holds its
  state: `start`, `stop`, `update`, `subscriptions`, `query`, `stats`,
  `catalog`, `catalog_published` and the constant `PREFIXES`. The SDK publishes the list
  `catalog` returns when it changed (`catalog.rs`). `define_gadget!` keeps the value between
  calls and implements every export of the world from it
  (`adapter.rs`, `runtime/`).
- The `Msg` of a gadget is encoded to JSON as the command of each
  action and decoded again before `update` gets `GadgetEvent::Msg`.
- `Cmd::task` and `Cmd::run` start futures that await `http::fetch`,
  `command::run(..).output()`, `website_metadata::lookup` and
  `time::sleep`. A request the host refuses is a
  `RequestError::Rejected(StartError)`, one the capability answers with
  an error a `RequestError::Failed`. A small executor
  (`executor.rs`) polls them only inside a guest call made for their
  owner.
- `settings::get` / `get_or` / `get_or_else` fold the JSON parse
  into the lookup.
- `sql_storage::Row` plus `query_one` / `query_all` give typed column
  access over the raw `Vec<Vec<sql-value>>` interface.
- `command`, `logging`, `website_metadata` modules wrap
  the raw imports with conveniences (typed builders, the `trace!` to
  `error!` macros and `logging::op`, etc.).
- The `testing` feature answers every host service from native fakes,
  so a gadget's tests run on the host target (`testing/`).

A minimal gadget is roughly:

```rust
use torchsnap_gadget_sdk::prelude::*;

struct MyGadget;

impl Gadget for MyGadget {
    type Msg = Msg;
    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> { /* … */ }
    // query / update / stats as needed
}

define_gadget!(MyGadget);
```

The docs site's [gadget development](https://docs.torchsnap.app/development/) pages are the
author's guide.
