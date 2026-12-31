# 71. Consolidate and renumber accepted ADRs only by exception and by explicit decision

Date: 2026-12-15

## Status

Accepted

Amends [1. Record architecture decisions](0001-record-architecture-decisions.md)

Amended by [88. Correct names, paths and tools in an accepted ADR and amend a changed decision](0088-correct-names-paths-and-tools-in-an-accepted-adr-and-amend-a-changed-decision.md): a name, a path or a tool is corrected in an accepted ADR, and only a changed decision needs a new one.

Amended by [127. Say in the link of an amended ADR what the newer one changed](0127-say-in-the-link-of-an-amended-adr-what-the-newer-one-changed.md): the older ADR says beside its link what changed, and has the status `Superseded` when nothing of it is left.

## Context

ADR 1 follows Michael Nygard's ADRs. An accepted ADR stays as it is, and
a changed decision becomes a new ADR that amends or supersedes the old
one.

The ADRs of this repository were rewritten four times anyway. Each round
merged ADRs that share a subject, corrected their text against the code
and numbered them anew. The third round also dropped the ADRs whose
decision no longer held:

| Commit      | Date       | Result                                          |
|-------------|------------|-------------------------------------------------|
| `06f794194` | 2026-12-05 | The 67 ADRs from 73 on become 43, numbered 73 to 115 |
| `c876e254a` | 2026-12-05 | ADRs 73 to 119 become 36, numbered 73 to 108    |
| `d4ec87ed5` | 2026-12-05 | All 120 ADRs become 54, numbered 1 to 54        |
| `38a6aa3b9` | 2026-12-15 | The 90 ADRs become 70, numbered 1 to 70         |

Two things allowed it. Torchsnap has not reached 1.0. And the rewrite of
every UI in GPUI removed Tauri and React, which left ADRs whose decision
was gone and ADRs that later ones had overridden.

## Decision

**The four rounds were deliberate.** The message of each round's commit
maps every old number to its new one. In these maps, `m` marks an ADR
that was folded into its target, and `drop` one that was removed. An ADR
number in an older commit, branch or document is read through them.

The last round kept the numbers 1 to 54. The numbers it changed:

    55->45m, 56->26m, 57->32m, 58->55, 59->16m, 60->44m+45m, 61->56,
    62->48m, 63->56m, 64->57, 65->24m, 66->58, 67->59, 68->60, 69->61,
    70->62, 71->49m, 72->6m, 73->63, 74->17m, 75->2m+33m, 76->34m,
    77->64, 78->65, 79->66, 80->34m, 81->67, 82->21m, 83->68, 84->69,
    85->65m, 86->25m, 87->21m, 88->68m, 89->42m, 90->70

`60->44m+45m` and `75->2m+33m` mean the ADR was split between two
targets by subject.

**A further consolidation is an exception.** The way of ADR 1 stays the
rule: a new ADR that amends or supersedes. A round that merges, rewrites
or renumbers accepted ADRs happens only by exception. Each of its
proposals is examined one by one before anything changes, and the round
as a whole is decided explicitly. Consolidating does not become a habit.

## Consequences

An ADR number written before a round can name a different ADR today. The
maps in the commit messages resolve it.
