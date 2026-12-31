# 127. Say in the link of an amended ADR what the newer one changed

Date: 2026-12-31

## Status

Accepted

Amends [71. Consolidate and renumber accepted ADRs only by exception and by explicit decision](0071-consolidate-and-renumber-accepted-adrs-only-by-exception-and-by-explicit-decision.md)

Amends [88. Correct names, paths and tools in an accepted ADR and amend a changed decision](0088-correct-names-paths-and-tools-in-an-accepted-adr-and-amend-a-changed-decision.md)

## Context

An ADR that a later one amends keeps its old sentences (ADR 88). The link
at its top named the later ADR only by its title. To learn which of the old
sentences still hold, a reader had to open every ADR linked there.

## Decision

**The link of an amended ADR says what changed.** Half a sentence follows
the link: what of this ADR no longer holds, or what the newer one adds to
it.

    Amended by [120. Title](file): a gadget with the permission
    `clipboard-watch` can read what the user copies.

In the file this is one line. The `Amends` link in the newer ADR carries no
such text.

**An ADR with nothing left is superseded.** Its status is `Superseded`
instead of `Accepted`, with `Superseded by [N. Title](file)` below it. The
newer ADR has the link `Supersedes`. While a part of the older ADR still
holds, it stays `Accepted` and is amended.

## Consequences

- A reader sees at the top of an ADR what later ADRs changed, without
  opening them.
- Whoever amends an ADR also writes the half sentence in the old one.
- The links are written by hand. `adrs link` and the options `--link` and
  `--supersedes` of `adrs new` write the head of the older ADR anew and
  leave out every link that text follows.
- `adrs export` leaves out a link that text follows.
