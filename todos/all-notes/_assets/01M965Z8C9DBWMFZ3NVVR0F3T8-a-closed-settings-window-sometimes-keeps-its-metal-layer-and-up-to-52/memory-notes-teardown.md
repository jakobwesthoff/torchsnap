# notes-teardown (does the settings window stop sticking when torn down like the launcher), 2026-12-06

## What the launcher's teardown has that the settings window lacks
Code read at cce737ea (Mac worktree torchsnap-mem-windows; paths are `crates/torchsnap-app/src/shell/` there, `windows/registry.rs` on main).
- Fade: `Launcher` declares `FADE = Some(100 ms out)` (`windows/launcher/window.rs`). `fade::close_faded` (`shell/fade.rs:49`) calls `motion::fade_out` and `registry::close_after`, which moves the window from `open` to `closing` and removes it from a timer (`registry.rs close_after`, `finish_close`). The settings window has `FADE = None`, and `registry::close` (called by the control `window.close`, `control_host.rs:292`) goes straight to `force_close`, so `remove_window` runs in the turn of the close.
- Frames during removal: the fading launcher root draws through `motion::window_fade` (`launcher/root.rs:53`), which calls `request_animation_frame` while the tween runs. The window presents a frame about every 16 ms until the removal. Settings has no such root; a static window presented its last frame seconds before the close (run 11: all drawable callbacks ended 3.5 s before the close).
- Panel vs window: launcher is `Presentation::Panel`, `WindowKind::PopUp`, borderless transparent, `inactive_frame_interval: None`. Settings is `Presentation::Activate`, `WindowKind::Normal` with titlebar. The update window is also Activate/Normal, has no fade, and went 3 of 3 clean, so the panel/window difference alone does not explain it (sample is small).
- Order of calls: both end in `before_remove` hook, then `Window::remove_window()` (sets `removed`), after which GPUI drops `MacWindow` (`gpui_macos/src/window.rs` Drop, ~1465): drops the accesskit adapter, `renderer.destroy()` (a no-op in `gpui_apple/src/metal_renderer.rs:453`), invalidates the frame source, clears the delegate, and `[NSWindow close]` + `autorelease` in a foreground task. Same for both; the difference is only what happened before: a fade timer of 100 ms with continuous frames (launcher) versus removal right away from a static window (settings).
- `before_remove`: launcher closes its view session; settings has none. Not related to the layer.

## Prototype
`registry::close` for `WindowId::Settings` with `TS_TEARDOWN` set takes the window out of `open`, puts it in `closing` and removes it after a schedule:
- `delay`: 150 ms, no redraw (control for the delay alone).
- `frames`: `window.refresh()` every 16 ms, 9 times, then removal (the launcher's frames during removal, no opacity change).
- `oneframe`: one `refresh()`, removal 20 ms later.
Unset: unchanged close. No GPUI patch needed. Real opacity fade of the settings root (`window_fade`) is not built: `frames` has the same presented frames, a fade would add only a changing opacity.

### 18:24 build
SSH to the Mac, in the worktree: `CARGO_TARGET_DIR=/tmp/ts-teardown-target zsh -l -c "just bundle"` (log /tmp/ts-teardown-bundle.log on the Mac). The recipe wrote the bundle to the worktree's `target/bundle/Torchsnap.app`, not under the target dir; copied to ~/scratch/teardown/Torchsnap.app. `strings` finds `TS_TEARDOWN` in the binary. Meaning: one bundle with all three variants; unset variable runs the unchanged close.

### 18:52 round 1: 8 instances of 8 closes (windows-scripts/teardown-all.sh, teardown.sh; raw attribution-data/teardown/results-round1.log)
Command: `bash /tmp/ts-teardown-all.sh` on the Mac, order none, frames, oneframe, delay, delay, oneframe, frames, none; each instance warm (start, 20 s, kill, restart, dismiss, 15 s), 8 x (`window.open settings`, 4 s, `window.close settings`, IOSurface every second for 15 s). Stuck = IOSurface above 0.0 at 12 s after the close.
| variant | instance 1 | instance 2 | total of 16 |
| none | 4 of 8 | 1 of 8 | 5 |
| frames (refresh every 16 ms for 144 ms, then removal) | 2 | 2 | 4 |
| delay (removal after 150 ms, no frames) | 3 | 2 | 5 |
| oneframe (one refresh, removal 20 ms later) | 7 | 5 | 12 |
Meaning: nothing fixes it. `frames`, the closest copy of the launcher's frames-until-removal, is 4 of 16 against 5 of 16 baseline, no difference. `delay` is the same. `oneframe` is worse (12 of 16): a frame presented just before the removal makes sticking more likely. The baseline itself varies 4 of 8 against 1 of 8 between instances, so 8 closes cannot separate small effects; a repeat of oneframe against none follows.
Observation in the series: many "ok" closes keep the IOSurface for 4 to 8 s and then drop to 0, so a stuck layer is a release that comes late or never, not two different mechanisms.

### 19:20 round 2: oneframe against none, 4 instances of 8 (raw attribution-data/teardown/results-round2.log)
Order oneframe, none, none, oneframe. Result: oneframe 2 and 3 of 8 (5 of 16), none 2 and 2 of 8 (4 of 16).
Totals of both rounds: none 9 of 32, frames 4 of 16, delay 5 of 16, oneframe 17 of 32. The 12 of 16 of oneframe in round 1 did not repeat (5 of 16), so it was a run-to-run swing like the baseline's 4 of 8 against 1 of 8, not an effect of the variant.
Conclusion: no variant lowers the stuck rate. Frames until the removal (`frames`, the launcher's sequence without the opacity change), a delayed removal alone (`delay`) and a removal right after one frame (`oneframe`) all stay in the baseline's range of 12 to 50 %. A real opacity fade was not built (same presented frames). Combined with the earlier detach/flush variants (3, 2, 4 of 8), the teardown order of calls in our code does not decide whether the layer sticks. What stays untested: the launcher's panel (NSPanel, borderless, transparent) as the difference, e.g. a settings window as `WindowKind::PopUp`, which GPUI turns into an NSPanel; and a layer that is not opaque/transparent background.
