---
title: "Let a gadget clear the problem it reported"
kind: feature
component: gadget-host
horizon: next
origin: implementation
tags: [gpui-rewrite, api-design, ux]
---
# Let a gadget clear the problem it reported

Found on 2026-11-20 while bangs moved onto the async API in R3 (branch `rw-r3gad-net`). A gadget can set a problem note with `Cmd::report_problem(text)`, which Settings shows as a red banner on the gadget page and the Gadgets page, but it cannot take the note back. The host clears it only on enable, disable and crash (`ProblemNotes::clear` in `crates/torchsnap-core/src/gadget_host.rs`), and an empty `report_problem` text records "The gadget did not say what is wrong".

## Goal

A gadget whose problem is solved can remove its own note. Then bangs can show a failed manual "Refresh bang database" on its Settings card and remove the note after the next successful refresh. Today bangs logs the failure as a warn record named `refresh`, because a note it cannot clear would stay after a good refresh.

## Proposal

A way to clear, for example `Cmd::clear_problem()` in the SDK, carried as a `report-problem` effect with no text or a new effect case. The host maps it to `ProblemNotes::clear` for that gadget and announces the status change. Then bangs reports a failed manual refresh with `report_problem` and clears it on success.

## Open questions

- A new effect case or an empty `report-problem` meaning clear; the second needs the blank-text rule of the host and the SDK changed.

## Decisions

- 2026-11-20, Jakob: file it and implement it in the running GPUI rewrite round.
