---
title: "A closed settings window often keeps its Metal layer and its graphics memory"
kind: bug
component: ui
status: needs-discussion
origin: review
tags: [memory, rendering, macos]
---
# A closed settings window often keeps its Metal layer and its graphics memory

After the settings window closes, the app often keeps one `CAMetalLayer` alive with its IOSurfaces (17 to 111 MB), although our NSWindow, the GPUI view, the GPUI renderer and the drawables are gone. Left alone it stays for at least 10 minutes (630 s measured); opening another window frees it in most cases. Found and investigated on 2026-12-06 on a Mac (Apple M4 Pro, macOS 27.0.1, release bundles of `main` 84e764b6 and cce737ea); the cause is not found and there is no fix. The fault is the same on GPUI 0.3.0: measured again on 2027-01-01, 12 of 32 closes kept the memory. Apart from that second series, the details below come from the investigation in December, with GPUI from zed 2ef6b6b.

## Measurement

Test instance on a throw-away profile, warm start, `window.open {"id":"settings"}` over the control socket, 4 to 5 s, `window.close`, then the IOSurface total of `footprint -f bytes -p <pid>` every second.

- Settings window: stuck in about 30 to 60 % of closes, in most runs at the first or second close (11 of 14 uninstrumented runs). The footprint stays 44 to 56 MB above a clean close.
- Update window: 0 of 3 stuck, freed after 1 s. Launcher (`show`, `dismiss`): 8 of 8 freed within 1 s.
- Welcome window: not affected; it refuses `window.close` (`{"closed":false}`) until its last page.
- A clean close still ends 11 to 14 MB above the idle before the open (51 to 54 against 38 to 40 MB).

Measured again on 2027-01-01 (same Mac and macOS, release bundle of `14b56ee81`, GPUI 0.3.0, 4 warm instances of 8 closes, window open for 4 s; stuck means IOSurface above 0 at 12 s after the close):

- 12 of 32 closes stuck (4, 4, 2 and 2 of 8), against 9 of 32 in December for the unchanged build. Small differences between the two say nothing, as the rate swings that much from instance to instance.
- A stuck close kept 60 to 111 MB, more than the 17 to 52 MB of December. Why the surfaces are larger was not looked into. Two instances ended with a stuck close, and both still held all of it 60 s later.
- The memory can add up: once a second close stuck while the first was still held, 194 MB together.
- Opening the settings again freed the older surfaces in most tries.
- A clean close dropped the surfaces after 5.4 to 6.5 s, in 4 closes at once. Of those that took longer, the footprint then stood at 48 to 59 MB, against 33 to 35 MB before the first open.

## What is established

- The stuck object is one `CAMetalLayer` with `retainCount` 1, without superlayer, delegate or sublayers; its `contents` is its `CAImageQueue`, which holds the IOSurfaces. No `CAMetalDrawable` is alive.
- No heap object, static or stack holds a strong pointer to it: a scan of all writable memory found 14 words equal to its address, all back pointers (`CAMetalLayer._priv`, the CA layer impl), address copies in FramePacing.framework (`FPMTLMetricsMTLLayerTracking`, `FPCAMetalLayerState`, keyed by address), an os_log buffer and stale stack words. It is not in the main thread's autorelease pool (`_objc_autoreleasePoolPrint()`). The last owner is internal to Core Animation, and the CALayer reference count is in neither the isa word nor the impl block, so a watchpoint cannot follow it.
- In a clean close the layer is freed by `-[CAMetalLayer dealloc]` from `CA::Transaction::commit()` in the main-thread run loop observer (`CA::Transaction::flush_as_runloop_observer`, AppKit `stepTransactionFlush`), found with a hardware watchpoint on the isa word.
- It is a race on the main thread between the removal of the view (`-[NSView _finalize]` from GPUI `dealloc_view`, `CA::Layer::remove_from_superlayer`) and that commit: any slowdown of the close path hides it. A retain/release interposer (even without output) gave 0 stuck in 65 closes, lldb breakpoints on the removal functions and `CA::Transaction::commit` 0 in 40. Breakpoints off the close path (dealloc, `nextDrawable`, image queue callbacks) do not hide it.
- A stuck layer is often freed by opening a new window (the settings window again in most tries, the update window once within 4 s), and in 5 of 8 tries by an lldb attach with any expression on the main thread. It is not freed by showing the launcher, control calls, mouse moves, SIGSTOP/SIGCONT, or a dirty `CATransaction` begin/commit/flush evaluated from lldb.
- All windows, the launcher included, leave through the same `remove_window` (`crates/torchsnap-app/src/shell/registry.rs`). GPUI's `MacWindow::drop` (`gpui_platform_macos` 0.3.0, `src/window.rs:1465`) calls `renderer.destroy()` (a no-op in `gpui_platform_apple` 0.3.0, `src/metal_renderer.rs:457`) and then `[window close]; [window autorelease]` in a foreground task.
- Creating an `NSWindow` from lldb was enough to free a stuck layer, before the window was shown.
- Opening and closing the update window does not always free it: once a layer of 34.9 MB stayed through 55 seconds of that.
- How long the window was open does not matter much: 2 of 8 closes stuck after 1 second, 1 of 8 after 15 seconds.

