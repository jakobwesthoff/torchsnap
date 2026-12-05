---
title: "The launcher keeps its mascot image when it is removed without the fade"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, memory]
---
# The launcher keeps its mascot image when it is removed without the fade

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O2-3, at `542da996`). The mascot is released only through the `on_closed` callback of the faded close. Every other way the launcher window goes away leaves the decoded mascot in `LauncherSession` and `MascotLifecycle.shown` true, against ADR 0094's promise that the hidden launcher holds no decoded image.

## Problem

`crates/torchsnap-app/src/windows/launcher/session.rs` (around lines 109-157): `show_mascot` runs before `registry::open`; `release_mascot` (`mascot_lifecycle.rs`, around 206) is passed only to the faded close (around 152). Other removal paths: a failed panel show right after `show_mascot` (`shell/registry.rs` around 324 `force_close`, then `finish_close` finds no closing entry, around 456); `window.close launcher` over the control channel (`adapters/control_host.rs` around 268-270, `registry::close`, then `force_close` around 375-382); GPUI closing the window itself. Read in the code (2026-11-17).

Confirmed from the other side on 2026-11-17 by the rw-refcell agent (`session.rs` around 116-126, `registry.rs` around 375-382 and 427-433, `mascot_lifecycle.rs` around 206). rw-refcell moves the native show of the launcher into a foreground task that runs after `open` returns (ADR 0100), so after it merges the failed-show path is that task, not `show_panel`; the removal hook has to cover it there.

## Impact

The image (up to 384 px RGBA plus its atlas entry) stays held; `apply_settings` (`mascot_lifecycle.rs`, around 225-242) re-decodes on every mascot setting change while nothing shows; the shown character is never recorded in the recent characters. A harness closing with `window.close` sees state a user never produces.

## Suggested fix

Tie the release to the window's removal, not to the fade: the registry runs a per-window removal hook (`WindowSpec::closed(cx)` or a callback registered at open) on every removal path (`finish_close`, `force_close` of an open window, `watch_closes`), and the launcher releases the mascot there. Route control `window.close(launcher)` through the launcher's dismiss, as `actions::close_active_window` (`actions.rs`, around 56-60) already does.

## Test

Session test: fake platform failing `NativeWindow::show_without_activation`, `show(cx)`, then `prepared_mascot(cx)` is None. Control test: open the launcher, `window_close("launcher")`, `prepared_mascot` is None and the recent characters grew by one.

## Relations

- Relates to: [Opening the launcher from the tray or control channel skips its mascot](01M7MPZHYJXH4PTVXT3YAWT2R3-opening-the-launcher-from-the-tray-or-control-channel-skips-its-mascot.md), the matching open-side hook
