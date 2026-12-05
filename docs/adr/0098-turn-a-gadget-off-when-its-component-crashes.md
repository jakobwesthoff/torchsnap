# 98. Turn a gadget off when its component crashes

Date: 2026-11-18

## Status

Accepted

Amends [63. Show a failed gadget enable in Settings](0063-show-a-failed-gadget-enable-in-settings.md)

Amends [88. Cross threads through a main-thread queue and reach core through one port per model](0088-cross-threads-through-a-main-thread-queue-and-reach-core-through-one-port-per-model.md)

## Context

Wasmtime poisons the store of a component when a call into it fails inside
wasmtime: a trap in the guest (a panic is one, as the gadgets build with
`panic = "abort"`), an error from a host import, or a value that does not
lower or lift. Every later call into that instance fails with "cannot enter
component instance". The guest's own `Err(string)` answer is not such a
failure.

Outside `enable()`, the bridge logged or returned that error and kept the
instance. The gadget stayed enabled and dead: it dropped out of every search
without a visible error, scheduled tasks failed on every fire, and resources
the host holds for it stayed held.

The startup `enable()` ran outside the slot's dispatcher, and the exit called
`disable()` of every gadget directly. A switch-off could therefore run
`disable()` while `enable()` was still running, and the exit could finish
with a gadget enabled whose `disable()` never ran.

## Decision

A failed guest call is a `GuestCallFailed`. Its `Display` is the step and the
root cause on one line, which the launcher footer shows. The wasmtime error
with its backtrace is kept in a private field read through `cause()` and is
not the error's `source()`: anyhow's `{:#}` prints the `source()` chain, and
the backtrace spans several lines. This departs from ADR 92's rule that a
cause is the `#[source]` of the error that wraps it.

The bridge tears a crashed gadget down at once. The instance is taken out of
its slot, and taking it decides who tears down, so a crash and a disable at
the same moment tear down once. The scheduler stops, `clear_caps` runs, and
the guest's `disable()` is not called. One `gadget.crash` record carries the
cause and the backtrace. The bridge tells the host through a hook the host
installs with `Gadget::set_crash_hook`.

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
shutdown. It then takes the lifecycle lock of each gadget that has a
`disable()` to run (`Gadget::has_disable`, true unless a gadget says
otherwise), one gadget after another, and calls `disable()` on the ones that
run. A gadget without a `disable()` is not waited for. All gadgets share one
deadline of 3 seconds for the calls still running, after which the host cuts
the running call of every gadget that is still busy. A `disable()` waits for
a running call of its gadget until that deadline or, for a user switch-off,
3 seconds (ADR 101).

Amendment to ADR 63: a failed `enable()` leaves the stored `enabled.<id>`
setting on. A gadget that crashes after it started has the setting written
off.

Amendment to ADR 88: core writes the user's switch key `enabled.<id>` for a
crash, besides its own keys, and the known limit of ADR 88 for the quit write
applies to that write too. Quit blocks the main thread until every running gadget
that has a `disable()` is disabled, after an `enable()` in flight has
finished.

## Consequences

The cause of a crash is not stored. After a restart the gadget is off without
a note.
