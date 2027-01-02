# 1. Record each decision in an ADR and amend a changed one with a new ADR

Date: 2026-03-24

## Status

Accepted

## Context

The code of Torchsnap shows how something is built, but not why it was
built that way. An Architecture Decision Record (ADR) is a short text that
keeps the reason: one file with the context of a decision, the decision
itself and what follows from it.

An accepted ADR describes the program as it was decided then. Later a
decision can change, or only a name in the code. So there has to be a rule
for what happens to the older text in each case.

## Decision

Every architecture decision of Torchsnap is recorded as an ADR in
`docs/adr/`, in the form
[described by Michael Nygard](http://thinkrelevance.com/blog/2011/11/15/documenting-architecture-decisions).
The tool [adrs](https://github.com/joshrotenberg/adrs) creates and lists
them.

**A changed decision gets a new ADR.** The text of the old one stays, and
the two link each other at the top. The new ADR says `Amends`, the old one
`Amended by`.

**The link in the old ADR says what changed.** Its old sentences stay, so
the title of the newer ADR alone does not tell which of them still hold.
Half a sentence after the link says what no longer holds or what the newer
ADR adds:

    Amended by [120. Title](file): a gadget with the permission
    `clipboard-watch` can read what the user copies.

In the file this is one line. The `Amends` link in the new ADR has no such
text.

**An ADR with nothing left is superseded.** Its status is `Superseded`
instead of `Accepted`, with the link `Superseded by` below it. The newer ADR
has the link `Supersedes`. As long as a part of the old ADR holds, it stays
`Accepted` and is amended.

**A new name is not a new decision.** When a crate is renamed, a file moves
or a tool is replaced, and the decision stays the same, the ADR is corrected
in place.

## Consequences

- A reader sees at the top of an ADR what later ones changed, without
  opening them. The text below still has its old sentences.
- Whoever amends an ADR also edits the head of the old one.
- The links are written by hand. `adrs link` and the options `--link` and
  `--supersedes` of `adrs new` write the head of the old ADR anew and drop
  every link that text follows. `adrs export` leaves such links out.
