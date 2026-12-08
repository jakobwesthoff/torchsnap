---
title: "Find out whether the workspace has too many crates, and draw how they fit together"
kind: investigation
component: project
status: needs-discussion
horizon: next
origin: discussion
tags: [gpui-rewrite, tooling]
---
# Find out whether the workspace has too many crates, and draw how they fit together

On 2026-11-27 Jakob asked whether the rewrite has far too many crates and
whether that is good practice in Rust. His core problem: he no longer
knows what lives in which crate, some names say little, and he is not
sure how the crates interact. He also suspects that nearly every build
compiles almost all of them anyway, although the split was started so
that test runs write less to disk and finish sooner.

## The count on 2026-11-27

- Root workspace, 24 crates: `torchsnap-core`, `-test-support`,
  `-updates`, `-control`, `-install`, `-base`, `-console`, `-storage`,
  `-settings`, `-host-api`, `-images`, `-network`, `-gadget-source`,
  `-caps`, `-gadget-runtime`, `-builtin-gadgets`, `-gadget-host`,
  `-platform`, `-markdown`, `-ui`, `-app`, `-architecture`, and the
  tools `gadget-tool` and `sign-update`.
- `gadgets/` workspace, 14 crates: `ui-kit`, `gadget-ui`,
  `gadget-ui-host`, `gadget-sdk`, `gadget-sql`, `gadget-manifest` and
  the eight bundled gadgets.
- On 2026-12-01 the root workspace still has the same 24; the `gadgets/`
  workspace has 15, with `torchsnap-link` (one link validator, naming step
  N5a, `42e13861`).
- On 2026-12-08 the root workspace still has the same 24. The `gadgets/`
  workspace has 16: `torchsnap-gadget-manifest`, `-gadget-sdk`,
  `-gadget-sql`, `-gadget-ui`, `-gadget-ui-host`, `-link`, `-ui-kit`, and
  nine gadgets (awake, bangs, calculator, dictionary, emoji-picker,
  hello-world, open-url, template, zerotier). Together that is 40 crates,
  31 of them without the gadgets.

## Measurements already made

Jakob, 2026-11-27: reuse these rather than measure again. They were taken
on the Mac in November 2026; the reports are attached:

- [testsel-final-report.md](_assets/01M8E9EFW954WCE1TR7R8MKENV-find-out-whether-the-workspace-has-too-many-crates-and-draw-how-they/testsel-final-report.md): after a change
  in `torchsnap-base`, `cargo test -p <crate> --lib` wrote 0.01 GB against
  1.28 GB for `--workspace --lib`; after a change in the ui crate 0.12
  against 0.40 GB.
- [build-writes-analysis.md](_assets/01M8E9EFW954WCE1TR7R8MKENV-find-out-whether-the-workspace-has-too-many-crates-and-draw-how-they/build-writes-analysis.md): after an edit
  in `torchsnap-app`, `cargo test --workspace --no-run` relinked every
  downstream test binary, 43 s and 0.49 GB, against 2 s and 0.11 GB for
  the one binary a run needs; after a change in `torchsnap-base` the
  workspace test build took 44 s and 1.34 GB; most incremental test-build
  writes came from kache caching linked test binaries.
- [archcrate-final-report.md](_assets/01M8E9EFW954WCE1TR7R8MKENV-find-out-whether-the-workspace-has-too-many-crates-and-draw-how-they/archcrate-final-report.md): with the
  architecture rules in their own crate, `cargo test -p
  torchsnap-architecture` after a one-line change in the ui crate took 2 s
  and 0.00 GB, against 66 s and 0.93 GB before.
- [coresplit-final-report.md](_assets/01M8E9EFW954WCE1TR7R8MKENV-find-out-whether-the-workspace-has-too-many-crates-and-draw-how-they/coresplit-final-report.md): the core
  split itself, with the production lines of each new crate. The split was
  agreed in the architecture review of 2026-11-24 for "structure, separate
  tests and faster builds".

## Questions

- Which split pays for itself? Measure what a test run of a typical
  change compiles, links and writes, per crate, against a workspace with
  fewer crates. Splitting the core into the core family is described in
  ADR 33.
- Which crates could merge without losing a dependency rule that the
  architecture test enforces, and which names should change.
- Either way: an architecture overview for a reader, a short document
  and one or more diagrams (SVG), showing each crate's job, the
  dependency direction and how a gadget's call travels through them.
- What the planned move of the native gadgets to WASM gadgets (todo
  `01M8PK5RVBMFC425XYDTZQZ6ZV-work-out-what-each-native-gadget-needs-to-become-a-wasm-gadget.md`)
  removes: `torchsnap-builtin-gadgets` and the platform traits it shares
  would shrink or go, which changes the answer for the crates around it.

## Decisions

- Jakob, 2026-12-01 (chat): he still thinks the workspace has too many
  crates; investigate, and where it pays, merge crates or change where
  they are cut. Not now, "at some point".
- Jakob, 2026-12-08 (chat): he still has the feeling that there are far
  too many single crates and wants to see whether they can be grouped in a
  more sensible structure. Take it up right after the 0.17.0 release, in a
  session with him like the one for the helper processes: first the
  overview and the measurements, then the proposal, then his decision.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
