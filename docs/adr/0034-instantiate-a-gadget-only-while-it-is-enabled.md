# 34. Instantiate a gadget only while it is enabled

Date: 2026-04-11

## Status

Accepted

## Context

To run a gadget, the host creates an instance of it, a running copy with a
memory of its own. The host is the part of Torchsnap that runs the gadgets.
An instance can take tens of megabytes, for example when the gadget keeps a
large table in its memory.

A user can have a gadget installed and switched off. Such a gadget should
cost almost nothing.

## Decision

**A gadget has an instance only while it is enabled.** The host creates a
fresh one each time the gadget starts, keeps it for all calls into the
gadget, and drops it with its memory when the gadget is turned off. The
compiled code goes from memory too, and only its file in the compile cache
stays (ADR 33).

**The compiled code is loaded as part of the start as well,** or compiled
when the cache has no file for it. So a gadget that can't be compiled shows
up as a failed start (ADR 23), and a gadget that is off is never compiled.

## Consequences

- A gadget starts from nothing each time. Whatever it holds in memory is
  gone when it is turned off, and after a crash. What has to last goes into
  its database (ADR 19).
