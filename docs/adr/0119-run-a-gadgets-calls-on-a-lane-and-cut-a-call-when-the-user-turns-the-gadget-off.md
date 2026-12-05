# 119. Run a gadget's calls on a lane and cut a call when the user turns the gadget off

Date: 2026-11-20

## Status

Accepted

Amended by [130. Give the gadget API 0.11 its shape and the manifest ids and permissions](0130-give-the-gadget-api-0-11-its-shape-and-the-manifest-ids-and-permissions.md)

Amended by [124. Run launcher views as gadget
sessions](0124-run-launcher-views-as-gadget-sessions.md) (view sessions run on the lane)

Builds on [116. Run gadget async work in tasks over request
imports](0116-run-gadget-async-work-in-tasks-over-request-imports.md) and
[118. Bound what a gadget guest may
use](0118-bound-what-a-gadget-guest-may-use.md).

## Context

A gadget's async work runs in tasks over the `requests` imports (ADR 116).
Task messages, timer ticks, setting changes and scheduled tasks reach the
gadget without a user event beside them, from several threads, and a user
action can wait on any of them. A gadget that is turned off while one of its
calls runs would otherwise wait for the call's whole limit, which ADR 118
puts at 90 or 150 seconds when the call is blocked in a WASI wait.

## Decision

All values are first values.

**One lane per gadget.** A gadget's calls into `gadget-events` (`update` and
`stats`) run one at a time on its lane. An action, a settings action, a
shortcut press and a scheduled task each run alone in their own `update`
call. Ticks, setting changes and request completions that wait together run
in one `update` call, oldest first. A completion bounds coalescing: a tick or
setting change after it does not replace one of the same key before it. Both
run in the same call, in arrival order. `query.answer` is a direct call and does
not go through the lane.

A caller that waits for a lane call waits at most 3 seconds for the call to
start; a call that has not started by then is removed and never runs. Once it
has started, the caller waits 10 seconds plus 2, the slow time of a
`gadget-events` call and a margin, not the call's limit of 120 seconds, and
then reads "the gadget is still working on it". A call whose caller gave up
keeps running. When it answers, its effects are judged as a background call's
under the call's stamp (`show-message` and `dismiss` while the launcher is
shown and nothing happened since, `rerun-query` and the problem effects
always), and one warn record names the effects applied and dropped.

A gadget that asks to be called again (`wake-gadget`) is called no earlier
than 50 ms after its last call returned. After 200 such calls in a row the
host writes one warn record.

**Class of the calls.** `ui.describe`, `update` and `stats` get the 120 second
limit and the 10 second slow time of ADR 118. A looping action handler is
therefore reported slow at 10 seconds and cut at 120 seconds; its caller gave
up after 12.

**Stamps.** Every event a user caused in the launcher or by a shortcut (an
action, a shortcut press) carries the number of that interaction. A settings
action carries none, so the requests it starts have no stamp. A request
starts with the stamp of the call that starts it, and its completion carries
the stamp until 30 minutes after the interaction, the longest a command may
run, so the result of any request may still show a message or dismiss the
launcher; the launcher acts on those only while it is shown and no later
interaction happened. The window is for `show-message` and `dismiss` only: a
check that an opener or clipboard call answers a user action needs a short
window of its own. A sleep's completion, a tick, a
setting change and a scheduled task carry none. The host checks the
expiry when a completion is queued, when it is drained and when its effects
are applied.

A tick batched with a stamped completion runs under that stamp.

**Effects.** The host honours the first `show-message`, `rerun-query`,
`report-problem` and `clear-problem` from a settings action. `open-settings` is dropped
silently, and every other effect, a second `show-message` included, with one
`gadget.effect` warn per kind. A background call without a stamp honours
`rerun-query`, `report-problem` and `clear-problem`. With a live stamp it also honours
`dismiss` and `show-message`. `close`, `set-query` and `select` are always
dropped at gadget scope, and `open-view` and `open-settings` need a stamp of
a direct call. The launcher acts on a `dismiss` or a `show-message` only while it is
shown and no interaction happened since the stamp (a show, a new query or the
reset a hide makes, an action run, a pointer selection). The message shows in
its footer under the gadget's name.

**Settings action.** The `show-message` effect of a settings action is the
action's failure: Settings show it as a red error under the item that stays
until the next run.

**Busy gadget.** While a call of the gadget, a lane call or a direct one
such as a search, has held the gadget's store for more than 500 ms,
`query.answer` of that gadget is skipped, and so is every `query.answer` while the gadget
starts. Every search that waits behind a call that does not end keeps a
blocking-pool thread until the call's limit, so only the searches of those
500 ms wait; a shorter call is waited for, and the query typed last still
gets the gadget's answer. A skipped search is owed: when the gadget's last
running call ends, or its start, the host searches the gadget again for the
query on screen as a `rerun-query` does. The host counts a gadget that
answered nothing as asked, so that refresh runs. The catalog search does not
call the gadget: it reads the list the gadget published (ADR 121).

