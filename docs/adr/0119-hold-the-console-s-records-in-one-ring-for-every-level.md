# 119. Hold the console's records in one ring for every level

Date: 2026-12-02

## Status

Accepted

Amends [84. Collect flat log records only while the dev console is enabled](0084-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

## Context

ADR 84 keeps the console's records in two rings. Warn and error records
share one of 2,000 records and 4 MiB, the other levels share one of 8,000
records and 12 MiB, and a read merges both by `seq`.

Jakob decided on 2026-12-02 (chat and asqr round 150) to drop the split.
The reason he gave: the split disturbs the history, since an old error
stays without the records that surrounded it, and it adds code.

## Decision

- One ring holds every level in the order the records arrive. When the
  ring is over a limit, the oldest record drops out first, whatever its
  level.
- The limits are 50,000 records and 64 MiB of record payload.
- The second ring, the routing by level, the merge by `seq` on a read and
  the per-ring positions of a subscription are removed. A subscription
  keeps one position and counts the records that dropped out before it
  read them.
- A record larger than the 64 MiB budget is cut before the ring holds it
  (ADR 118).

## Consequences

- A flood of Debug records pushes an old warning or error out of the
  console. The log file (ADR 87) still holds it when it took its level.
- The ring can hold 64 MiB of payload, four times the 16 MiB of ADR 84.
