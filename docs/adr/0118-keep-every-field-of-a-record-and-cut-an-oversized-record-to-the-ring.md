# 118. Keep every field of a record and cut an oversized record to the ring

Date: 2026-12-02

## Status

Accepted

Amends [84. Collect flat log records only while the dev console is enabled](0084-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amends [87. Write records at the chosen level to a log file in release builds](0087-write-records-at-the-chosen-level-to-a-log-file-in-release-builds.md)

## Context

A console record kept at most 16 fields (`MAX_FIELDS`, ADR 84), and a
line of the log file wrote at most 16 (ADR 87). An inert operation, which
collects its fields for the file while the console is off, held at most 16
as well.

Jakob decided in asqr round 147 on 2026-12-02 to switch the field count
cap off and remove it. The caps on a single value stay: a key is cut to 64
bytes, a text value to 512 bytes (4 KiB for the `trap` of a host record)
and a message to 4 KiB.

Without a count cap, the byte budget of the ring is the only bound on what
one record holds. `Ring::push` keeps at least the newest record, so a
record larger than the whole budget stayed in the ring above it.

## Decision

- A record keeps every field it is given. There is no `MAX_FIELDS`.
- A line of the log file writes every field of the record, and an inert
  operation holds every field that is set on it. The per-gadget line and
  byte budget of ADR 87 still limits what a gadget adds to the file.
- A record whose payload is larger than the `max_bytes` of the ring it
  goes into is cut before the ring holds it. Fields are dropped from the
  end until the payload and the marker fit, and the record gets a last
  field `fields_left_out=<count>` with the number of dropped fields. The
  marker is a field, so the row, the filter text and a copy of the record
  show it. The rule applies to every record, not to gadget records alone.
- A record that is over the budget by its message or details alone loses
  its fields and gets the marker. Message and details keep their own caps.

## Consequences

- A gadget can write a record with many fields. The console shows all of
  them up to the ring's budget, and a log file line grows with them. A
  gadget's file lines are limited by bytes per window (ADR 87).
- A record larger than the ring budget shows a head of its fields and the
  count of the rest. The dropped fields are gone from the console, and the
  log file line still has all of them.
- A gadget that names a field `fields_left_out` is not told apart from the
  marker.
- The fields of an inert operation are not bounded by a count while the
  operation is open.
