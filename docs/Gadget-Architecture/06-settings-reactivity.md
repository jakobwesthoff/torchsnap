# Settings Reactivity

## Overview

Settings are persisted in `settings.json`, held in memory by a
`SettingsStore` (`crates/torchsnap-base/src/settings/store.rs`;
`FileSettingsStore` is the implementation). Writes come from the
settings model of the app. The store announces each written key through
`SettingsStore::notify`, and `spawn_settings_dispatch`
(`crates/torchsnap-gadget-host/src/settings_dispatch.rs`) routes the change
through three independent paths: an in-process watch-channel notifier
for non-gadget subsystems, a per-gadget coalescing dispatcher for
gadget reactivity, and a shortcut-reactor signal for global hotkey
re-registration.

Change propagation (ADR 0003), per-gadget coalescing (ADR 0013), and the
WASM `settings` interface (ADR 0015) with the `setting-changed` event of
`gadget-events` (ADR 0044) are the three load-bearing mechanisms.

## Key Layout

| Key                              | Owner                     | Purpose                              |
| -------------------------------- | ------------------------- | ------------------------------------ |
| `enabled.<gadget-id>`            | host                      | gadget enable toggle                 |
| `gadgets.<gadget-id>.<setting>`  | gadget                    | gadget's own settings namespace      |
| `<top-level-key>`                | host / non-gadget systems | global app settings                  |

The enabled toggle lives at top level (`enabled.<id>`), *outside*
the `gadgets.<id>.*` namespace. Gadgets never observe their own
enabled-state writes. Only the host acts on that key.

### Typed host keys

The host's own top-level keys are declared once in
`crates/torchsnap-base/src/settings/keys.rs`, each with its type and the
value it has while unset. Gadget keys (`gadgets.<id>.*`, `enabled.<id>`)
are not in that table. The host reads and writes them as raw JSON.

| Key | Type | Default | Meaning |
| --- | ---- | ------- | ------- |
| `global_shortcut` | string | `CmdOrCtrl+Shift+Space` | The launcher's global shortcut, an accelerator |
| `control_channel.enabled` | bool | `false` | Whether the control socket listens |
| `mascot_mode` | string | `center` | `center`, `sidekick` or `off` |
| `random_mascots` | bool | `true` | Whether each show draws a random mascot instead of the original |
| `show_nsfw_mascots` | bool | `true` | Whether the mascot selection may draw mascots flagged NSFW |
| `frecency.enabled` | bool | `true` | Whether frecency is used |
| `website_metadata.cache_ttl_days` | integer | `30` | Days a fetched website title or favicon is kept, 1 to 90 |
| `updates.automatic_checks` | bool or unset | unset | The answer to "check for updates automatically". Unset until the user answered, which counts as no |
| `updates.last_check` | integer or unset | unset | Unix seconds of the last successful update check |
| `updates.skipped_version` | string or unset | unset | The version the user chose to skip |
| `dev_console.enabled` | bool | `false` | Whether the developer console collects logs and is offered in the tray and the launcher |
| `log_file.level` | string | `"warn"` | The most verbose level the log file takes: `error`, `warn`, `info`, `debug` or `trace`. Any other value reads as `warn` |
| `show_in_dock` | bool | `false` | Whether the app runs as a regular app with a Dock icon and a Cmd+Tab entry. Off keeps it an Accessory app |
| `launcher.confirm_destructive` | bool | `false` | Whether the launcher asks before it runs an action marked as one that cannot be undone |
| `launcher.escape` | string | `clear` | What Escape does in the search field: `clear`, `prefix` or `close` |
| `control_channel.view_trace` | bool | `false` | Whether the app records the steps of a gadget view's round trip, the search text included, for the control method `view.trace`. It records only while `control_channel.enabled` is on as well |

A key missing from `settings.json` reads as its default. So does a value
of the wrong type, which `read` reports so the caller can log it. For the
keys that can be unset, `null` and a missing key mean the same, which is
how `SettingsStore::notify` announces a removed key. At start-up the host
writes the defaults of the first seven keys into the file when they are
missing (`ensure_start_defaults`). The three update keys,
`dev_console.enabled`, `log_file.level`, `show_in_dock`, the two `launcher.`
keys and `control_channel.view_trace` stay unset until the user sets them.
A test instance (`TORCHSNAP_TEST_INSTANCE`) sets both `control_channel.`
keys to `true` at start.

