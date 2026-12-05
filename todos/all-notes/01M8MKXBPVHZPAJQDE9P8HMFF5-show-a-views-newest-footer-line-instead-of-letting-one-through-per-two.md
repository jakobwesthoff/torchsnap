---
title: "Show a view's newest footer line instead of letting one through per two seconds and counting the rest"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, ux]
---
# Show a view's newest footer line instead of letting one through per two seconds and counting the rest

A view can set the launcher's footer line with `show-message`, and a failed view call sets one too. The host lets one line per session through in a two-second window and drops the others, then writes console records about what it held back, counted per session and per window. The rule drops the newer line and keeps the older one. Showing whatever line came last needs no rule.

## Finding

- `crates/torchsnap-gadget-runtime/src/gadget_notes.rs` (88 lines, tests 68): `GadgetNotes::note` returns a note unless the key had one in the last `NOTE_WINDOW` (2 s). The module doc gives the reason: a gadget refused on every keystroke "would make the line flicker".
- `crates/torchsnap-gadget-runtime/src/runtime/lane_sessions.rs` (from line 1379): `limit_lines` applies the window to a session's failure text and to each `Effect::ShowMessage`, removing the held ones from the effect list. `HeldLines` and `HeldSince` keep, per session, when the last "held back" record was written and how many lines were dropped since, to word records such as "Held back a view's footer line (one per 2 s): ...; 3 more held back since the last record" and, at a session's end, "2 more footer lines of a view were held back before it ended".
- `crates/torchsnap-gadget-runtime/src/runtime/lane.rs`: the lane carries `notes` and `held_lines` in its state and calls the limiter when it publishes an update (line 1324) and when a session or the lane ends (lines 619, 1334).
- `crates/torchsnap-gadget-host/src/lib.rs:992, 1086, 1140` uses a second `GadgetNotes` for the lines the host itself writes about a gadget's search results.

## Why it is worth less than it costs

The case: a view that sets a footer line on every keystroke. With the limiter the user sees the first line for two seconds and none of the later ones, so the footer can show a stale message while the view's state has moved on. Without it the footer shows each line as it comes, the last one stays, and a view that talks too much looks as chatty as it is, which its author sees at once.

The limiter costs a clock-driven window, a table per lane, two record formats with counters, cleanup at three ends, and tests that move a fake clock through windows. The footer is one line of text. Replacing it often is cheap.

## Proposal

Remove `limit_lines`, `HeldLines` and the session use of `GadgetNotes`. A `show-message` and a failure line go to the launcher as they come, cleaned and cut as now. If flicker turns out to be real, damp it where it shows: the launcher can hold a line for a moment before it replaces it, in one place for every source.

Whether the host's own use in `gadget-host/src/lib.rs` goes too is a second question. It limits a line the host writes on each refused search answer, where the repeat is real (the same refusal on every keystroke); an equal line that replaces itself does not flicker either, so it can probably go with the rest, and `gadget_notes.rs` with it.

What would be lost: the guarantee that a view cannot change the footer more than once per two seconds, and the console records that name a chatty view.

## Effort and risk

Small. The lane, `lane_sessions.rs`, their tests; the launcher's footer needs a look for how it treats quick replacements (an announcement to assistive technology on every change would be the thing to check).

## To assess

- Does the footer line reach VoiceOver as a live region? Then a chatty view would be read out repeatedly, and a damper in the launcher is wanted from the start.
- Was flicker seen, or expected?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. Keep the cleaning step: `GadgetNotes::note` also cleans and cuts the text (`line()`, 256 graphemes), and `HeldLines` uses it.
- Check the todo's own VoiceOver question before deleting: if the footer is a live region, damp once in the launcher. The host's own `GadgetNotes` use in `gadget-host/src/lib.rs` can go in the same step.
