---
title: "Pick the launcher's mascot when it opens and drop the path that changes it while the launcher shows"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Pick the launcher's mascot when it opens and drop the path that changes it while the launcher shows

The launcher draws its mascot for the moment it opens. Beside that, a second path brings the mascot of an open launcher in line when a mascot setting changes: a plan with four outcomes (keep, clear, decode again, draw anew), a subscription to the settings, a redraw, and a replacement that frees the old texture. The launcher is a panel that dismisses itself when it loses the focus, so the settings window cannot change a setting while the launcher shows. The path serves a change from the control channel or a window that is fading out.

## Finding

`crates/torchsnap-app/src/windows/launcher/mascot_lifecycle.rs`:

- `Plan::{Keep, Clear, Redecode, Draw}` and `plan` (lines 90 to 126).
- `reconcile` (237 to 276), `redraw` (298 to 311), `apply_settings` (284 to 294), `remember_held` (278 to 282).
- The subscription to `SettingChanged` for the three mascot keys (166 to 171), kept in the global.
- `PreparedMascot::file_size` and `random` (lines 50 to 55) exist so `plan` and `reconcile` can compare the held mascot with the settings and the screen scale.

`crates/torchsnap-app/src/windows/launcher/mod.rs`: `apply_mascot_settings` (688 to 696), `set_mascot` (700 to 716), which drops the replaced image from the window's atlas.

Callers of the path: the settings subscription, and `WindowSpec::revive` (`window.rs:105`) for a window that comes back from its fade-out, possibly on a screen of another scale.

Why the user cannot reach it: the launcher dismisses on deactivation (`mod.rs:479-484`, `observe_window_activation`), and the settings window activates the app when it opens. `mascot_lifecycle_tests.rs` (539 lines) has 12 mentions of the plan and the reconcile.

## Why it is worth less than it costs

The case is a mascot setting that changes while the launcher is on screen. A person cannot do that: opening the settings hides the launcher, and the next show picks with the new settings (`pick`, lines 195 to 216). What remains is a script on the control channel and the 100 ms of a fade-out. For those, the module is twice as long as picking needs, and the launcher has a way to swap a texture mid-life.

## Proposal

Keep `pick` and `remember`. Remove `Plan`, `plan`, `reconcile`, `redraw`, `apply_settings`, the settings subscription, `apply_mascot_settings` and `set_mascot`; `PreparedMascot` loses `file_size` and, if nothing else reads it, keeps `random` only for `remember`. A setting changed while a launcher shows applies at the next show.

This depends on the todo about reviving a fading launcher (`01M8MJQBC77FJ8T5BHN6307JGF`): if a show during the fade-out opens a new window, `revive` no longer needs `reconcile`. If the revival stays, `revive` can call `pick` again when the settings differ, without the plan.

What it loses: a control channel test that flips `mascotMode` and expects the open launcher to follow has to hide and show. Turning NSFW mascots off while one shows takes effect at the next show, which is at most one glance later.

## Effort and risk

Small. Mostly deletion and test removal. Check the settings page's own mascot preview, if it draws one, for a dependence on the lifecycle (it should read the settings itself).

## To assess

- Is there a way to change a mascot setting with the launcher open that a user has (a gadget command, a global shortcut that toggles NSFW)? If one is planned, the path has a user.

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds (line numbers drifted by up to 10). Depends on 01M8MJQBC7: whatever `revive` keeps, it can call `pick` again instead of the plan.

## Relations

- Relates to: [Replace a launcher that is shown again during its fade-out instead of reviving it](01M8MJQBC77FJ8T5BHN6307JGF-replace-a-launcher-that-is-shown-again-during-its-fade-out-instead-of.md)

Found by Fable in the review of 2026-11-29 (rendering).
