# 13. Coalesce a gadget's settings changes and drain them through one handler without a lost wakeup

Date: 2026-04-05

## Status

Accepted

Amended by [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md): the app writes a setting 150 ms after its last change, so a rapid series reaches the dispatcher as one value.

Amended by [130. Lock a gadget's switch while the gadget starts](0130-lock-a-gadget-s-switch-while-the-gadget-starts.md): the thread that hears of a settings change only queues it, and the blocking pool applies it; only a Retry still applies changes on its own thread.

## Context

When the host routes settings changes to a gadget, rapid changes such as a
slider being dragged produce many events for one key in quick succession.
Without deduplication every intermediate value reaches the gadget as a full
callback, and a slow callback lets later changes pile up or run out of order.

`handle_setting_changed` has two callers. The settings-changed listener runs
on a tokio worker, and the Retry of a failed gadget start (ADR 12) runs on a
`spawn_blocking` thread.

An earlier dispatcher held a `work` mutex for the whole drain and kept the
queue under a second mutex. A drain took an empty batch, released the queue
and only then released `work`. A caller that enqueued in between found `work`
held, returned, and left its change in the queue with no drain to take it
until the next change to that gadget.

Each gadget slot had one dispatcher, and the host passed it one callback for
`enabled.<id>` changes and another for `gadgets.<id>.*` changes. Whichever
caller drained ran its own callback over the other kind's changes too: a
setting change made while a Retry started the gadget was skipped, and a Retry
that came while a setting change was being delivered reached the gadget as a
setting named `enabled.<id>` and did not start it.

## Decision

**A `CoalescingDispatcher` per gadget slot** (`torchsnap_base::settings`) queues
`(key, value)` pairs. `enqueue(key, value)` removes any queued entry with the
same key and appends the new one at the end, so same-key changes coalesce to
the latest value and different keys keep the order in which they were
enqueued. A gadget never sees an intermediate slider position.

**One drain at a time, without a lost wakeup.** The queue and a `draining`
flag sit under one mutex. `dispatch()` returns at once when `draining` is set.
Otherwise it sets the flag and drains. When the drain finds the queue empty,
it clears the flag in that same critical section, and nothing after that point
touches the flag. A change is therefore either in the queue when the drain
looks, or enqueued after the drain stopped, in which case the enqueuing
caller's own `dispatch()` starts a new drain. The queue lock is never held
while a callback runs, so a callback may enqueue.

**One handler per slot.** The queue key of a slot names the kind of change:
the switch, or one of the gadget's settings by its relative key. Every
dispatch of a slot runs the slot's one handler, which applies a switch change
and then signals the shortcut reactor, or delivers a setting change to the
gadget. The slot holds the host's enable failures and the reactor's sender
itself, so the handler is the same whichever caller drains. A drain runs on
the thread of the caller that started it and runs every queued change there.

A panicking callback is not caught: the flag stays set and the dispatcher
delivers nothing more to that gadget.

## Consequences

A caller can return before its change is applied, when another caller is
draining. That drain applies it, and this includes Retry.

Changes submitted through a slot, by the listener and by Retry, never overlap
each other and keep the order in which they were enqueued. The `disable()`
calls at exit do not go through the slot (ADR 12).
