# 60. Count a gadget call's time limit in wall time and give a gadget one teardown time

Date: 2026-12-03

## Status

Accepted

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

## Context

ADR 45 counted a call's time limit in guest compute. The WASI `poll` and
`pollable.block` calls and the three `opener` calls waited without charge, and
a ceiling of the limit plus 30 seconds counted wall time so that a guest
calling the host in a loop was still stopped. That took two clocks, a guard
every waiting import had to hold, a choice between two deadlines in the SQL
statement, the opener and the WASI waits, and a second stop message. The only
other user of the ceiling, the FTS5 rebuild grant, went with ADR 55.

Only the WASI waits and the opener wait inside a call. Everything that waits
long (requests, commands, website lookups) runs outside the call over the
`requests` imports and costs it nothing. A call that sleeps for tens of
seconds is hung from the user's point of view, and the slow-call report
already treats wall time as the measure.

A gadget also met three numbers for tearing down: a `disable` call of 2
seconds, a wait of 3 seconds for a running call at a turn-off, and a shared
deadline of 3 seconds at quit. At quit the gadgets were disabled one after
another, so the shared deadline did not bound the quit, and the app stayed on
screen while it waited.

## Decision

**One clock.** A call's limit is wall time from its start: 60 seconds for a
quick call, 120 seconds for a long one. The epoch callback, a SQL statement's
deadline, the opener and the WASI waits all read the one deadline, the start
plus the limit. The compute clock, the host allowance, the ceiling and the
second stop message ("ran longer than ... in all, time in calls to the host
included") are removed. A call stopped at its limit reports "ran longer than
its time limit of ...". The slow-call report at 2 and 10 seconds stays.

**One teardown time.** A gadget has 10 seconds to save, clean up and finish,
whether it is turned off, uninstalled, updated or the app quits. The constant
`TEARDOWN_LIMIT` is the limit of a teardown call (`disable` and a view's
`close`), the time a turn-off waits for a running call before it cuts it, and
the shared deadline of the quit. A call that has run for more than 2 seconds
is still cut at once, as ADR 44 says.

**Quit.** The quit begins every gadget's shutdown, then disables the gadgets
side by side, one thread each, under the one shared deadline. At the deadline
the host cuts every call that still runs. Before it waits, the quit closes
every window and deactivates the tray: the tray icon stays, every menu item is
hidden, and clicks on the icon are ignored.

**Turn-off time.** A user disable of a gadget with a running call takes up
to the teardown limit, 1 second after the cut and 1 second to release the
gadget's capabilities: about 12 seconds, where ADR 44 said about 5. The same
holds for the thread that delivers settings changes while it waits for a
stuck gadget. The 12 seconds a caller of an action waits for its call to
answer (ADR 44: the slow time of a long call, 10 seconds, plus a margin of 2)
is a separate number and does not follow `TEARDOWN_LIMIT`.

## Consequences

A gadget that sleeps or waits for the opener inside a call has 60 or 120
seconds in all, where it had that much compute plus up to 30 seconds of
waiting. A bundled gadget does not sleep in a call.

A quit of idle gadgets lasts as long as the slowest `disable()`, at most 10
seconds. A gadget whose running call is cut at the deadline still runs its own
`disable()` afterwards with its own 10 seconds, so a quit can last longer than
10 seconds in that case.

A turn-off waits up to 10 seconds for a running call that has run for less
than 2 seconds, where it waited 3.

Windows are removed in the quit's own turn. Whether macOS has taken them off
the screen before the main thread blocks is not checked here.
