---
title: "Review the whole codebase piece by piece for over-engineered and overly complex code"
kind: plan
component: project
status: needs-discussion
origin: request
tags: [simplification]
---
# Review the whole codebase piece by piece for over-engineered and overly complex code

Request of 2026-12-09, after the 0.17.0 release:
the codebase holds an enormous amount of code. Go through all of it piece
by piece and ask, for each part, whether it is solved too complicatedly,
whether it is over-engineered, and whether less complex code that is
easier to understand, easier to read and cleaner would solve it too,
with less code in the end. Look at the architecture patterns of each
system and whether they fit, and refactor and clean up where they do not.
One kind of finding is named in particular: specific architecture and
specific code for cases that, realistically, never need treating. This
comes after the todos queued now (helper processes, view height, crate
count).

## The yardstick

Guidance from the same day, for reviews:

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

Structure, understandability and cleanliness come first, and simpler,
clearer code that is also shorter is the aim. Saving lines is no aim of
its own: code is not compressed, unrelated things are not merged,
helpful structure stays, and a surrounding component changes where that
lets the parts fit cleanly.

## Open before it starts

- The order: by crate, by system (launcher, gadget host, runtime, caps,
  storage, settings, windows, updates), or by size.
- Whether a first scan reports candidates that are then decided
  one by one.
- How the 63 open todos tagged `simplification` (on 2026-12-09) fold in:
  many are findings of the review of architecture and code size of
  2026-11-24 that were never done.