**Turning a gadget off.** A turn-off closes the lane: queued calls are
dropped, timers stop and the open requests are cancelled. The host then waits
up to 3 seconds for the running call. A call that is still running is cut: an
abort flag stops a guest loop at the next 50 ms epoch tick, a WASI wait and a
SQL statement end on it, an `opener` call kills `/usr/bin/open` and its process
group, and the host waits 1 second more. A gadget that
still has not stopped gets one warn record, and its capabilities are released
on a thread the host waits for at most 1 second more. A user disable
therefore takes at most about 5 seconds. A call that has run for more than 2
seconds, on the lane or directly, is not waited for: the abort goes out at
once, for a user disable as for quit. The thread that delivers a settings change is blocked for that
time.

A turn-off or quit while the gadget starts cuts the start. A start cut
before its database opens opens none; one cut while its migrations run ends
them as it ends a SQL statement (ADR 118), within the abort window, and the
start fails with "the gadget was turned off while it started" without an
error record.

Quit begins the shutdown of every gadget first, then waits for all of them
under one shared deadline of 3 seconds. When the deadline passes, the host
cuts the running call of every gadget that is still busy at the same moment,
so the 1 second waits for the cut overlap. A gadget with no call running is
not cut. Quit with several stuck gadgets therefore takes about 3 seconds plus
one abort window. A gadget whose call ignores the cut still holds the quit
for its abort window and the bounded release of its capabilities, about 2
seconds, one gadget after another. The rest of each gadget's shutdown also
runs one gadget after another, after the deadline too. A gadget that was
idle at the deadline is not cut, so its own `disable()`, when its turn
comes after the deadline, may run its 2 second teardown limit, and so may
each view `close` it is owed before it. Then the host rolls back an SQL
transaction the gadget left open, which may take 2.25 seconds, and waits
at most 500 ms for its database to close, which took tens of milliseconds
when measured.
`01M7X6VQ9QWJ0ZW5BGDRJWEY5V-overlap-the-quit-steps-that-run-one-gadget-after-another.md`
covers that remainder.

A call that ends after the lane closed settles nothing and arms no timer.

**Effects of the first calls.** `query.describe` runs after `enable`, then the
first `update` with no events, and the lane opens after it. Events and
completions that arrive before it opens wait in the lane. The effects of
`start` and of tasks that finish while it runs return with that first
`update`, judged as `start`: only `rerun-query`, `report-problem` and
`clear-problem` stay.

**Prefixes.** The prefixes the host routes by are the ones the gadget
describes. Two running gadgets that claim the same prefix: a
bundled gadget owns it, else the one that started first, and the other keeps
its other prefixes. At launch gadgets rank by the order the loader listed
them, and a gadget turned on later ranks after every running one. A gadget
that does not ship with the app may not claim a prefix that starts with one of
the bundled gadgets' prefixes (ADR 122). Settings list each prefix of a running
gadget, with the gadget that owns it when it lost it.

**Refresh and problems.** A gadget that asks for `rerun-query` gets its
`query.answer` run again with the arguments of its last keystroke batch. A gadget
refreshes at most once per 250 ms; an ask inside the window runs at its end,
and later asks fold into it. A refresh does not run while that gadget answers
a keystroke, and it is dropped when a newer search began, the gadget is off
or the search ended. The answer reaches the launcher as a `Refreshed`
message that replaces that gadget's rows. When a refresh changes the selected
row, an Enter within 400 ms is dropped and the footer says "Changed, press
again". A reported problem shows under the gadget's switch in Settings, as
text cleaned and cut at 500 characters, until the gadget clears it with
`clear-problem`, is turned off, crashes or starts again. `clear-problem`
removes only that note, not a crash or a failed start, and is honoured
wherever `report-problem` is, in the order of the effects. It is its own
effect case because a blank `report-problem` already means a problem the
gadget has no words for, which Settings show as "The gadget did not say
what is wrong". The case was added to the 0.5.0 `effect` variant before 0.5.0
shipped, so a component built against the earlier 0.5.0 WIT fails the
host's type check of that variant and has to be rebuilt.

**Website metadata.** `website-metadata.lookup` reads the cache only: it
answers `pending` on a cold cache and starts no fetch; `website-metadata.start-fetch` is the
only call that fetches. The `lookup-mode` argument is gone. The blocking
`http.fetch` and `command.run` calls are gone as well, and `http` and
`command` are interfaces of non-blocking `start` and `take` calls, as ADR 0116
decides.

## Consequences

A looping `update` of a gadget runs until the 120 second limit while a
shortcut or action waits behind it, and the awaiting caller gives up after 3
seconds when it has not started. Searches skip the gadget meanwhile.

A user disable of a stuck gadget keeps the thread that delivers settings
changes busy for up to about 5 seconds.

`website-metadata.start-fetch` cannot be aborted: a cancelled lookup that has started keeps
a blocking-pool thread until its fetch ends.
