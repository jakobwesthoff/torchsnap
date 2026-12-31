# 132. Let a query return 64 MiB while a value stays at 16 MiB

Date: 2026-12-31

## Status

Accepted

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

## Context

One bound of 16 MiB held for two things: everything a query of a gadget
returns, and the longest value one of its statements builds or reads.

A larger result costs memory. A longer value also costs time: the time of
functions such as `like` or `trim` grows with the length of the values they
work on, not with the number of rows.

## Decision

**A query returns at most 64 MiB.** The host counts the result as before
(ADR 45).

**A single value stays at 16 MiB.**

## Consequences

One result can take a quarter of a gadget's memory of 256 MiB, and the host
holds as much while it hands the rows over.

The time a statement over long values can take (ADR 45) does not grow.
