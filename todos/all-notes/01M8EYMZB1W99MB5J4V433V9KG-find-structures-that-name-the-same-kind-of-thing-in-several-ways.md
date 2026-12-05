---
title: "Find structures that name the same kind of thing in several ways"
kind: refactor
component: project
status: needs-discussion
origin: discussion
tags: [gpui-rewrite]
---
# Find structures that name the same kind of thing in several ways

While designing the look tokens of gadget UI 0.12 (rounds 38 to 40 of
2026-11-27), two such mixes turned up: steps of the theme that each kind
named differently (text `2xs` to `3xl`, icons `small`/`regular`/`large`,
radii `small` to `xlarge`), and three colour enums (`Fill`, `Border`,
`Tone`) that mixed what a colour is with what it is used for. Both are
being unified in the new primitives: one scale of step names, one `Color`
token. Jakob asked to look for the same kind of mix elsewhere in the code,
where too many different structures describe one kind of thing.

## Scope

- Survey the workspace for kinds of value that several types or naming
  schemes describe: sizes and spacings, colours and tones, durations and
  timeouts, limits and caps, identifiers and keys, error kinds.
- List each finding with its places and a proposal, and bring the list to
  Jakob before changing anything outside the new primitives.
