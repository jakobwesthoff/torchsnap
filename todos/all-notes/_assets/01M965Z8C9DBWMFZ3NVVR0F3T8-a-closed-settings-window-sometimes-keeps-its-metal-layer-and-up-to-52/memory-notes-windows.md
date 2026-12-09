# notes-windows (package drawables), 2026-12-06

- Mac main is 84e764b6 (brief says 48e1b3f1: object does not exist there). Worktree torchsnap-mem-windows, branch mem-windows created from main 84e764b6.
- Script /tmp/closewin.sh on the Mac (copy in /tmp/claude-1000/scr/closewin.sh on mother): warm instance (start 20 s, kill, restart), dismiss, 15 s, then per repeat window.open id, 5 s, window.close id, sample 60 x 1 s (footprint -f bytes: total, IOSurface, IOAccelerator, IOAccelerator (graphics)).
- Probe run (settings, 1 repeat, bundle of main): base 37.8; open+5s 131.0 (IOSurface 66.8, accel gfx 8.2); close+1s 49.0 (IOSurface 0.0, accel gfx 2.4), stays 48.8 through +16s. So with window.close over the socket the drawables go at once; residual +11 MB (graphics 2.4 + others).

## Measurement 1 (bundle of main 84e764b6, warm instance, window.open then window.close over the socket, 3 repeats per window, 60 s sampled each second)
Raw: attribution-data/windows-close-main.out (555 lines). Selected rows (footprint MB / IOSurface MB):
- settings r1: open+5s 223.9/44.5, close+1s 95.6/44.5, unchanged at +60 s (95.3/44.5). NEVER released without another event.
- settings r2: open 147.7/80.1 (the 44.5 of r1 still held plus the new window), close+5s 96.3/44.5, +10s 51.5/0.0 (released between +5 and +10 s).
- settings r3: open 245.1/52.4, close+5s 106.6/52.4, +10s 54.1/0.0 (released between +5 and +10 s).
- update r1-r3: IOSurface 21.5/28.6/21.2 at open, 0.0 at +1 s every time, footprint 50.6-51.2 afterwards. Fine.
- welcome: footprint and IOSurface (53.4) never change over 3 repeats x 60 s: suspicious, probably window.close is refused (welcome may_close), i.e. the window never closed. To verify in experiment 2.
- Residual after a clean close: 51-54 MB total against base 38-40 (IOAccelerator graphics 2.4-4.4 MB, rest per-process state).

## Experiments 2-5 (Mac, bundle of main, warm instance, settings open 4 s then window.close; scripts wake*.sh in /tmp/claude-1000/scr on mother)
- welcome: `window.close welcome` answers {"closed":false} (may_close refuses until its last page), so measurement 1's welcome rows measure an open window, not a closed one. Not a leak.
- A stuck settings close is not woken by: a control `status` call, a 1 px mouse move (CGEventPost), opening and closing the update window (wake2: 34.9 MB stuck through 55 s of that).
- Release time of the settings drawables after a close varies: attempt series (wake5, 6 closes, 22 s each): 0.0 at +2 s (1 of 6), 0.0 at +22 s (2 of 6), still held at +22 s (3 of 6). Series wake2: released after ~6 s (1), stuck >55 s (1). Measurement 1: stuck >60 s (1), released at +5..10 s (2).
- heap counts (wake5): after a close the GPUIView is gone (1 -> 0), the NSWindow of the app is gone, but 1 CAMetalLayer stays alive exactly while IOSurface is held (CAMetalLayer=1 with 53.4/34.9 MB, CAMetalLayer absent when 0.0). So the native view and window are released at once; the CAMetalLayer with its 3 drawables is kept by something else for 5 s .. >60 s.
- Not diagnosable here: leaks --traceTree and lldb refuse the signed bundle ("not debuggable").

