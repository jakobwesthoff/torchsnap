# 108. Wait for the disable of every running gadget at exit

Date: 2026-12-29

## Status

Accepted

Amends [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md)

## Context

ADR 12 lets a gadget say that it has no `disable()`
(`Gadget::has_disable`), and the exit does not wait for such a gadget. No
gadget is without a `disable()` any more.

## Decision

`Gadget::has_disable` is gone. At exit the host waits for the `disable()`
of every gadget that runs.

## Consequences

A gadget whose `enable()` is still in flight at exit is waited for, and then
disabled.