## Writing settings (ADR 0003)

`SettingsModel` (`crates/torchsnap-app/src/models/settings.rs`) is the
app's only settings writer. A `set` shows at once in the model, and the
store gets the value later through one ordered writer:

- The queue keeps the latest value per key, so rapid changes to one key
  reach the store and the gadget once, with the final value.
- A drain starts after 150 ms without a new `set` (`QUIET_PERIOD`), and
  at once when any window closes. At most one drain runs, and it writes
  all queued keys with one save.

`SettingsPort::write` (`crates/torchsnap-app/src/ports/settings.rs`)
puts each value into the store, saves once and then announces every
written key. Every window observes the same model, and
`SettingsPort::changes` carries announcements made by anyone, the echo
of the model's own writes included.

`SettingsStore::set` changes the value in memory and tells nobody; a
change reaches subscribers only through `notify`. That keeps start-up
writes of default values quiet.

## Settings dispatch

`spawn_settings_dispatch` subscribes to the store's announcements and
applies each on a dedicated thread, in the order announced. For each
key it runs three stages, each guarded on its own so a panic in one does
not keep the next from hearing about the key:

```rust
notifier.notify(key, value.clone());
host.handle_setting_changed(key, value);
if host.is_key_watched(key) {
    host.notify_shortcut_change();
}
```

The three callees are independent:

- `SettingsNotifier::notify`: feeds `tokio::sync::watch` channels
  consumed by non-gadget subsystems via `SettingsWatch<T>`.
- `GadgetHost::handle_setting_changed`: routes to the affected gadget
  through its `CoalescingDispatcher`.
- `notify_shortcut_change`: wakes the shortcut reactor so global
  hotkeys are re-registered.

A receiver that fell behind the channel capacity applies the current
value of every key in the store instead.

## Host Routing: `handle_setting_changed`

`crates/torchsnap-gadget-host/src/lib.rs`. `route_setting_key` turns the store key
into the gadget id and a `SlotChange`, the slot with that id is looked
up, and `GadgetSlot::submit` enqueues the change into the slot's
`CoalescingDispatcher` and dispatches it. Both kinds of change share the
queue, and every dispatch of a slot runs the slot's one handler, so
whichever caller drains handles both kinds (ADR 0013).

**`enabled.<gadget-id>` → `SlotChange::Enabled`**

