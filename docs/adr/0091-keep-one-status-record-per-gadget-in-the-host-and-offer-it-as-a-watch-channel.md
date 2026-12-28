# 91. Keep one status record per gadget in the host and offer it as a watch channel

Date: 2026-12-27

## Status

Accepted

Amends [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md)

Amends [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md)

## Context

The host kept what is wrong with a gadget in four stores (enable failures,
crash notes, problems and host notes), each with its own lock and callback.
It told the app of a change with `HostServices::emit`, the app put the events
on a broadcast channel, and each of two adapters filtered that channel for its
own event and then read the stores again.

## Decision

The host keeps one `GadgetStatus` record per gadget in one store on a
`tokio::sync::watch` channel. `GadgetHost::status` hands out a receiver, which
replaces `GadgetHost::enable_failures` and the three getters beside it. A
change that alters no record wakes nobody. The host also marks the value as
changed when a gadget starts or stops, since that decides who owns a prefix.

The shortcut problems are a second watch channel,
`GadgetHost::shortcut_problem_changes`.

`HostServices::emit` and `HostEvent` are removed. The adapters turn the two
receivers into streams, in place of the broadcast channel of host events that
ADR 39 describes.

## Consequences

- What a step clears is stated in one method per step of the store.
- A model gets the whole status with each change and cannot lag behind, so
  there is no resync after missed host events.
- An implementation of `HostServices` has no event call.
