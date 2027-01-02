# 44. Run a gadget's calls on a lane and its async work in tasks

Date: 2026-11-20

## Status

Accepted

Builds on [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Amended by [5. Run launcher views as gadget sessions](0005-run-launcher-views-as-gadget-sessions.md): an open view is a session with events of its own on the lane, at most 8 for a gadget.

Amended by [56. Run a gadget's periodic work from its timer subscriptions on one service that spreads all recurring work over the wall clock](0056-run-a-gadget-s-periodic-work-from-its-timer-subscriptions-on-one-service-that-spreads-all-recurring-work-over-the-wall-clock.md): one service spreads the gadgets' timers over the wall clock, and the `scheduled` event is gone.

Amended by [77. Let gadgets open and copy only within 30 seconds of a user action](0077-let-gadgets-open-and-copy-only-within-30-seconds-of-a-user-action.md): a settings action carries a stamp, and opening or copying needs a user action in the last 30 seconds.

Amended by [99. Ship the system commands as a gadget over a system-actions interface](0099-ship-the-system-commands-as-a-gadget-over-a-system-actions-interface.md): the actions of the computer are requests in the same table as HTTP requests and commands.

Amended by [104. Match the catalogs again when a gadget publishes a new one](0104-match-the-catalogs-again-when-a-gadget-publishes-a-new-one.md): a newly published catalog is matched against the query on screen, at most once in 250 ms.

Amended by [120. Let a gadget with a permission of its own learn of every clipboard change](0120-let-a-gadget-with-a-permission-of-its-own-learn-of-every-clipboard-change.md): a gadget can subscribe to the clipboard and gets the event `clipboard-changed` for each copy.

Amended by [123. Run every gadget as a WASM component](0123-run-every-gadget-as-a-wasm-component.md): a view's tasks always run inside its component, and the `send-tasks` feature is gone.

Amended by [130. Lock a gadget's switch while the gadget starts](0130-lock-a-gadget-s-switch-while-the-gadget-starts.md): only a quit cuts a start, and a turn-off no longer blocks the thread that delivers settings changes.

Amended by [137. Judge effects in one place and answer the launcher with a type](0137-judge-effects-in-one-place-and-answer-the-launcher-with-a-type.md): the host judges every call by one table, the launcher gets one typed answer to a result action, and a view's drops are `gadget.effect` records too.

Amended by [133. Let every gadget read and transform pictures in the host](0133-let-every-gadget-read-and-transform-pictures-in-the-host.md): a transformation of a picture is one more kind of request, on the pool that decodes pictures.

Amended by [143. End every call the user starts in one place and call its failure fail](0143-end-every-call-the-user-starts-in-one-place-and-call-its-failure-fail.md): the effect `show-message` is called `fail`, and a shortcut honours it.

Amended by [144. Part the effects of a call without a result type and ask the launcher with requests](0144-part-the-effects-of-a-call-without-a-result-type-and-ask-the-launcher-with-requests.md): the host checks the age of a stamp no second time when it applies the effects, and a background call asks the launcher with a `LauncherRequest`.

## Context

Gadget code that waits on the network or a command must not block the
gadget's lane, and a gadget view must keep answering events meanwhile.
The component model's own async is not used. Wasmtime 49.0.5 had it
behind the `component-model-async` feature, called its support "very
incomplete" and needed concurrency support compiled in. The runtime builds
wasmtime 52 with `async`, `component-model` and `cranelift` and without that
feature.

A gadget's instance and store live as long as the gadget is enabled, so
a future that waits can sit in guest memory between two guest calls.

An async export would need the host to keep a table of pending calls
with a deadline each and match a late completion to the call. It would
also change every caller: `enable` runs under the slot's lifecycle lock,
quit waits for `disable`, and a view's `update` held across an await
either blocks every other event or lets events interleave mid-update.

Task messages, timer ticks and setting changes reach the
gadget without a user event beside them, from several threads, and a user
action can wait on any of them. A gadget that is turned off while one of
its calls runs would otherwise wait for the call's whole limit, up to 120
seconds (ADR 45).

## Decision

All values are first values.

### Tasks and requests

**No export is async and no trait method is an `async fn`.** Each export
answers now and may start a task. Code that waits runs inside the task.

**Tasks.** A task is a future in the guest. `Cmd::run(key, async { .. })`
starts one whose result lands in a capability, so it produces no message.
`Cmd::task(key, async { .. })` starts one that ends in a message for
`update`, for work that changes state. A task awaits awaitable
capabilities such as `http::fetch`. A small executor in the SDK,
about 200 lines, polls tasks only inside a guest call made for their
owner. Tasks never cross the WIT. A new task under a running key of the
same owner drops the old one, which cancels what it waited on.

**Requests.** A request is one awaited capability call. The guest starts it
through the interface of the capability, such as `http.start` or
`website-metadata.start-fetch`, or through `requests.start-sleep` for a
wait. Each returns a request id at once. The host runs the work off the
store and queues a `completed(request)` event. The SDK then reads the
outcome with the `take` call of the same interface, such as `http.take`, and
the executor resumes the awaiting future. Dropping a waiting future calls
`requests.cancel`. A gadget that imports `http` or `command` without its
grant is refused at load, since the interface that starts the work is gated.

- A start runs the grant check of its capability (the HTTP origin check,
  the command matcher). A refused start returns a `start-error` at once:
  `denied`, `invalid-argument`, `busy`, `not-in-call` or
  `other`.
- Request ids are minted per gadget. `cancel` and `take` calls look an id up
  by the calling gadget, and a foreign id behaves like an unknown one.
- A request is owned by the gadget or by the session whose call started
  it. Closing a session cancels its requests on the host, also when the
  view's `close` never runs, and a start that a call of a session the
  launcher closed makes is refused. When the gadget is turned off, the sessions
  end first and the table then cancels everything and refuses every start, so
  a call that is still running starts nothing from that moment.
- The host caps network requests per gadget across its sessions (4 running
  and 32 waiting) and sleeps per owner (16 per session and 16 at gadget
  scope, at least 50 ms each).
  An awaited HTTP request defaults to a 10 s timeout and may ask for up
  to 5 minutes. A sleep is
  one-shot, and something that repeats is a subscription.
- Errors are values: `RequestError` is `Rejected(StartError)`, `Failed(E)`
  or `Lost`, where the host kept no outcome, and it can grow.
  A panic in a task is a guest trap and takes the crash path of ADR 12.

**The blocking imports are gone.** The WIT has no blocking `http.fetch` or
`command.run`, and `website-metadata.lookup` has no `lookup-mode`. `http`
and `command` are interfaces of non-blocking `start` and `take` calls.
`website-metadata.lookup` reads the cache only: it answers `pending` on a
cold cache and starts no fetch, and `website-metadata.start-fetch` is the
only call that fetches. An action that waited for its work answers at once
with `dismiss` and lets a task do the work. The launcher closes at Enter,
and a failure goes to the gadget's console.

**Local capabilities stay synchronous.** A settings read, a SQL query or
statement, a clipboard write, an asset read and a file read are plain
calls. A synchronous call blocks only the calling gadget's own lane, a
thread of core's blocking pool, never the UI thread. An awaitable twin of
one is added when a gadget shows a call long enough to need one.

**Tasks of views.** `Cmd::task` and `Cmd::run` in a view's `open` and
`update` start tasks that belong to the view's session. The SDK polls a
session's tasks only in calls made for that session, after each event and
once for a call without events, for at most 64 rounds a call; the message
of a finished task reaches the view's `update` before the next event of
its batch. A request a task starts inherits the stamp of the call that
started it, for 30 minutes, and a sleep never lends one. Tasks started
through `to_gadget` belong to the gadget scope and start without the
view's stamp.

A task that wakes a task of another owner makes the host call that owner
without events. The host reads the first 8 entries of a result's `wake`,
ignores unknown, foreign and closed sessions, and applies a discarded
result's `wake` too. Eight such wakes since the last call that carried an
event run at once and the others wait for a 50 ms floor; a session that
names itself waits for the floor each time; the console says so at 200.
Closing a view drops its tasks, which can wake a task of the gadget, so
the host calls the gadget once after a view's `close` when the component
exports `gadget-events`.

A native view's tasks run on core's runtime. The model crate asks for
`Send` futures when its `send-tasks` feature is on, which core turns on
(the app gets it through core). A replaced key, a cancel and a closed session abort a task at
its next await; its output carries no stamp, and a panic in it ends the
session as a panic in the view's `update` does.

### The lane

**One lane per gadget.** A gadget's calls into `gadget-events` (`update` and
`stats`) run one at a time on its lane. An action, a settings action, a
shortcut press each run alone in their own `update` call. Ticks, setting changes and request completions that wait together run
in one `update` call, oldest first. A completion bounds coalescing: a tick or
setting change after it does not replace one of the same key before it. Both
run in the same call, in arrival order. `query.answer` is a direct call and does
not go through the lane.

A caller that waits for a lane call waits at most 3 seconds for the call to
start; a call that has not started by then is removed and never runs. Once it
has started, the caller waits 10 seconds plus 2, the slow time of a
`gadget-events` call and a margin, not the call's limit of 120 seconds, and
then reads "The gadget is still working on it". A call whose caller gave up
keeps running. When it answers, its effects are judged as a background call's
under the call's stamp (`show-message` and `dismiss` while the launcher is
shown and nothing happened since, `rerun-query` and the problem effects
always), and one warn record names the effects applied and dropped.

A gadget that asks to be called again (`wake-gadget`) is called no earlier
than 50 ms after its last call returned. After 200 such calls in a row the
host writes one warn record.

**Class of the calls.** `update`, `stats`, `enable` and `query.describe` get
the 120 second limit and the 10 second slow time of ADR 45. `query.answer`
and the calls of the `ui` export, `ui.describe` included, get 60 seconds and
2 seconds. A looping action handler is therefore reported slow at 10 seconds
and cut at 120 seconds; its caller gave up after 12.

**Stamps.** Every event a user caused in the launcher or by a shortcut (an
action, a shortcut press) carries the number of that interaction. A settings
action carries none, so the requests it starts have no stamp. A request
starts with the stamp of the call that starts it, and its completion carries
the stamp until 30 minutes after the interaction, the longest a command may
run, so the result of any request may still show a message or dismiss the
launcher; the launcher acts on those only while it is shown and no later
interaction happened. The window is for `show-message` and `dismiss` only: a
check that an opener or clipboard call answers a user action needs a short
window of its own. A sleep's completion, a tick and a setting change carry
none. The host checks the
expiry when a completion is queued, when it is drained and when its effects
are applied.

A tick batched with a stamped completion runs under that stamp.

**Effects.** The host honours the first `show-message`, `rerun-query`,
`report-problem` and `clear-problem` from a settings action. `open-settings` is dropped
silently, and every other effect, a second `show-message` included, with one
`gadget.effect` warn per kind. A background call without a stamp honours
`rerun-query`, `report-problem` and `clear-problem`. With a live stamp it also honours
`dismiss` and `show-message`. `close-view`, `set-query` and `select` are always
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
call the gadget: it reads the list the gadget published (ADR 46).

**Turning a gadget off.** A turn-off closes the lane: queued calls are
dropped, timers stop and the open requests are cancelled. The host then waits
up to the teardown limit for the running call: `TEARDOWN_LIMIT`, 10 seconds,
the time a gadget has to save, clean up and finish, whether it is turned off,
uninstalled, updated or the app quits. A call that is still running is cut: an
abort flag stops a guest loop at the next 50 ms epoch tick, a WASI wait and a
SQL statement end on it, an `opener` call kills `/usr/bin/open` and its process
group, and the host waits 1 second more. A gadget that
still has not stopped gets one warn record, and its capabilities are released
on a thread the host waits for at most 1 second more. A user disable
therefore takes at most about 12 seconds. A call that has run for more than 2
seconds, on the lane or directly, is not waited for: the abort goes out at
once, for a user disable as for quit. The thread that delivers a settings change is blocked for that
time. The 12 seconds a caller of an action waits for its call to answer
(the slow time of a long call, 10 seconds, plus a margin of 2) is a
separate number and does not follow `TEARDOWN_LIMIT`.

A turn-off or quit while the gadget starts cuts the start. A start cut
before its database opens opens none; one cut while its migrations run ends
them as it ends a SQL statement (ADR 45), within the abort window, and the
start fails with "the gadget was turned off while it started" without an
error record.

Quit begins the shutdown of every gadget first. Before it waits, it closes
every window and deactivates the tray: the tray icon stays, every menu item
is hidden, and clicks on the icon are ignored. It then disables the gadgets
side by side, one thread each, under one shared deadline, the teardown
limit. When the deadline passes, the host cuts the running call of every
gadget that is still busy at the same moment, so the 1 second waits for the
cut overlap. A gadget with no call running is not cut. `TEARDOWN_LIMIT` is
also the limit of a teardown call, `disable` and a view's `close`.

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
the bundled gadgets' prefixes (ADR 47). Settings list each prefix of a running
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
what is wrong".

## Consequences

A gadget can start a task from any synchronous entry point, so the host
keeps one start-wait-finish protocol for all callers instead of one per
export.

The request outcome is read through `torchsnap:host` imports and not
carried in the `completed` event, because the event is a `torchsnap:gadget`
type and a package may not use a type of the other (ADR 26).

A cancelled command request kills the child and its process group, with a
grace between the terminate and the kill signal, and dropping the future
of a command kills the child.

A looping `update` of a gadget runs until the 120 second limit while a
shortcut or action waits behind it, and the awaiting caller gives up after 3
seconds when it has not started. Searches skip the gadget meanwhile.

A user disable of a stuck gadget keeps the thread that delivers settings
changes busy for up to about 12 seconds. A turn-off waits up to 10 seconds
for a running call that has run for less than 2 seconds.

A quit of idle gadgets lasts as long as the slowest `disable()`, at most 10
seconds. A gadget whose running call is cut at the deadline still runs its own
`disable()` afterwards with its own 10 seconds, so a quit can last longer than
10 seconds in that case.

Windows are removed in the quit's own turn. Whether macOS has taken them off
the screen before the main thread blocks is not checked.

`website-metadata.start-fetch` cannot be aborted: a cancelled lookup that has started keeps
a blocking-pool thread until its fetch ends.
