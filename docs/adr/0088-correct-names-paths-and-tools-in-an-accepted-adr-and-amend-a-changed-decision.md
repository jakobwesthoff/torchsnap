# 88. Correct names, paths and tools in an accepted ADR and amend a changed decision

Date: 2026-12-27

## Status

Accepted

Amends [71. Consolidate and renumber accepted ADRs only by exception and by explicit decision](0071-consolidate-and-renumber-accepted-adrs-only-by-exception-and-by-explicit-decision.md)

Amended by [127. Say in the link of an amended ADR what the newer one changed](0127-say-in-the-link-of-an-amended-adr-what-the-newer-one-changed.md): the link at the top says what changed, not only which ADR changed it.

## Context

ADR 71 keeps the way of ADR 1: an accepted ADR stays as it is, and a
changed decision becomes a new ADR that amends or supersedes it. Accepted
ADRs have been corrected in place all the same, such as after a crate was
renamed or a tool replaced.

## Decision

A changed decision gets a new ADR, linked both ways at the top. The text
of the old one stays. A name, a path or a tool that changes without
changing the decision is corrected in the ADR.

## Consequences

An ADR that a later one amends still holds its old sentences. The link at
the top is what tells a reader of them.
