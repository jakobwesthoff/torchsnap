---
title: "Review all tests for behaviour that several tests cover again"
kind: plan
component: project
status: needs-discussion
origin: request
tags: [simplification, testing]
---
# Review all tests for behaviour that several tests cover again

Jakob, 2026-12-09 (chat, the night after the 0.17.0 release): look at all
tests in detail and find where the same behaviour is covered twice, three
or four times, and cut what is not needed. He sees this as a run of its
own, apart from the codebase review.

## Open before it starts

- Whether it runs per crate or per behaviour (for example: a manifest
  rule tested in gadget-manifest, the SDK harness, the host and the app).
- What counts as a duplicate: the same assertion through another layer,
  or one-value copies that a table test would replace.
- How the open todos that already name such duplicates fold in, found
  with `ntropy search 'tag:simplification and tag:testing'`, for example
  "Test the settings page errors once in gadget-manifest instead of again
  in gadget-host" and "Turn the three families of one-value test copies
  into table tests".

## Relations

- Relates to: [Review the whole codebase piece by piece for over-engineered and overly complex code](01M9C0ZN5M1ENE9GMR3CEEZCWE-review-the-whole-codebase-piece-by-piece-for-over-engineered-and-overly.md)
