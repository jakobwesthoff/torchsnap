# 211. Name the version in the log file at each start

Date: 2027-01-01

## Status

Accepted

## Context

A release build writes log records to a file, which a user can attach to a
bug report (ADR 98). Whoever reads the file needs to know which version of
Torchsnap wrote it. One file can hold the records of several versions, as it
continues after an update.

The user chooses the lowest level that the file takes, and by default that
is `warn`. An ordinary record of a start, which reports nothing bad, would
be missing at that level.

## Decision

Torchsnap writes the record `Started Torchsnap <version>` each time it
starts. It has the level `info`, and the log file takes it at every level
the user can choose. With `off`, Torchsnap writes nothing to the file, and
this record is no exception.

## Consequences

- A release build creates the log file at the first start already, also when
  nothing goes wrong, unless the level is `off`.
- When a user changes the level from `off` while Torchsnap runs, the file
  has no line with the version until the next start.
