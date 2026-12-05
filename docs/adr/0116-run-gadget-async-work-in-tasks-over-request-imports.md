# 116. Run gadget async work in tasks over request imports

Date: 2026-11-20

## Status

Accepted

Amended by [130. Give the gadget API 0.11 its shape and the manifest ids and permissions](0130-give-the-gadget-api-0-11-its-shape-and-the-manifest-ids-and-permissions.md)

## Context

Gadget code that waits on the network or a command must not block the
gadget's lane, and a gadget view must keep answering events meanwhile.
The component model's own async is not usable at the pinned wasmtime:
49.0.5 has it behind the `component-model-async` feature, calls its
support "very incomplete", and needs concurrency support compiled in,
while core builds wasmtime with `component-model` and `winch` only.

A gadget's instance and store live as long as the gadget is enabled, so
a future that waits can sit in guest memory between two guest calls.

An async export would need the host to keep a table of pending calls
with a deadline each and match a late completion to the call. It would
also change every caller: `enable` runs under the slot's lifecycle lock,
quit waits for `disable`, and a view's `update` held across an await
either blocks every other event or lets events interleave mid-update.

## Decision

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

**Requests.** A request is one awaited capability call. The guest starts
it through the interface of the capability: `http.start`, `command.start`,
`website-metadata.start-fetch` or `requests.start-sleep`, each returning
a request id at once. The host runs the work off the store and queues a
`completed(request)` event. The SDK then reads the outcome with
`http.take`, `command.take` or `website-metadata.take-fetch`, and the
executor resumes the awaiting future. Dropping a waiting future calls
`requests.cancel`. A gadget that imports `http` or `command` without its
grant is refused at load, since the interface that starts the work is
gated.

- A start runs the grant check of its capability (the HTTP origin check,
  the command matcher). A refused start returns a `start-error` at once:
  `permission-denied`, `invalid-argument`, `busy`, `not-in-call` or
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
  A panic in a task is a guest trap and takes the crash path of ADR 112.

**Local capabilities stay synchronous.** A settings read, a SQL query or
statement, a clipboard write, an asset read and a file read are plain
calls. A synchronous call blocks only the calling gadget's own lane, a
thread of core's blocking pool, never the UI thread. An awaitable twin
such as an `_async` function of the SQL module is added when a gadget shows a call long
enough to need one.

**The blocking network and command imports go with R3.** The blocking
`http.fetch`, `command.run` and the `blocking` mode of
`website-metadata.lookup` leave the WIT in the step that introduces the
requests and gadget-scope tasks, and every gadget that calls them moves to
tasks in that step. An action that waited for its work and then dismissed
now answers at once with `dismiss` and lets a task do the work. The
launcher closes at Enter, and a failure goes to the gadget's console.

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

## Consequences

A gadget can start a task from any synchronous entry point, so the host
keeps one start-wait-finish protocol for all callers instead of one per
export.

The request outcome is read through `torchsnap:host` imports and not
carried in the `completed` event, because the event is a `torchsnap:gadget`
type and a package may not use a type of the other (ADR 115).

A cancelled command request needs an async twin of the command
capability's `run` that owns its spawn directories, spawns with
`kill_on_drop` and kills the child with grace on cancel. Today `run` does
not, so a dropped future would orphan the child.

Removing the blocking imports is a minor version of the packages while
both are at 0.x (ADR 115).
