---
title: "Let the host run a gadget's long work as jobs with progress, cancel and resume in Settings"
kind: feature
component: gadget-host
status: needs-discussion
horizon: someday
origin: discussion
tags: [api-design, ux]
---
# Let the host run a gadget's long work as jobs with progress, cancel and resume in Settings

An option for how gadgets should do long work (an import, indexing, building a cache), from comparing designs on 2026-12-07 while planning the dictionary gadget, which imports the Ding word list (about 205,000 entries, several million SQL rows). Six designs were compared. Two of them come with the dictionary: a chunked, resumable job helper in the SDK on today's API, and synchronous host bulk calls in the 0.13 API (`execute-batch`, a `transaction` resource that rolls back when dropped, a `file-reader` with `read-at`). This todo keeps the next step: jobs the host owns. It is an option, not a plan.

## What it would solve

With the SDK helper the gadget still draws its own progress, and resume and cancel rest on SDK code inside the gadget. Host jobs move that into the host:

- progress, failure, Cancel and Retry drawn by the host on the gadget's card in Settings, with the label and percentage spoken (ADR 90); a failed job shows in the launcher notice like a crash;
- resume after a quit, a turn-off or a crash, driven by the host, exactly once per step, because the host commits the checkpoint in the same transaction as the step's rows; after two interruptions at the same checkpoint the host switches to clean-up and the card offers Retry;
- steps scheduled below every user event, so a keystroke waits at most one step.

## Proposal (sketch)

- WIT, gadget package: an optional export `jobs` with `step(step-request) -> step-outcome`. The request holds key, kind, the start input, the last checkpoint, the phase (`run` or `clean-up(end-reason)`) and a soft budget in ms. The outcome is `more(checkpoint, progress)`, `done(summary)`, `waiting(checkpoint, progress)` (step again only after `jobs.wake`) or `failed(reason)`. `gadget-event` gains `job-ended`.
- WIT, host package: an import `jobs` (gated by `[storage.sql]`) with `start(key, kind, label, input)`, `cancel(key)`, `wake(key)` and `state(key)`.
- Runtime: a turn kind `JobStep` in `crates/torchsnap-gadget-runtime/src/runtime/lane.rs` that `next_turn` picks only when no gadget job and no session work waits; never two steps in a row while user work is queued; steps in the 120 s call class with the soft budget passed in.
- Storage: the host opens `BEGIN IMMEDIATE` before a step, writes the checkpoint and commits after `more`/`done`, rolls back on `failed`, a trap or the limit; transaction control is refused inside a step, as in migrations (ADR 117); a host table `_torchsnap_jobs` in the gadget's database that the gadget's own statements cannot write.
- Status: a per-gadget job store in `crates/torchsnap-gadget-services/src/host_api/gadget_status.rs` modelled on `GadgetStatusStore`, exposed by `crates/torchsnap-gadget-host` next to `status()`, and a job card on the Settings gadget pages.
- SDK: the same `Job` trait shape as the SDK helper (`step`, `clean_up`, a checkpoint type), so a gadget moves from the SDK driver to host jobs without changing its job code; test drivers to step, run and interrupt jobs.
- ADRs: a new one amending ADR 107 (a turn kind below user events, a new event), ADR 117 (the step transaction), ADR 186 (a crash during a step, resume on re-enable) and ADR 34 (state that outlives the instance in a job row).

Estimated at 3,000 to 4,500 production lines in eight crates, plus screenshot scenes of the card (running with and without a total, failed with Retry, finished) and a control test that presses Cancel. It needs a 0.x minor API cut.

## Alternative

If after the SDK helper and the bulk calls the only complaint is lane time during an import, awaitable local work is lighter: SQL writes and ranged reads as requests on a second writer connection, so the lane is held only while the guest parses. ADR 108 leaves room for that: a plain call gets a second form for tasks when a gadget shows that it takes too long. It needs a second SQLite connection per gadget and conflicts with the single-request assumption of the SQL helper process, so it is decided together with that todo.

## Open questions

- Jobs for a gadget without `[storage.sql]` (checkpoint in a host store, no atomicity)? The suggestion is no.
- How many concurrent jobs per gadget, and in what order (suggested: 4, round robin)?
- Should steps pause while the launcher is shown? Measure first.

## Revisit when

- the dictionary's import measurement shows a keystroke delay above about 100 ms while it imports;
- a second gadget needs long work (bangs' 13,000-row import in `start` is a candidate);
- host-drawn progress for gadget work is wanted.

## Relations

- Relates to: [Run gadget SQL in a helper process so a statement can be stopped for good](01M7Z8WH0599Y3F6FBFASW40BH-run-gadget-sql-in-a-helper-process-so-a-statement-can-be-stopped-for.md)
- Relates to: [Draw the host's badges, progress bars, buttons and dialogs with the kit components they duplicate](01M8MJS14DYQ9W3MNXE22WKJNJ-draw-the-hosts-badges-progress-bars-buttons-and-dialogs-with-the-kit.md)
- Relates to: [Decide whether the bangs gadget may download DuckDuckGo's bang list without asking](01M97XQYHC248Y2GSTA02AED7J-decide-whether-the-bangs-gadget-may-download-duckduckgos-bang-list.md)
