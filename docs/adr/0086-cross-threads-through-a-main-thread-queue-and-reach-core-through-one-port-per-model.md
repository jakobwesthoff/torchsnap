# 86. Cross threads through a main-thread queue and reach core through one port per model

Date: 2026-11-17

## Status

Accepted

Amends [6. Use cross-window settings store with event-based sync](0006-use-cross-window-settings-store-with-event-based-sync.md)

Amends [26. Use CoalescingDispatcher for serialized settings dispatch](0026-use-coalescing-dispatcher-for-serialized-settings-dispatch.md)
(the settings store gets an ordered writer; the per-slot
`CoalescingDispatcher` that hands a gadget its setting changes stays)

Amended by [92. Run gadget, untrusted-input and opener calls of windows on core's blocking pools](0092-run-gadget-untrusted-input-and-opener-calls-of-windows-on-core-s-blocking-pools.md)

Amended by [94. Turn a gadget off when its component crashes](0094-turn-a-gadget-off-when-its-component-crashes.md)

## Context

In the GPUI build (ADR 73) all UI state lives on the main thread and is
`!Send`, while core runs on tokio threads and calls the host
synchronously through `HostServices` and `ControlHost`. Core's types are
concrete structs, so a window or model built directly on them cannot be
tested without starting core.

Settings had two writers in the Tauri build: the frontend wrote the
store and raised an event per write, and core reacted to each event.
Several components save the same store, and the saves must not interleave.

GPUI gives async quit hooks 200 ms and then cuts them.

`MainThread::ask` must not run on the GPUI foreground, since the
foreground would wait for the closure it has queued for itself. The
platform check `torchsnap_platform::is_main_thread` answers false on
every thread outside macOS, so an `ask` on the foreground there would
block it for the full 2 s timeout. In tests it never matches either: GPUI's
foreground is not the process's main thread in tests, as each
`#[gpui::test]` has a foreground of its own on the test's thread, and
`cargo test` runs tests on several threads.

Core's shortcut reactor called `HostServices::register_shortcuts` inside
an async task. The GPUI adapter answers that call with `ask`, so a tokio
worker waited up to 2 s while the foreground was busy. On a timeout the
adapter reported every shortcut as refused, although the registrations of
the previous round still worked.

## Decision

Two crossings, each in one place of `torchsnap-app/src/bridge/`:

- `MainThread` carries closures from any thread to the GPUI
  foreground. `post` does not wait. `ask` waits up to 2 s; on a
  timeout its queued closure is cancelled and skipped. From quit on,
  `ask` fails and `post` drops its closure. `MainThread::recording()`
  gives tests a queue they drain themselves.
- `pump` feeds a stream into a model on the foreground, and a source
  that produces bursts batches them itself, as the console's collector
  does; `call` and `call_blocking` run work on core's runtime.
  The model keeps each returned task, so dropping the model ends its
  streams and aborts its calls.

Whether the caller is the GPUI foreground belongs to the bridge.
`MainThread` records the id of the thread that created it (`start` runs
inside GPUI's `run` closure, `recording()` on a test's thread), and
`is_current` and the guard in `ask` compare against that id. An `ask` on
the foreground fails at once with `OnMainThread` on every platform. No
process-wide thread id exists, and no function answers the question for
the whole process. A `recording()` queue counts the thread that created
it as its foreground, so tests that run in parallel each have their own
and need no stub. Whether the caller is AppKit's main thread stays in the
platform crate as a macOS-only function. The macOS services use it in
debug assertions that blocking calls stay off that thread. No other
crate calls it, and no stub exists for other platforms.

`ask` is called from the blocking pool or from a plain thread. It is not
called from an async task or from the foreground. No debug assertion
enforces this: `tokio::task::try_id()` returns an id inside
`spawn_blocking` as it does inside an async task (measured on tokio
1.54.1), and tokio has no other public way to tell the two apart.

Each model reaches core through one port trait (`SettingsPort`,
`GadgetsPort`, ...) that takes and returns plain data. `adapters/`
implements the ports over core and is the only module that names core
handle types; `test_support/` has a fake per port.

Two models have no port: the maintenance model holds core's
`FrecencyStore` and `WebsiteMetadataService`, and the welcome window's
model holds `WelcomeState` of `torchsnap-updates`. Their tests run over stores in a temporary
directory and over a real `WelcomeState`. Both are built where the other
adapters are, in `adapters/core.rs`, and handed to the model at start. A
model over a core handle that needs no fake may name the handle, with an
`#[expect(clippy::disallowed_types)]` that states this.

`SettingsModel` is the only writer of the user's changes in the app. Core
writes its own keys (`updates.*`, the gadget settings strip, the welcome
flag, the defaults) through the same save, which `FileSettingsStore`
serialises. A `set` changes
its mirror and notifies at once. The store gets the value through one
ordered writer: the latest value per key, written after 150 ms without
a new `set`, at most one write at a time, one save per write, then one
announcement per key. A window close and quit write at once. Each
write carries a tag: the store announces each key under the tag of the
write that asked for the announcement, and the model recognises its own
announcements by the tags it remembers per key, not by their values. A
failed save keeps the mirror, emits
`SettingsSaveFailed` and stays readable as `save_failure` until a write
of the model succeeds, which emits `SettingsSaved`. The store keeps the
values in memory, so the next save writes them. A save is tried again by
the next change, by `retry_save` and at quit. The quit write carries the
values of the running drain only while its job has not written them, of a
lost drain and of the queue, the queue winning. A drain job that starts
after it writes nothing. The quit write leaves out the values a job has
written, so a write of another component to the same key in between
stays. With nothing to carry it still writes while a save has failed and
after a job whose save failed, which saves the whole store, but not when
the running job's save succeeded.
Each value handed to a drain is remembered with the value the store held
for its key at that moment. A value of a lost drain is handed out again,
and written at quit, only while the store still holds that value or the
value itself; any other value was stored from elsewhere in the meantime,
possibly with its announcement still on the way, and stays. At quit, a
drain whose job has not started has not touched the store, so its values
win over the store as the queue does, except the ones carried over from a
lost drain, which are compared. A job that died inside the write may have
stored its values, so all of them are compared. A write from elsewhere
that restores exactly the remembered value goes unnoticed, and so does
one that lands between a drain's hand-out and its job's write, or between
the quit's read of the store and its write.
The values of a drain whose job was lost are kept apart from the queue
and sent with the next write. A reload after a lag of the subscription
drops them, since the store may hold newer values, and `save_failure`
stays set, so a Retry can succeed although the reverted value was never
saved.

There is no call to switch a gadget on or off. The switch writes
`enabled.<id>` through `SettingsModel`; `GadgetsModel` reads it there.

Host events (`HostServices::emit`) go to a broadcast channel that the
models pump. A gadget's global shortcut runs its handler on core's
blocking pool, never on the main thread.

Core's shortcut reactor runs each registration on the blocking pool and
awaits it, so registrations stay serial and signals that arrive meanwhile
coalesce into one more.

`HostServices::register_shortcuts` returns `Result`. `Err` means the host
could not carry the request out. The outcome is unknown, because a
closure that had started when the `ask` timeout fired still runs to its
end. Core then treats each key by what it knows:

- A key whose shortcut equals the one of the last answered registration
  keeps the state it had.
- A key that is new or changed shows the failure as its rejection.
- The round's own planning problems (missing, invalid, taken) stay.

After such a round the reactor runs one more registration without a
signal. That retry is not retried; the next signal starts over. A round
during quit fails at once, so its retry fails at once too. When the retry
fails as well, the state shown can differ from what the OS holds until
the next change of a shortcut setting.

Quit runs one synchronous shutdown in the quit observer's body: the
closing state, the settings writer's last write, core's shutdown
(website metadata, gadgets, the control socket) and the release of the
single-instance endpoint.

## Consequences

- Every crossing between tokio and the foreground goes through two
  files, and a model test runs on fakes without core.
- A gadget receives rapid changes of one setting once, with the final
  value, about 150 ms after the last change. A change made less than
  150 ms before a crash is lost; quit writes it.
- Quit blocks the main thread until every gadget is disabled.
- A shortcut registration no longer holds a tokio worker while it waits
  for the foreground.
- When the host does not answer a registration in time, a shortcut that
  did not change keeps its state in Settings instead of showing as
  refused, and one more registration follows. After a failed retry,
  Settings can show a state that differs from what the OS holds until
  the next change of a shortcut setting.
- Nothing checks at run time that `ask` stays off async tasks. A call
  from one blocks a tokio worker for up to 2 s.
- A new model that reaches core adds its port, its adapter and its fake.
  Three structs wrap calls of a port or platform trait on core's
  blocking pool and take a `BlockingPool` instead of adding a model of
  their own with a fake of core: `LauncherJobs` (the `LauncherPort`),
  `LoginItemModel` (the platform's `LoginItem`) and `OpenerJobs` (the
  platform's `Opener`). The two models without a port are named above.
