# 180. Ask a source of a search again when its answer is out of date

Date: 2026-12-29

## Status

Accepted

## Context

The launcher shows the rows that the gadgets had for a query at one moment
(ADR 15). While the user still looks at them, a gadget can get something new.
A request to a server is done, or the gadget publishes a new catalog, its
list of entries that are known beforehand (ADR 120). Without more, the user
would see it only after the next key press.

A gadget can also have missed the query. The host, the part of Torchsnap
that runs the gadgets, leaves a busy or starting gadget out of a search
(ADR 107). Its rows are missing then, although it can answer a moment later.

## Decision

The host asks again for the part of a search that is out of date, and the
new answer replaces only that part. The rows of a search come from sources.
Each gadget that answers the query is one, and the catalogs of all gadgets
together are another.

**Three things make a source out of date:**

- A gadget asks for it with the effect `rerun-query`. An effect is a wish
  that a gadget returns with its answer to a call (ADR 208).
- A gadget publishes a new catalog. It does not have to ask for anything.
- A gadget was left out of a search and is free again. The host remembers
  this by itself and asks it once, however many searches it missed.

**The host asks a source at most once in 250 ms.** What comes in meanwhile
leads to one more run when the time is over. So a gadget that has something
new all the time cannot flood the launcher. While the source still answers a
key press, the host waits until that answer is there.

**Only the query on the screen counts.** The host asks with the same query
and prefix as before. When the user types on or the launcher closes, a new
answer is dropped. A new catalog changes nothing when the query matches no
catalogs, such as one behind a prefix.

## Consequences

- A new answer can move the rows while the user is about to press Return.
  ADR 7 says how the launcher protects them.
- A gadget that publishes often makes the host match all catalogs again, up
  to four times a second, as long as the launcher shows a query.
- The catalog entries of a gadget that stops stay on the screen until the
  host matches the catalogs again, at the latest on the next key press.