The dispatcher is reused as a serialization point even for the
enable/disable toggle. The handler calls `apply_enabled_setting`
(`crates/torchsnap-gadget-host/src/lifecycle.rs`), which flips
`GadgetSlot::enabled: AtomicBool` and, on a real transition, calls
`gadget.enable()` or `gadget.disable()`. A failed `enable()` clears the
flag again and keeps the error for Settings; turning the gadget off
removes the error (ADR 0012). The `Gadget::enable()`
method takes no arguments, since capabilities are available as fields on
`self` (set during construction). See
[01-overview.md](01-overview.md#lifecycle-adr-0017-adr-0044) for the
full lifecycle sequence. After applying the switch, the handler signals
shortcut re-registration.

**`gadgets.<gadget-id>.<setting-key>` → `SlotChange::Setting`**

Splits at the first `.` after the prefix and enqueues the relative
`setting-key` as a setting change. The handler forwards
`(key, value)` to `gadget.setting_changed(key, value)`. Gadgets see
relative keys (`"retention_days"`), never the full path.

The slot holds the host's `EnableFailures` and the shortcut reactor's
sender itself, so the handler is the same whichever caller drains.
Changes submitted through a slot never overlap each other; the startup
`enable()` and `disable_all()` at exit do not go through the slot.

## CoalescingDispatcher (ADR 0013)

`crates/torchsnap-base/src/settings/coalescing_dispatcher.rs`. One per gadget slot.
One mutex holds the queue and a `draining` flag:

- The queue: `enqueue(key, value)` does
  `retain(|(k,_)| k != &key); push(...)`, so same-key updates are
  deduplicated to the latest value while preserving chronological
  order across distinct keys.
- `draining`: set while a `dispatch()` drains. A `dispatch()` that
  finds it set returns immediately; the running drain picks up the
  newly enqueued items in its next iteration.

The dispatch loop takes the queue with `mem::take`, processes the
batch, and re-checks for items that arrived during processing. It
clears `draining` in the same critical section that finds the queue
empty, so a change enqueued at any moment is either taken by the
running drain or drained by its own caller's `dispatch()`.

Threading model:

- `enqueue` and `dispatch` run on the caller's thread: the
  `settings-dispatch` thread, or the thread of a Retry
  (`GadgetHost::retry_enable`, ADR 0012). The dispatch thread applies
  changes one at a time, so only a Retry runs at the same time as
  another caller.
- `dispatch` runs the callback inline on the draining thread, also for
  changes other callers enqueued. For a setting change the slot's
  handler calls `gadget.setting_changed(k, v.clone())`, which for
  native gadgets is whatever the gadget implements. For WASM gadgets it
  queues a setting event on the gadget's lane and returns without
  waiting for the guest (`WasmGadgetBridge::setting_changed`). Turning
  a WASM gadget off on this thread waits for a running call: up to 3
  seconds, one 50 ms tick and 1 second more (ADR 0044).

The queue lock is released before each callback runs, so a callback
may enqueue. A panicking callback leaves `draining` set, and the
dispatcher delivers nothing more to that gadget.

## Native Gadget API

`Gadget` trait (`crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`):

```rust
fn initialize_settings(&self, settings: SettingsInit) -> SettingsInit { settings }
fn setting_changed(&self, _key: &str, _value: serde_json::Value) {}
```

`initialize_settings` runs once at startup, before `enable()`. It
receives a `SettingsInit` already loaded from the store under the
gadget's prefix; the gadget chains `.ensure(key, default)` calls to
fill missing keys without overwriting user values.

`setting_changed` is the runtime hook, called by the dispatcher with
relative keys.

## WASM Gadget API (ADR 0015)

### Bridge wiring

`WasmGadgetBridge` (`crates/torchsnap-gadget-runtime/src/bridge.rs`):

- `initialize_settings` reads `[settings]` from the manifest
  (`manifest.toml`) and calls `settings.ensure(key, json_value)` for
  every entry, converting TOML values to JSON.
- `initialize_settings` also writes the default combo of each
  `[shortcuts]` entry under `shortcut.<id>`.
- The bridge asks for the settings capability for every WASM gadget, so
  the instance's capability bundle holds a `GadgetSettings` handle
  (`caps.settings`) and the guest can call `settings::get` from its own
  `enable()`. The `settings` interface needs no permission (the interface
  gate, ADR 0026).
- `setting_changed` re-encodes the `serde_json::Value` to a JSON
  string and queues it on the gadget's lane as a setting event, which
  reaches the guest as `setting-changed(setting-change)` in a
  `gadget-events.update` call. Setting changes that wait together run
  in one call, oldest first. By the time this fires, the
  `CoalescingDispatcher` has already collapsed rapid same-key
  writes.

`GadgetSettings` (`crates/torchsnap-base/src/settings/mod.rs`) carries the
store plus a `gadgets.<id>.` prefix. `get_raw(key)` returns the
raw JSON-encoded string for the WIT crossing; guests cannot escape
their bucket regardless of the key string they pass.

### WIT contracts

```wit
// torchsnap:host
interface settings {
  get: func(key: string) -> option<string>;
}

// torchsnap:gadget, ui-types and gadget-events
record setting-change {
  key: string,
  value: string,   // JSON, as in settings.get
}

variant gadget-event {
  // ...
  setting-changed(setting-change),
  // ...
}
```

Values cross the boundary as JSON-encoded strings (`"true"`, `"42"`,
`"\"hello\""`, `"{\"a\":1}"`) because WIT has no opaque value type.
`none` means the key has never been set in the store, neither by
manifest defaults nor by a runtime write.

The `setting-changed` event is the only way a setting change reaches a
WASM gadget.

### SDK helpers

`gadgets/gadget-sdk/src/settings.rs`:

```rust
pub fn get<T: DeserializeOwned>(key: &str) -> Option<T>
pub fn get_or<T: DeserializeOwned>(key: &str, default: T) -> T
pub fn get_or_else<T: DeserializeOwned>(key: &str, f: impl FnOnce() -> T) -> T
```

`get` returns `None` for both "unset" and "present but failed to
deserialize".

Typical guest code:

```rust
use torchsnap_gadget_sdk::prelude::*;

let manual: String = settings::get_or_else("manual_token", String::new);
```

### Reacting to changes

A gadget written with the SDK gets `GadgetEvent::SettingChanged { key, value }`
in `Gadget::update`, with `value` decoded to a `serde_json::Value`.
ZeroTier starts its token check again when the user pastes a token:

```rust
fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
    match event {
        // ...
        GadgetEvent::SettingChanged { key, .. } if key == "manual_token" => {
            // The user pasted a new token; re-resolve and
            // re-validate against the daemon.
            begin_auth(self.runtime.get_mut())
        }
        _ => Cmd::none(),
    }
}
```

The calculator instead keeps each setting in a field of its state and
reads the new value from `value` (`apply_setting` in
`gadgets/app-torchsnap-calculator/src/lib.rs`). A change whose value is not JSON is
dropped with a warn record before it reaches `update`. The `Cmd` of a
setting change honours `rerun_query`, `report_problem` and
`clear_problem` only.

## Manifest Defaults

`gadgets/<id>/manifest.toml`:

```toml
[settings]
manual_token = ""
retention_days = 30
```

The bridge converts each value with `serde_json::to_value(toml_value)`
and feeds it to `SettingsInit::ensure`. Defaults never overwrite
existing user values.

## SettingsWatch (non-gadget only)

`crates/torchsnap-base/src/settings/notifier.rs` keeps `SettingsWatch<T>`, a typed
wrapper over `tokio::sync::watch::Receiver<Value>`. Subscribers obtain
one via `SettingsNotifier::watch_with_initial(key, initial)` and call
`.get()`, `.changed().await`, or `.blocking_changed()`.

This is **not** part of the gadget-facing API; native gadgets use
`setting_changed` and WASM gadgets the `setting-changed` event.
`SettingsWatch` survives
for non-gadget subsystems that observe global settings:

- `FrecencyStore`: watches its own retention / enable settings.
- `control`: watches `control_channel.enabled` to start/stop
  the Unix socket server.
- The app's control host (`crates/torchsnap-app/src/adapters/control_host.rs`):
  watches `control_channel.enabled` and `control_channel.view_trace`, and
  the view trace records while both are on.
- `WebsiteMetadataService`: watches cache / network settings.
- The dev console collector (`crates/torchsnap-base/src/settings/console_start.rs`): watches its enable
  setting.

## Shortcut registration

Global keyboard shortcuts are a settings-driven subsystem: shortcut
bindings are persisted as settings keys, and the shortcut reactor is
the third fan-out path of the settings dispatch.

### Declaration

Native gadgets declare shortcuts by overriding `Gadget::shortcuts()`,
which returns a `Vec<GadgetShortcut>`:

```rust
pub struct GadgetShortcut {
    pub id: &'static str,           // stable shortcut ID, e.g. "open-clipboard"
    pub label: &'static str,        // human-readable description
    pub default_shortcut: &'static str,  // initial key combo, e.g. "CmdOrCtrl+Shift+V"
    pub settings_key: &'static str,      // store key under gadgets.<id>.<settings_key>
}
```

WASM gadget manifests declare `[shortcuts]` as a map of shortcut
IDs to `ShortcutDef { label, default }`. `WasmGadgetBridge` implements
`shortcuts()` and `handle_shortcut_stamped()` over them
(`crates/torchsnap-gadget-runtime/src/bridge.rs`): a press runs alone on the
gadget's lane as the `shortcut(id)` event of `gadget-events.update`.

### Registration

`GadgetHost::register_all_shortcuts` (`crates/torchsnap-gadget-host/src/lib.rs`)
runs a full unregister/re-register cycle every time it is called:

1. `shortcut_requests` lists every shortcut in the order that decides
   collisions: the launcher's `global_shortcut` first, then each
   declaration of each active gadget, read from
   `gadgets.<gadget_id>.<settings_key>` with `default_shortcut` as the
   fallback.
2. `plan_shortcuts` (`crates/torchsnap-gadget-services/src/host_api/shortcuts.rs`) checks each request
   on its own before anything is unregistered. A missing launcher
   combo, a combo that does not parse, or a combo an earlier request
   already holds becomes a `ShortcutProblem` for that settings key; a
   missing or invalid launcher shortcut is skipped, not replaced.
3. `HostServices::register_shortcuts` receives every accepted
   shortcut with its press callback and registers them. A combo the OS
   refuses comes back as a `Rejected` problem for that shortcut only. The
   reactor makes the call on the blocking pool, since the host may wait
   for the main thread. When the host reports that it could not carry the
   call out, the outcome is unknown: a shortcut that did not change since
   the last answered registration keeps its state, a new or changed one
   shows the failure, and the reactor registers once more.
   The launcher toggle calls `HostServices::on_launcher_shortcut`;
   gadget shortcuts call `owner.handle_shortcut_stamped(&shortcut_id,
   stamp)` with the number of the key press.
4. The problems replace the previous ones (after a call the host could not
   carry out, as step 3 describes) and the host emits
   `HostEvent::ShortcutProblemsChanged`. `ShortcutsPort::problems`
   (`crates/torchsnap-app/src/ports/shortcuts.rs`) hands them to
   Settings, which words each one in `problem_sentence`
   (`crates/torchsnap-app/src/shared/shortcut_section.rs`).

`handle_shortcut` returns a `NativeOutcome`. The host carries out its
host share and holds its effects against the shortcut entry point
(`apply_effects` in `crates/torchsnap-gadget-host/src/lib.rs`): `open-settings` opens the
gadget's section in Settings, `open-view` calls
`HostServices::show_launcher_with_gadget_view`, and `rerun-query`,
`report-problem` and `clear-problem` go to the host as from any call. Every other effect is
dropped with a `gadget.effect` warn record. A failed call is an error
record `gadget.shortcut`. The app shows the launcher on the view the
request names, with its argument and query (ADR 0005).

### Shortcut reactor

`GadgetHost::start_shortcut_reactor` spawns a Tokio async task that
loops on an `mpsc::Receiver<()>`. When `notify_shortcut_change()`
sends a signal (non-blocking `try_send` with capacity 1, so rapid
changes coalesce), the reactor drains any further pending signals via
`try_recv`, then calls `register_all_shortcuts`.

The signal is sent from two places:

- The settings dispatch, when `host.is_key_watched(&key)` returns true.
- The gadget slot's handler, after it applied an `enabled.<id>` change
  (enabling/disabling a gadget may add or remove its shortcuts).

`watched_keys: HashSet<String>` is populated during
`initialize_and_start` with `"global_shortcut"`, all
`"enabled.<id>"` keys, and all
`"gadgets.<id>.<shortcut.settings_key>"` keys.

## Settings window

The Settings window draws each gadget's page from data (ADR 0015): host
pages are built in Rust, native gadgets return theirs from
`Gadget::settings_page`, and WASM gadgets declare theirs in
`[settings-page]` of the manifest
(`gadgets/gadget-manifest/src/page.rs`). The window reads and
writes through the `SettingsModel` described above, so a write in one
window shows in the others through the same model.

A gadget opens its own settings by answering an action with the
`open-settings` effect (`Cmd::open_settings()` in the SDK), typically
for the command of a "configuration required" entry's `primary`
action, as ZeroTier's "token not configured" entry does.
`GadgetHost::execute` answers it with
`HostServices::show_settings(Some(gadget_id))`, which opens the
Settings window with that gadget id as the start section, and hides the
launcher. A gadget id
that matches no gadget opens `Destination::FALLBACK`
(`crates/torchsnap-app/src/windows/settings/destination.rs`).