## Tried, without effect

Each as a spike, 8 closes against the unmodified build (3 to 5 of 8 stuck): shrinking the drawable to 1x1 before removal (5 of 8), `orderOut` first (4 of 8), `CATransaction flush` after removal (3 of 8), posting an NSEvent after removal (2 of 8), no close animation (7 of 16), `removeFromSuperlayer` plus flush before `remove_window` (2 of 8), flush only (4 of 8). All within the noise.

Teardown like the launcher's (2026-12-06, warm instances, 8 closes per instance, order alternated; stuck means IOSurface above 0 at 12 s after the close). The launcher fades for 100 ms, presenting a frame about every 16 ms, and is removed from a timer; settings has no fade and is removed in the turn of the close (`registry::close`, `force_close`). Variants for the settings window, removed after a schedule: unchanged 9 of 32 stuck (4, 1, 2, 2 of 8), `window.refresh()` every 16 ms for 144 ms then removal 4 of 16, removal after 150 ms without frames 5 of 16, one refresh and removal 20 ms later 17 of 32 (7 and 5 of 8, then 2 and 3 of 8 in a repeat). No effect: the presented frames and the delay are not what keeps the launcher clean. The unchanged build swings from 1 to 4 of 8 between instances, so 8 closes cannot separate small effects. Many clean closes release the IOSurface only after 4 to 8 s, so a stuck close looks like the same release coming late or never.

Instruments (2026-12-06, at the screen of a Mac; how to set it up is in `docs/development.md`, "Profiling with Instruments"):

- Allocations with "Record reference counts" hides the race: 0 stuck in 66 closes (16 and 50) of a copy signed with `get-task-allow`, while the same copy without the recorder stuck at its first close (52.4 MB). A reference count history of a stuck layer cannot be recorded this way.
- Animation Hitches (sampling from outside the process) does not hide it: stuck at the 4th of 16 closes. Main-thread samples show the same order in clean and stuck closes: `gpui_macos::window::close_window` (from `MacWindow::drop`), `-[NSWindow dealloc]` from `dealloc_window` in the autorelease pool pop, `dealloc_view`, `drop_window_state`, the `MetalRenderer` drop, then a run loop observer `CA::Transaction::commit()` about 260 ms later. So a commit does run after the removal in a stuck close too. During the close, a dispatch worker runs AppKit's close animation (`_NSWindowTransformAnimation`) and commits CA transactions from that thread (`CA::Transaction::pop()` in `NSPerformVisuallyAtomicChange`), within 1 ms of the main-thread commit in the stuck close and also in a clean one.
- `xctrace` cannot record over ssh. It fails with the authorization error -60007 and needs a session at the screen.

## Hypotheses (not proven)

- A: a Core Animation-internal owner is queued for release by a transaction commit, but the commit that should drop it ran before the owner was queued, and later commits on a quiet main thread do not revisit it. Against it: a dirty commit from lldb did not free it, and a main-thread commit runs after the removal in a stuck close as in a clean one.
- B: the owner is the image queue's registration with the render server, released by an acknowledgement that does not come for a window that left the screen. Against it: the drawable callback counts of a stuck and a good layer are alike, and presenting frames until the removal, as the launcher does, did not help.

## Next steps

1. Open the settings window as a panel like the launcher (`WindowKind::PopUp`, `Presentation::Panel`) and measure at least 32 closes against 32. If it stops sticking, panel against window is the difference. Not built yet. The update window, also a normal window, was clean in 3 of 3, a small sample.
2. Commit-level tracing without the Allocations cost: Time Profiler with high-frequency sampling, or a kdebug filter on Core Animation's trace codes (`CA::Context::commit_transaction` calls `__kdebug_trace64`), to see which commit drops the layer in a clean close and what that commit does differently in a stuck one. Not tried.
3. The close animation's worker thread commits CA transactions around the teardown. Whether closing without that animation changes the rate was measured only once (7 of 16 stuck, no change); a run with `animationBehavior` None and a larger sample would settle it.
4. Not proposed: opening and closing an invisible 1x1 window after each close. It would likely free the memory, but works around a cause nobody understands.

## Relations

- Relates to: [Draw the launcher with two Metal drawables instead of three](01M95CHXJVD083AGD9HVN8T1AS-draw-the-launcher-with-two-metal-drawables-instead-of-three.md)
