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
restarts. With two threads, two hanging decodes from one gadget (or one
website's favicons) take the whole pool, and every other gadget's and
website's pictures stop decoding.

## Impact

Low with first-party gadgets. Once third-party gadgets show their own
images, one gadget can stop images for all of them.

## Suggested fix

Key each job by its source (gadget id, or the website host for
favicons). Allow one running decode per source, and stop admitting jobs
for a source whose decode exceeded its grace until it ends. Pin it with a
test that a hung job of one source does not delay another source's job.

## Relations

- Relates to: [Decide how gadgets provide UI without a WebView](01M7G96Y9FAEZ0CXSZ261GQ37P-decide-how-gadgets-provide-ui-without-a-webview.md)
