---
title: "Replace a launcher that is shown again during its fade-out instead of reviving it"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, ux]
---
# Replace a launcher that is shown again during its fade-out instead of reviving it

The launcher window fades out for 100 ms before it is removed. A show that arrives inside those 100 ms brings the fading window back ("revive") instead of opening a new one. That one case, a hotkey pressed twice within a tenth of a second, runs through the window registry, the fade, the launcher's window spec, its view state and its focus handling. Closing the fading window at once and opening a new one would serve the same user with far less state.

## Finding

Only the launcher fades: `rg 'const FADE' crates/torchsnap-app/src` finds one `WindowSpec::FADE`, in `windows/launcher/window.rs:30` (80 ms in, 100 ms out). The other four windows open by activation and never fade. What exists for the revival:

- `crates/torchsnap-app/src/shell/registry.rs`: the `closing` map and `Closing` (lines 40 to 47, 67), `close_after` (514), `cancel_close` (530), `is_closing` (539), the `End` enum and `finish_close` (545 to 572), the `revived` branch of `open_spec` (227 to 268) with a comment for a combination no window has ("no window that opens by activation fades, so none is ever revived", line 262), `FollowUp::Revived` (342 to 347, 430), `show_tokens` and `is_current_show` (81 to 85, 372, 400, 420, 439), which exist so that "a window opened, closed and opened again within one turn is ordered front and counted once", and the `watch_closes` pass over `closing` (105 to 113).
- `shell/spec.rs:214`: `WindowSpec::revive`, implemented by the launcher alone.
- `shell/fade.rs:48`: `revived`.
- `windows/launcher/window.rs:102-120`: `revive` re-applies the mascot settings, forgets a closed view, and decides between the kept query, routing the same query again and a reset.
- `windows/launcher/view.rs`: `OpenedView::closed` (226) with fifteen `.filter(|open| !open.closed)` guards (749, 829, 892, 930, 970, 997, 1063, 1075, 1106, 1347, 1499, 1531, 1570, 1668 and `mod.rs:549`), `close_view_session` (1073) beside `close_view` (1060), and `forget_closed_view` (1085). The flag exists because "the view stays drawn while the window fades out and hears nothing more".
- `windows/launcher/session.rs`: `dismiss_if_current` and the show counter of `LauncherSession` (101 to 115), needed because "the window of a show that fades out is the same window when it is shown again".
- `windows/launcher/mod.rs:567`: the focus-lost handler asks `motion::fading_out` so a fading launcher does not take the focus back.
- Tests: `shell/registry_tests.rs` has 51 lines that mention the fade or the revival, `windows/launcher/session_tests.rs` 17.

## Why it is worth less than it costs

The case is a second show within 100 ms of a hide: a double tap on the hotkey, or a script on the control channel. A user who does that wants the launcher on screen; whether the window they get is the old one at 60 % alpha or a new one is not something they can tell apart, as a new window builds and orders front in about 30 ms (the figure `fade.rs` gives). For it, the registry keeps a second window map with timers and three ways a close can end, the launcher keeps a half-closed view that fifteen call sites must skip, and an action's late result needs a show counter to learn whether "its" launcher is still the one on screen.

## Proposal

A show while the launcher fades out removes the fading window at once (`force_close`) and opens a new one, as a show after the fade does.

- `closing` stays only as "a window with a removal timer"; `cancel_close`, `revive`, `fade::revived`, `FollowUp` and the `revived` branch go. `show_tokens` can go if one turn can no longer hold a hide and a show of the same window; check that with the registry tests before removing it.
- The view of a hiding launcher: `close_view` on hide, and the fading window draws the result panel's place empty or keeps the last painted tree in a plain `Option<Arc<ViewTree>>` that takes no input. `OpenedView::closed` and its guards go.
- `dismiss_if_current` can compare window handles instead of show numbers, since a new show is a new window.

A smaller step with most of the gain: keep the revival in the registry but close the view for real on hide and let `revive` route the kept query again in every case. That removes the `closed` flag and its fifteen guards and leaves the registry as it is.

A larger step: drop the fade-out altogether (keep the fade-in). Then `closing`, the timers and `End` go too. This changes what a hide looks like and is Jakob's call.

What it loses: in the double-tap case the old window's fade is cut and the new window fades in from 0 instead of from where the old one was. The mascot of the new window is picked anew, so a double tap may show another character (today the fading one stays).

## Effort and risk

Medium. The registry and session tests that pin the revival must be rewritten to pin the replacement. Check on macOS that removing a panel and ordering a new one front in the same turn does not flash or lose key status (ADR 72, ADR 74). Check memory: two launcher windows never exist at once if the old one is removed first.

## To assess

- Is the fade-out wanted at all, and is the revival a look Jakob asked for or a consequence of having a fade?
- Does a new window within the same turn work on macOS (AppKit callbacks during ordering front are the reason `show_panel` runs in a task)?
- Should the mascot stay the same across a double tap? If yes, the session can hand the last shown character to the next window.

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Holds (registry, spec, fade, view and session sites as cited).
- Do now: the todo's smaller step (close the view for real on hide; `revive` routes the kept query again). That removes `OpenedView::closed` and its fifteen guards without touching AppKit ordering.
- Then decide with Jakob whether the fade-out stays at all; replacing the window in the same turn needs a Mac check (key status, flash). 01M8MKH8TF depends on what `revive` keeps.
