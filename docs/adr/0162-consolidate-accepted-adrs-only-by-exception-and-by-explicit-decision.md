# 162. Consolidate accepted ADRs only by exception and by explicit decision

Date: 2026-12-15

## Status

Accepted

## Context

An accepted ADR keeps its text, and a changed decision becomes a new ADR
that amends or supersedes the old one (ADR 1). After many changes, what
holds today can be spread over several ADRs.

A consolidation puts that right. It rewrites the accepted ADRs so that they
state what holds today: it merges or splits them, drops those whose decision
is gone, and numbers them anew. The ADRs of Torchsnap went through several
such rounds. Torchsnap had not reached 1.0, and replacing its whole user
interface had left ADRs behind whose decision was gone or overridden.

Such a round has a price. The numbers change, and older commits and branches
still cite the former ones.

## Decision

A consolidation is an exception. The rule stays the way of ADR 1: a new ADR
that amends or supersedes. Consolidating does not become a habit.

A round that merges, splits, rewrites or renumbers accepted ADRs needs an
explicit decision for the round as a whole. Before anything changes, each of
its proposals is examined one by one.

The earlier rounds were deliberate exceptions of this kind. So was the one
decided on 2027-01-02, which gave every ADR a single decision and numbered
all of them anew from 1.

The commit message of a round maps every old number to its new one. The
ADRs themselves hold no such map.

## Consequences

An ADR number written before a round can name a different ADR today. To
find the right one, read the number through the maps of all rounds that
came after it was written. This command lists their commits:

    git log --grep='^Consolidate.*ADRs' -- docs/adr
