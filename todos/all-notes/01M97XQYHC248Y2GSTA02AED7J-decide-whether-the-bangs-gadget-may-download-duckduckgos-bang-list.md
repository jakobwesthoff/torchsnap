---
title: "Decide whether the bangs gadget may download DuckDuckGo's bang list without asking"
kind: improvement
component: gadgets
status: needs-discussion
origin: discussion
tags: [privacy, ux]
---
# Decide whether the bangs gadget may download DuckDuckGo's bang list without asking

At its first start on a profile, the bangs gadget contacts duckduckgo.com on its own: it fills its store from the bundled `assets/bang.json` and then downloads `https://duckduckgo.com/bang.js` in the background to replace those rows. The user is not asked and not told. Open question: keep it automatic, or let the user allow or acknowledge the download first.

## What the code does

`gadgets/app-torchsnap-bangs/src/lib.rs`, `start` (about lines 91 to 111): when the gadget's SQL store holds no bangs (first start after install, or a cleared store), it imports the bundled `bang.json` and runs the `refresh` task. `refresh_from_network` (about lines 463 to 480) sends a GET to `https://duckduckgo.com/bang.js` with a 30 s timeout and a 10 MiB body limit; the file is about 2.2 MB per the code comment. A failed download leaves the bundled rows and only logs a warning. Later starts find data and skip both. The settings page's "Refresh bang database" action runs the same download on demand. The manifest grants `[permissions.http] origins = ["https://duckduckgo.com"]`.

Observed on 2026-12-06 on the Mac: a test instance on a fresh profile received 515 KB over HTTPS in its first 20 s, with automatic update checks off in that profile. Every fresh profile, every test instance included, makes this request.

The user docs (`torchsnap-docs`, `src/content/docs/start/gadgets/bangs.mdx`) describe the manual "Refresh bang database" action but not the download at the first start.

## What the decision covers

- Whether a network request to a third party at first start, unprompted, is acceptable for a bundled gadget, given that the bundled `bang.json` already makes bangs work offline.
- If not: ask once (in the welcome flow, on the bangs settings card, or at the first `!` query), or never download automatically and leave the refresh to the user.
- Whether the answer is a rule for every bundled gadget that talks to the network on its own, not only bangs.
- The docs: say at least that the gadget downloads the list at its first start, whatever is decided.
