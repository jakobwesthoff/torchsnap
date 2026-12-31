# 12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off

Date: 2026-04-05

## Status

Accepted

Amends [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md)

Amended by [56. Run a gadget's periodic work from its timer subscriptions on one service that spreads all recurring work over the wall clock](0056-run-a-gadget-s-periodic-work-from-its-timer-subscriptions-on-one-service-that-spreads-all-recurring-work-over-the-wall-clock.md): a crash stops the gadget's timers with its lane, as there is no scheduler to stop.

Amended by [91. Keep one status record per gadget in the host and offer it as a watch channel](0091-keep-one-status-record-per-gadget-in-the-host-and-offer-it-as-a-watch-channel.md): `GadgetHost::status` offers one status record per gadget as a watch channel, in place of `enable_failures`.

Amended by [100. Keep the gadget with the app's commands always on](0100-keep-the-gadget-with-the-app-s-commands-always-on.md): the Torchsnap Commands gadget cannot be turned off, and the host sets its `enabled.<id>` to true at every start.

Amended by [108. Wait for the disable of every running gadget at exit](0108-wait-for-the-disable-of-every-running-gadget-at-exit.md): the exit waits for the `disable()` of every running gadget, and `Gadget::has_disable` is gone.

Amended by [115. Start a crashed gadget again and turn it off at its fourth crash within an hour](0115-start-a-crashed-gadget-again-and-turn-it-off-at-its-fourth-crash-within-an-hour.md): a crashed gadget starts again by itself, and only its fourth crash within an hour turns it off.

Amended by [129. Keep the user's switch when a gadget crashes](0129-keep-the-user-s-switch-when-a-gadget-crashes.md): a crash leaves `enabled.<id>` as the user set it, so the gadget is off only until Torchsnap starts again, and Settings show the crash beside a switch that is on.

Amended by [130. Lock a gadget's switch while the gadget starts](0130-lock-a-gadget-s-switch-while-the-gadget-starts.md): the switch in Settings is locked while the gadget starts, so the user can't turn the gadget off during a start or a Retry.

## Context

Each gadget used to manage its own enable state: a flag, a settings key and
a thread that watched the setting. That repeated about thirty lines of
boilerplate per gadget and behaved differently from gadget to gadget. A gadget
whose `setup()` ran once could not be switched on again without a restart.

Wasmtime poisons the store of a component when a call into it fails inside
wasmtime: a trap in the guest (a panic is one, as the gadgets build with
`panic = "abort"`), an error from a host import, or a value that does not
lower or lift. Every later call into that instance fails with "cannot enter
component instance". The guest's own `Err(string)` answer is not such a
failure.

Outside `enable()`, the bridge logged or returned that error and kept the
instance. The gadget stayed enabled and dead: it dropped out of every search
without a visible error, and resources
the host holds for it stayed held.

The startup `enable()` ran outside the slot's dispatcher, and the exit called
`disable()` of every gadget directly. A switch-off could therefore run
`disable()` while `enable()` was still running, and the exit could finish
with a gadget enabled whose `disable()` never ran.

## Decision

**The host owns the enable state.** A gadget has `enable()` and `disable()`,
which the host may call many times in the gadget's life. The stored setting
`enabled.<id>` is the user's choice. It lives at the top level of the settings
store, not under `gadgets.<id>.*`, and a gadget cannot read or write it. The
host wraps each gadget in a slot that holds the runtime flag, and a gadget
learns of its own settings through `setting_changed(key, value)` instead of a
thread of its own. The slot's dispatcher is described in ADR 13.

**A failed `enable()` is shown, not stored.** A failed `enable()` does not
change `enabled.<id>`. The host deactivates the gadget, logs the error and
keeps its text (`{e:#}`) per gadget id. `GadgetHost::enable_failures()` serves
the kept errors. A gadget that failed at startup has its shortcuts registered
again without it. The Settings page of the gadget shows a banner
"<name> failed to start: <reason>" while the switch is on. Turning the
gadget off removes the error, and turning it on calls `enable()` again with
the earlier error removed when that call starts. A failure is kept only while
the gadget is still meant to run: a gadget the user turns off while `enable()`
runs keeps no error. The stored setting and the runtime flag can differ, and
the page shows that state.

**The banner has a Retry.** It calls `GadgetHost::retry_enable`, which starts
the gadget as switching it on does, through the gadget's settings dispatcher.
The call acts only while the stored `enabled.<id>` setting is on. While it
runs the banner reads "Retrying <name>...", and a gadget the user turns off
meanwhile is turned off again afterwards. The reason is the gadget's own
message when the error chain carries a `GadgetMessage`: what a WASM gadget's
`enable()` returned, or the root cause of a guest trap. Any other error shows
as its whole chain. The log keeps the whole chain in every case.

**A crashed gadget is turned off.** A failed guest call is a `GuestCallFailed`. Its `Display` is the step and the
root cause on one line, which the launcher footer shows. The wasmtime error
with its backtrace is kept in a private field read through `cause()` and is
not the error's `source()`: anyhow's `{:#}` prints the `source()` chain, and
the backtrace spans several lines. This departs from ADR 41's rule that a
cause is the `#[source]` of the error that wraps it.

The bridge tears a crashed gadget down at once. The instance is taken out of
its slot, and taking it decides who tears down, so a crash and a disable at
the same moment tear down once. The lane closes, which stops the gadget's
timers (ADR 56), `clear_caps` runs, and
the guest's `disable()` is not called. One `gadget.crash` record carries the
cause and the backtrace. The bridge tells the host through a hook that the
host hands in when it builds the gadget.

Every end of an instance, a crash, a disable or a failed start, rolls back an
SQL transaction the gadget began with its own `BEGIN` and left open, and
writes a warning record. A call that traps or is stopped between the
gadget's `BEGIN` and `COMMIT` would otherwise leave its writes pending on
the connection.

The host turns the gadget off in the stored settings: it writes
`enabled.<id> = false`, saves, announces the key, and removes the gadget's
shortcuts. The cause is kept in memory per gadget. The launcher notice says
"<gadget> crashed and was turned off", and Settings show the cause beside the
off switch, until the gadget is turned on again or the app restarts. Turning
it on starts a fresh instance. A crashed gadget is not restarted
automatically.

Each slot has a lifecycle lock that is held for every change delivered to the
gadget, an `enable()` included. Startup goes through the slot as a `Start`
change, delivered by `GadgetHost::start_gadgets` once the host is shared, so
a switch-off that arrives while `enable()` runs waits for it. A slot also
records whether its gadget runs: `enable()` returned and no `disable()` or
crash followed. A start and a `disable()` follow that record and not the
`enabled` flag, which is set before the first start.

The exit stops every slot from taking changes and starts every gadget's
shutdown. It then disables the gadgets side by side, one thread each: each
thread takes the lifecycle lock of a gadget that has a `disable()` to run
(`Gadget::has_disable`, true unless a gadget says otherwise) and calls
`disable()` when the gadget runs. A gadget without a `disable()` is not
waited for. All gadgets share one deadline, the teardown limit of 10 seconds
(`TEARDOWN_LIMIT`), after which the host cuts the running call of every
gadget that is still busy. A `disable()` waits for a running call of its
gadget until that deadline or, for a user switch-off, the teardown limit
(ADR 44).

Core writes the user's switch key `enabled.<id>` for a crash, besides its own
keys, and the known limit of ADR 39 for the quit write applies to that write
too. Quit blocks the main thread until every running gadget that has a
`disable()` is disabled, after an `enable()` in flight has finished.

## Consequences

The cause of a crash is not stored. After a restart the gadget is off without
a note.
