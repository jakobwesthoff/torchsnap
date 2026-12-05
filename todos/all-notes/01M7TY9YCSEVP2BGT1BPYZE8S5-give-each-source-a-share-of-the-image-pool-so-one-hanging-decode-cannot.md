---
title: "Give each source a share of the image pool so one hanging decode cannot take it"
kind: improvement
component: gadget-host
impact: low
origin: review
tags: [security, performance, gpui-rewrite]
---
# Give each source a share of the image pool so one hanging decode cannot take it

The image pool that decodes untrusted pictures has one global limit and
no share per source. Found by the trust part of the gadget UI design
round 2 (2026-11-19, rewrite logbook `plans/gadget-ui2/trust-draft.md`,
section 12) and confirmed by the lead in the code the same day.

## Problem

`ImagePool::spawn` (`crates/torchsnap-core/src/runtime.rs:380-393`)
admits a job while the global pending count is below `MAX_PENDING`,
whoever submits it. Its doc comment (`runtime.rs:158-175`) says a job
that never ends keeps its thread and its place until the process
restarts. With two threads (`IMAGE_DECODE_THREADS`), two hanging decodes
from one gadget (or one website's favicons) take the whole pool, and
every other gadget's and website's pictures stop decoding. The shared
pool serves the favicon store
(`crates/torchsnap-core/src/network/website_metadata/favicon_store.rs`)
and the app's icon reads (`crates/torchsnap-app/src/models/gadgets.rs`,
`crates/torchsnap-app/src/models/launcher_jobs.rs`). Still the same in
R3's code (2026-11-20).

Step U5 of the gadget UI plan ("Add large collections, the grid and the
detail pane to launcher views") carries this work: architecture 14.2 U5
lists "a per-source share of the image pool" next to the decode limits
for gadget `image` nodes, and the U5 todo links this one. Close it with
U5, or earlier if it is done on its own.

## Impact

Low with first-party gadgets. Once third-party gadgets show their own
images, one gadget can stop images for all of them.

## Suggested fix

Key each job by its source (gadget id, or the website host for
favicons). Allow one running decode per source, and stop admitting jobs
for a source whose decode exceeded its grace until it ends. Pin it with a
test that a hung job of one source does not delay another source's job.

## Relations

- Relates to: ADR 0114, the decision for gadget UI
