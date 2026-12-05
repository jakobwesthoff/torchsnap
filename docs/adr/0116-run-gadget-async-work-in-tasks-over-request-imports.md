# 116. Run gadget async work in tasks over request imports

Date: 2026-11-20

## Status

Accepted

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
capabilities such as `http::fetch_async`. A small executor in the SDK,
about 200 lines, polls tasks only inside a guest call made for their
owner. Tasks never cross the WIT. A new task under a running key of the
same owner drops the old one, which cancels what it waited on.

**Requests.** A request is one awaited capability call. The guest starts
it through the import `torchsnap:host/requests` (`start-http`,
`start-command`, `start-metadata`, `start-sleep`), which returns at once.
The host runs the work off the store and queues a `completed(request)`
event. The SDK then reads the outcome with `take-http`, `take-command` or
`take-metadata`, and the executor resumes the awaiting future. Dropping
a waiting future calls `cancel`.

- A start runs the same grant check as the blocking capability (the HTTP
  origin check, the command matcher, the `website-metadata` grant). A
  refused start returns an error at once.
- Request ids are minted per gadget. `cancel` and `take-*` look an id up
  by the calling gadget, and a foreign id behaves like an unknown one.
- A request is owned by the gadget or by the session whose call started
  it. Closing a session cancels its requests on the host.
- The host caps requests per gadget (4 running and 32 waiting) and
  sleeps (16 per session and 16 at gadget scope, at least 50 ms each).
  An awaited HTTP request defaults to a 10 s timeout. A sleep is
  one-shot, and something that repeats is a subscription.
- Errors are values: `RequestError` is `Rejected(String)` or `Failed(E)`.
  A panic in a task is a guest trap and takes the crash path of ADR 112.

**Local capabilities stay synchronous.** A settings read, a SQL query or
statement, a clipboard write, an asset read and a file read are plain
calls. A synchronous call blocks only the calling gadget's own lane, a
thread of core's blocking pool, never the UI thread. An awaitable twin
such as `sql::query_async` is added when a gadget shows a call long
enough to need one.

**The blocking network and command imports go with R3.** The blocking
`http.fetch`, `command.run` and the `blocking` mode of
`website-metadata.lookup` leave the WIT in the step that introduces the
requests and gadget-scope tasks, and every gadget that calls them moves to
tasks in that step. An action that waited for its work and then dismissed
now answers at once with `dismiss` and lets a task do the work. The
launcher closes at Enter, and a failure goes to the gadget's console.

Gadget-scope tasks come with that step, and session-owned tasks with the
step that lets views run tasks. The steps are
`01M7V7SY82HR2026EYVXNQ19X6-add-async-work-and-subscriptions-at-gadget-scope-and-remove-the.md`
and
`01M7V7T5YE2ZN2QP09TPMVEACC-let-launcher-views-run-async-tasks-owned-by-their-session.md`,
tracked from
`01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md`.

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
