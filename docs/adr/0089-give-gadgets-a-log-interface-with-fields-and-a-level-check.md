# 89. Give gadgets a log interface with fields and a level check

Date: 2026-11-15

## Status

Accepted

## Context

A gadget is a plugin that runs inside Torchsnap. The host, the part of
Torchsnap that runs it, offers it functions, and writing a log record is one
of them. The record goes to the developer console (ADR 87) and, in a release
build, to the log file (ADR 98).

Both are often not interested. The console is off by default, and the log
file takes only warnings and errors unless the user asks for more. A gadget
that puts together a message for every step does that work for nothing most
of the time.

## Decision

The interface `logging` has two functions. With `log` a gadget writes a
record, and with `enabled` it asks first whether the host takes a record of
that level.

**A gadget asks before it builds the message.** The macros of the gadget
SDK, such as `debug!` and `warn!`, do this on their own. When the answer is
no, they format nothing. The answer can change while Torchsnap runs, as the
user can turn on the console or choose another level. So the macros ask
again for each record.

**A record has typed fields next to its message.** A field is a text, a
number, a flag or a duration. In the SDK they come before the message, as in
the `log` crate:

```rust
warn!(status = 503; "Could not fetch the list");
```

**Work that takes time is one record as well, written when it ends.** A
gadget passes the duration along with the record. `logging::op` of the SDK
measures it and writes the record as success or failure. There are no
functions for the start and the end of such work. With them, a gadget would
have to carry a handle from one to the other, and the host would have to
remember everything that is still open.

**The host adds who wrote the record.** It knows which gadget it is running
and in which call, so a gadget passes neither its id nor the number of the
call.

## Consequences

- When the host does not take the level, a log line costs the gadget one
  call into the host.
- A gadget that calls `log` directly has to ask `enabled` itself.
- When a gadget crashes or hangs during its work, the record of that work is
  never written. The host writes its own record about the call.
