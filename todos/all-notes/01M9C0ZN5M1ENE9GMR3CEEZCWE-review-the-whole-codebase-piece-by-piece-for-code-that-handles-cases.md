---
title: "Review the whole codebase piece by piece for code that handles cases that never happen"
kind: plan
component: project
status: needs-discussion
origin: request
tags: [simplification]
---
# Review the whole codebase piece by piece for code that handles cases that never happen

Jakob, 2026-12-09 (chat, the night after the 0.17.0 release): he believes
the codebase holds a large amount of specific architecture and specific
code that treats cases which, realistically, never need treating. That
makes parts of it very complex, and simple things take a lot of code. He
wants to go through all of it piece by piece, review it, look at the
architecture patterns of each system and whether they fit, and refactor
and clean up where they do not. This comes after the todos queued now
(helper processes, view height, crate count).

## The yardstick

Jakob's guidance from the same night, for reviews and for agents:

- An edge case that realistically almost never occurs may be ignored on
  purpose when nothing security-critical happens. It may then crash or
  show a different error message. Name such a gap where it is decided,
  so it reads as a decision.
- When a slightly less precise handling stays correct and costs much
  less code, prefer it.
- These are room for judgement, not fixed rules. A fix of one or two
  lines that makes sense is simply done. The weighing is complexity
  against benefit, and the goal is to avoid unnecessarily complex code
  and unnecessary amounts of code.

The binding principle of the earlier review still holds: lines saved are
a result, never the goal; structure, understandability and cleanliness
come first.

## Open before it starts

- The order: by crate, by system (launcher, gadget host, runtime, caps,
  storage, settings, windows, updates), or by size.
- Whether agents scan first and report candidates, with Jakob deciding
  per candidate, as in the review of 2026-11-24.
- How the 63 open todos tagged `simplification` (on 2026-12-09) fold in:
  many are findings of that earlier review that were never done.

## Relations

- Relates to: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
- Relates to: [Find out whether the workspace has too many crates, and draw how they fit together](01M8E9EFW954WCE1TR7R8MKENV-find-out-whether-the-workspace-has-too-many-crates-and-draw-how-they.md)