## Why (so far)
- registry.rs:559 `remove_window` is the single removal path for every window, launcher included (force_close 457-460, finish_close 536-541). Settings, update, welcome and launcher all go through the same `Window::remove_window`; before_remove (launcher/window.rs:102) only closes the view's session, it releases no graphics memory. So the launcher's teardown differs only in the fade (frames drawn until removal) and in being a panel, not in code that frees memory.
- GPUI side (zed 2ef6b6b, crates/gpui_macos/src/window.rs:1465 `impl Drop for MacWindow`): drops accesskit adapter, `renderer.destroy()` (crates/gpui_apple/src/metal_renderer.rs:453, a no-op "nothing to do"), invalidates the display link, then a foreground task does `[window close]; [window autorelease]`. The CAMetalLayer lives in MacWindowState (dropped with the native view in dealloc_window/dealloc_view, window.rs:2788).
- Observation: the GPUIView and the app's NSWindow are gone 2 s after close in every attempt, only the CAMetalLayer (3 drawables) lingers. Spike (not the fix): variants selected by TS_EXP in a build of branch mem-windows: size (shrink drawableSize before removal), orderout, flush (CATransaction flush 150 ms/1 s after), event (post an NSEvent so the main loop's pool drains). Build log /tmp/bs.log on the Mac, script /tmp/buildspike.sh.

## Spike variants (build of branch mem-windows plus attribution-data/windows-spike.patch, reverted afterwards; raw: attribution-data/windows-spike-variants.out, -launcher-hold.out, -noanim.out)
Settings open 4 s, window.close, sample IOSurface until 0 or 25 s. "stuck" = still held after 25 s. 8 closes per variant:
- no variant: 5 stuck, 3 released at ~5 s. (hold 1 s: 2 of 8 stuck; hold 15 s: 1 of 8 stuck.)
- size (drawableSize 1x1 before removal): 5 stuck. orderout before removal: 4 stuck. CATransaction.flush at +150 ms and +1 s: 3 stuck. Posted application-defined NSEvent at +150 ms and +1 s: 2 stuck (noise level; both stuck cases stay stuck).
- noanim (animationBehavior None on the settings window, as the launcher panel has, window.rs:75): 7 of 16 stuck. So the AppKit close animation is not the cause.
- launcher (control `show`, 4 s, `dismiss`): 8 of 8 released within 1 s. update window: 0 of 3 stuck (measurement 1).
- Result: bimodal. Either the CAMetalLayer with its 1-3 drawables goes within 0-6 s, or it stays >25 s, in 30 to 60 % of the closes of the settings window. The stuck amount is 17.5, 35 or 52 MB (1, 2 or 3 drawables). A later close of another window does not reliably free it.

## Conclusion (2026-12-06)
- Reproduced: the settings window's CAMetalLayer (17.5-52 MB IOSurface, plus about 11 MB more footprint than before the open) stays after window.close in about 30-60 % of the closes, for at least 60 s; a later open/close of the same window freed an earlier stuck one in measurement 1 but not in wake2. The update window is released at +1 s every time (0 of 3 stuck); the launcher 8 of 8 within 1 s. The welcome window cannot be closed over the socket (closed:false), it was not measured.
- Cause not isolated. Excluded: the registry (one removal path for all windows, no handle or entity kept: the GPUIView and the NSWindow are gone 2 s after close), the AppKit close animation, an undrained pool woken by an NSEvent, a CA transaction flush, orderOut, shrinking the drawable. Not reachable here: lldb attach and leaks --traceTree refuse the signed bundle.
- No fix, no commit, no CHANGELOG entry. Worktree torchsnap-mem-windows branch mem-windows is clean at main 84e764b6. A release target dir of my spike builds stays at /private/tmp/torchsnap-release-501-9e950b63 (mine, safe to delete).
- Next steps for whoever continues: Instruments (Allocations with retain/release history on CAMetalLayer, or the Metal System Trace) on an unsigned debug build to see who holds the layer; try CA_DEBUG_TRANSACTIONS; compare settings with the launcher by giving the launcher's Presentation::Panel to the settings window; check whether Metal completed handlers or accesskit still hold the view (gpui_macos window.rs:1465 comment).
