# Memory optimization prototypes (2026-12-05)

## Setup
- Worktree on the Mac: ~/Development/github/jakobwesthoff/torchsnap-memopt, branch `memopt` from main 84e764b6. Cold `just bundle` finished (about 20 min).
- Measure script: optimize-tools/scenario.sh (copy at /tmp/memopt-scenario.sh on the Mac), driven by /tmp/memopt-runset.sh. Phases: idle 10 s, idle 60 s, visible (show + query Safari, 3 s), 5 s after dismiss, 5 s after 20 show/dismiss cycles. Value = `footprint -f bytes -p <pid>` total (phys_footprint), plus top categories. Results append to /tmp/memopt-results.txt on the Mac.
- Observation before measuring: a benchmark profile is fresh, so the five bundled WASM gadgets are COMPILED at every benchmark start (compile cache miss, crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs:283 `compile`). The 46 MB "reclaimable" Malloc Small of the with-gadgets idle breakdown is plausibly Winch compile garbage. A real user has a compile-cache hit from the second launch on. So every build is measured cold (`cN`, like bench-memory) and warm (`cN-warm`: profile started once, killed, started again).
- The launcher window is already closed (not hidden) on dismiss: crates/torchsnap-app/src/windows/launcher/session.rs:150 `hide_window` -> `fade::close_faded`. Experiment 3 starts from that.

## Baseline (84e764b6, unchanged bundle of the memopt worktree), 3 cold + 3 warm runs
label | phase | phys_footprint | top categories (MB). Raw: /tmp/memopt-results-base.txt on the Mac
base-c1 | idle 10s | 123.2 MB | Malloc_Small=55.8 Foundation=30.7 Malloc_Large=20.0 Untagged=7.7 Stack=1.7 Malloc_Metadata=1.7 __DATA_DIRTY=1.4 page_table=1.0 __DATA=0.9 mapped_file=0.7 unused_dyld_shared_cache_area=0.5 __AUTH=0.3
base-c1 | idle 60s | 83.5 MB | Malloc_Small=54.1 Malloc_Large=13.9 Untagged=7.7 Malloc_Metadata=1.6 __DATA_DIRTY=1.4 __DATA=0.9 page_table=0.8 mapped_file=0.7 Stack=0.6 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=0.2 
base-c1 | visible Safari | 246.0 MB | Owned_physical_footprint_(unmapped)_(graphics)=114.2 Malloc_Small=56.8 IOSurface=30.0 Malloc_Large=13.9 IOAccelerator_(graphics)=10.5 Untagged=8.1 Owned_physical_footprint_(unmapped)=3.0 Mallo
base-c1 | after dismiss 5s | 90.8 MB | Malloc_Small=56.9 Malloc_Large=13.9 Untagged=8.1 IOAccelerator_(graphics)=2.4 Malloc_Metadata=1.7 __DATA_DIRTY=1.6 __DATA=1.1 Stack=1.1 page_table=0.9 mapped_file=0.7 unused_dyld_shared_cache
base-c1 | after 20 cycles | 92.5 MB | Malloc_Small=57.7 Malloc_Large=13.9 Untagged=8.1 IOAccelerator_(graphics)=3.4 Malloc_Metadata=1.7 __DATA_DIRTY=1.7 __DATA=1.1 Stack=0.9 page_table=0.9 mapped_file=0.7 unused_dyld_shared_cache_
base-c1-warm | idle 10s | 40.1 MB | Malloc_Small=25.0 Malloc_Large=5.8 Untagged=2.2 Malloc_Metadata=1.4 __DATA_DIRTY=1.3 __DATA=0.9 page_table=0.8 Stack=0.5 mapped_file=0.5 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=
base-c1-warm | idle 60s | 30.7 MB | Malloc_Small=15.6 Malloc_Large=5.8 Untagged=2.2 Malloc_Metadata=1.4 __DATA_DIRTY=1.3 __DATA=0.9 page_table=0.8 mapped_file=0.5 Stack=0.5 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=
base-c1-warm | visible Safari | 193.1 MB | Owned_physical_footprint_(unmapped)_(graphics)=114.2 IOSurface=30.0 Malloc_Small=18.2 IOAccelerator_(graphics)=10.5 Malloc_Large=5.8 Owned_physical_footprint_(unmapped)=3.0 Untagged=2.6 _
base-c1-warm | after dismiss 5s | 38.0 MB | Malloc_Small=18.3 Malloc_Large=5.8 Untagged=2.5 IOAccelerator_(graphics)=2.4 __DATA_DIRTY=1.6 Malloc_Metadata=1.4 __DATA=1.1 Stack=1.0 page_table=0.8 mapped_file=0.5 unused_dyld_shared_c
base-c1-warm | after 20 cycles | 39.8 MB | Malloc_Small=19.2 Malloc_Large=5.8 IOAccelerator_(graphics)=3.4 Untagged=2.5 __DATA_DIRTY=1.6 Malloc_Metadata=1.4 __DATA=1.1 page_table=0.8 Stack=0.7 mapped_file=0.5 unused_dyld_shared_ca
base-c2 | idle 10s | 131.8 MB | Malloc_Small=61.3 Foundation=30.7 Malloc_Large=23.6 Untagged=7.7 Malloc_Metadata=1.7 __DATA_DIRTY=1.4 Stack=1.1 page_table=1.0 __DATA=0.9 mapped_file=0.7 unused_dyld_shared_cache_area=0.5 __AUTH=0.3
base-c2 | idle 60s | 73.5 MB | Malloc_Small=44.7 Malloc_Large=13.9 Untagged=7.7 Malloc_Metadata=1.7 __DATA_DIRTY=1.4 __DATA=0.9 page_table=0.8 Stack=0.6 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=0.2 mapped_file=0.1 
base-c2 | visible Safari | 234.5 MB | Owned_physical_footprint_(unmapped)_(graphics)=114.2 Malloc_Small=45.9 IOSurface=30.0 Malloc_Large=13.9 IOAccelerator_(graphics)=10.5 Untagged=8.1 Owned_physical_footprint_(unmapped)=3.0 Mallo
base-c2 | after dismiss 5s | 79.4 MB | Malloc_Small=46.0 Malloc_Large=13.9 Untagged=8.1 IOAccelerator_(graphics)=2.4 Malloc_Metadata=1.7 __DATA_DIRTY=1.6 __DATA=1.1 Stack=1.1 page_table=0.9 unused_dyld_shared_cache_area=0.6 __AUTH
base-c2 | after 20 cycles | 80.5 MB | Malloc_Small=46.4 Malloc_Large=13.9 Untagged=8.1 IOAccelerator_(graphics)=3.4 Malloc_Metadata=1.7 __DATA_DIRTY=1.7 __DATA=1.1 page_table=0.9 Stack=0.8 unused_dyld_shared_cache_area=0.6 __AUTH=
base-c2-warm | idle 10s | 36.8 MB | Malloc_Small=22.2 Malloc_Large=5.8 Untagged=2.2 __DATA_DIRTY=1.3 Malloc_Metadata=1.3 __DATA=0.9 page_table=0.8 Stack=0.5 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=0.3 mapped_file=
base-c2-warm | idle 60s | 36.8 MB | Malloc_Small=22.2 Malloc_Large=5.8 Untagged=2.2 __DATA_DIRTY=1.3 Malloc_Metadata=1.3 __DATA=0.9 page_table=0.8 Stack=0.5 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=0.3 mapped_file=
base-c2-warm | visible Safari | 194.2 MB | Owned_physical_footprint_(unmapped)_(graphics)=114.2 IOSurface=30.0 Malloc_Small=19.8 IOAccelerator_(graphics)=10.5 Malloc_Large=5.8 Owned_physical_footprint_(unmapped)=3.0 Untagged=2.6 _
base-c2-warm | after dismiss 5s | 39.0 MB | Malloc_Small=19.9 Malloc_Large=5.8 Untagged=2.5 IOAccelerator_(graphics)=2.4 __DATA_DIRTY=1.6 Malloc_Metadata=1.4 __DATA=1.1 Stack=0.9 page_table=0.8 unused_dyld_shared_cache_area=0.5 __
base-c2-warm | after 20 cycles | 40.8 MB | Malloc_Small=20.7 Malloc_Large=5.8 IOAccelerator_(graphics)=3.4 Untagged=2.5 __DATA_DIRTY=1.6 Malloc_Metadata=1.4 __DATA=1.1 page_table=0.8 Stack=0.8 unused_dyld_shared_cache_area=0.5 __A
base-c3 | idle 10s | 120.4 MB | Malloc_Small=54.0 Foundation=30.7 Malloc_Large=20.0 Untagged=7.7 Malloc_Metadata=1.6 __DATA_DIRTY=1.4 Stack=1.3 page_table=1.0 __DATA=0.9 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=0.3
base-c3 | idle 60s | 72.2 MB | Malloc_Small=43.4 Malloc_Large=13.9 Untagged=7.7 Malloc_Metadata=1.6 __DATA_DIRTY=1.4 __DATA=0.9 page_table=0.8 Stack=0.6 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=0.3 mapped_file=0.1 
base-c3 | visible Safari | 215.2 MB | Owned_physical_footprint_(unmapped)_(graphics)=114.2 Malloc_Small=36.9 IOSurface=30.0 IOAccelerator_(graphics)=10.5 Untagged=8.1 Malloc_Large=3.6 Owned_physical_footprint_(unmapped)=3.0 Malloc
base-c3 | after dismiss 5s | 60.0 MB | Malloc_Small=37.0 Untagged=8.1 Malloc_Large=3.6 IOAccelerator_(graphics)=2.4 Malloc_Metadata=1.7 __DATA_DIRTY=1.6 __DATA=1.1 Stack=1.0 page_table=0.8 unused_dyld_shared_cache_area=0.6 __AUTH=
base-c3 | after 20 cycles | 61.9 MB | Malloc_Small=38.0 Untagged=8.1 Malloc_Large=3.6 IOAccelerator_(graphics)=3.4 Malloc_Metadata=1.7 __DATA_DIRTY=1.7 __DATA=1.1 Stack=0.8 page_table=0.8 unused_dyld_shared_cache_area=0.6 __AUTH=0
base-c3-warm | idle 10s | 38.6 MB | Malloc_Small=24.0 Malloc_Large=5.8 Untagged=2.2 __DATA_DIRTY=1.3 Malloc_Metadata=1.3 __DATA=0.9 page_table=0.8 Stack=0.6 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=0.3 mapped_file=
base-c3-warm | idle 60s | 38.6 MB | Malloc_Small=24.0 Malloc_Large=5.8 Untagged=2.2 __DATA_DIRTY=1.3 Malloc_Metadata=1.3 __DATA=0.9 page_table=0.8 Stack=0.6 unused_dyld_shared_cache_area=0.5 __AUTH=0.3 Malloc_Tiny=0.3 mapped_file=
base-c3-warm | visible Safari | 42.0 MB | Malloc_Small=25.0 Malloc_Large=3.6 Untagged=2.5 IOAccelerator_(graphics)=2.4 __DATA_DIRTY=1.6 Malloc_Metadata=1.4 __DATA=1.1 Stack=0.9 page_table=0.8 unused_dyld_shared_cache_area=0.5 __AU
base-c3-warm | after dismiss 5s | 41.9 MB | Malloc_Small=25.0 Malloc_Large=3.6 Untagged=2.5 IOAccelerator_(graphics)=2.4 __DATA_DIRTY=1.6 Malloc_Metadata=1.4 __DATA=1.1 Stack=0.8 page_table=0.8 unused_dyld_shared_cache_area=0.5 __
base-c3-warm | after 20 cycles | 43.2 MB | Malloc_Small=25.4 Malloc_Large=3.6 IOAccelerator_(graphics)=3.4 Untagged=2.5 __DATA_DIRTY=1.6 Malloc_Metadata=1.4 __DATA=1.1 page_table=0.8 Stack=0.8 unused_dyld_shared_cache_area=0.5 __A


Baseline summary (MB): cold idle10 120-132, idle60 72-84, visible 215-246, after dismiss 60-91, after 20 cycles 62-93. Warm idle10 37-40, idle60 31-39, visible 193-194 (one run 42: window not drawn, see below), after dismiss 38-42, after 20 cycles 40-43.
Cold values depend on how much freed malloc memory the allocator holds (Malloc Small 44-57 MB at 60 s); warm values are stable.

## Probes on the launcher visible cost (warm instance, scripts optimize-tools probe*.sh)
- Visible: "Owned physical footprint (unmapped) (graphics)" 114 MB + IOSurface 30 MB + IOAccelerator (graphics) 10-12 MB = +160 MB. It is identical in every run that draws the window.
- The 114 MB is NOT window-size dependent: the welcome window (smaller) shows 119 MB, devtools 119 MB, settings and update windows 79-80 MB (7 MB dirty + 72 MB shown as "reclaimable", i.e. not in the footprint). Only IOSurface (drawables) scales with size (settings 52 MB, welcome 26, update 17-35, launcher 30). So it is a fixed cost of a window's Metal renderer (device, library, 9 pipeline states, atlas, instance buffers), not drawable size or transparent padding.
- After the launcher is dismissed all graphics memory is released (IOSurface 0, IOAccelerator 2.5 MB). After a settings/welcome/update/devtools window is closed, its IOSurface drawables (17-52 MB) and a few MB of IOAccelerator stay in the footprint; after the next launcher dismiss they were still there (settings 52 MB). Side finding, not yet followed.
- Baseline run c3-warm "visible" read 42 MB: the show returned ok but no frame was drawn in that run (graphics 0). A visible number without the 114 MB graphics line is a run where the launcher did not draw; check for it in every table.

## Launcher visible cost: attribution of the +160 MB (builds b1..b5 with a patched local gpui copy, Mac /Users/jakob/gpui-memopt, commit af0c44379 adds only the [patch] table)
Trace via env `TS_MTL_TRACE=1` (own instrumentation in the gpui copy: `MTLDevice.currentAllocatedSize` and `proc_pid_rusage` phys_footprint at points of the first frame). Warm instance, first show:
- device created / library loaded / 9 pipelines built / atlas, queue, CV cache: phys_footprint 39.2 -> 39.7 MB (Metal 0.1 -> 0.5 MB).
- draw start 41.4, drawable acquired 41.5 (Metal 15.5), instance writer ready 41.5, primitives encoded 42.2 (Metal 18.2 MB).
- after the first command buffer completed (commit + presentDrawable + waitUntilCompleted): **phys_footprint 177.1 MB**. That step alone is +135 MB, and Metal's own allocated size is 18 MB then. The following frames: 189.5 (2nd drawable, +10), 199.7 MB (3rd drawable).
=> About 114 MB ("Owned physical footprint (unmapped) (graphics)") are allocated by the GPU driver when the first command buffer of a new MTLDevice/queue runs; Metal's resource accounting does not see it. Drawables are the other 30 MB (3 x 10.3 MB for 1616x1592 px) plus 10 MB IOAccelerator.
Variants (visible footprint, warm profile, same build):
- TS_NO_SHADOW (setHasShadow NO): 200 MB, same as without. Window shadow is not it.
- TS_DRAWABLE_SCALE=0.5 (drawable 808x796): graphics 113 MB, IOSurface 7.8 MB, footprint 175 MB. 0.25 (404x398): graphics 113 MB, 171 MB. => the 114 MB does not depend on the drawable size. Smaller window saves only the drawables (about 8 MB at half area).
- TS_DRAWABLES=2 (setMaximumDrawableCount 2): footprint 190 vs 201 MB (-10 MB, one drawable fewer). TS_DRAWABLES=1 aborts the process.
- TS_DEPTH_PRIVATE (depth texture Private instead of Memoryless): +10 MB (124 MB graphics). So depth is already memoryless.
- TS_FORCE_OPAQUE (CAMetalLayer opaque): 114 MB, same. Transparency is not it.
- Other windows (welcome, devtools) show the same 119 MB dirty; settings and update windows show 7 MB dirty + 72 MB "reclaimable" (purgeable, not in the footprint). Not explained.
- Everything is freed when the window closes (launcher dismiss: IOSurface 0, graphics 2.5 MB, footprint 45 MB with only gpui's atlas/buffers pools gone). Nothing grows over 20 cycles.
Conclusion: the biggest part of the +160 MB is a fixed cost the Metal driver charges for the first GPU work of each renderer. There is no app-side knob found; the drawable count (-10 MB) and a smaller window (drawables 10 MB per 1616x1592) are the only measured savings. Keeping the renderer alive between shows would not remove it either (it would be held permanently instead of 2 s per show).

## E1 malloc_zone_pressure_relief at 4/9/20 s after start and 1.5 s after every dismiss (commit a3eaa4cee), numbers include nothing else
Cold (3 runs): idle10 114-119, idle60 55-87, visible 216-228, after dismiss 61-73, after 20 cycles 62-74. Warm (3 runs): idle10 38-40, idle60 37-40, visible 198-200 (one 47: not drawn), after dismiss 42-47, after 20 cycles 45-48.
Baseline for comparison: cold idle60 72-84, after dismiss 60-91; warm idle60 31-39, after dismiss 38-42.
Result: no saving. Malloc Small is live or fragmented, not free: at cold idle60 it still holds 37-52 MB dirty after relief. Warm after-dismiss is 3-5 MB higher than baseline (noise or the thread). Verdict: do not ship E1.

## E3 autoreleasepool around each icon draw (commit d8a129a95, cumulative on E1; crates/torchsnap-platform/src/macos/icons.rs `file_icon_png`)
Cold (3): idle10 78-90, idle60 72-77, visible 217-218 (one 74: window not drawn), after dismiss 62-74, after 20 cycles 53-75. Warm (3): idle10 38-39, idle60 34-39, visible 196-198 (one 45: not drawn), after dismiss 41-45, after 20 cycles 42-47.
Cold idle10 drops from 114-132 (base, E1) to 78-90: the 31 MB "Foundation" category of the first 10 seconds is gone from the categories (autoreleased AppKit image objects of the cold icon pass). Idle60 is unchanged (72-77 vs 72-84): the Foundation memory was already gone by 60 s in the baseline.
Note: the runs of a series now run in parallel (cold series next to warm series); two windows on screen at once sometimes leave one window undrawn ("visible" 45-74 MB, no graphics line). Those values are not valid visible numbers.

## E2 compile the gadgets of a first start one at a time (commit cf1d16f31, cumulative E1+E3+E2; cached_component.rs `COMPILE_SERIAL` held in `first_acquire` during compile)
Cold (3): idle10 71-82, idle60 55-80, visible 216-218, after dismiss 61-63, after 20 cycles 57-63. Warm (3): idle10 40, idle60 35-40, visible 196 (one 36: not drawn), after dismiss 36-41, after 20 cycles 36-42.
vs E3 cold idle10 78-90, idle60 72-77: about -10 MB at 10 s, -5..-20 at 60 s, spread large. Malloc Large still 20 MB at 10 s in 3 of 3 runs, so the 20 MB large block is not the sum of parallel compiles; it is one big allocation (candidate: serialized component bytes or the biggest gadget's wasm/compile buffers).

## Why the launcher keeps the 114 MB driver pool dirty: the text caret blink (found with optimize-tools/frames.sh)
With TS_MTL_TRACE the visible launcher draws 5-6 frames per 3 s (two a second) for as long as it is shown: `crates/torchsnap-ui/src/text/text_field.rs` `reset_blink` toggles the caret every 500 ms with `cx.notify()` and never stops. The settings window has no focused field and no frames, and its pool turns volatile (reclaimable, outside phys_footprint) when the GPU is idle (attribution notes). Prototype E4 (commit below): after 10 toggles (5 s) without an edit or move the caret stays solid and no frame is drawn. Measured on a warm instance with the launcher open and left alone (frames.sh): footprint 200 MB at 3 s and 6 s, then 86 MB at 9 s (graphics 60 MB reclaimable), 83 MB from 18 s, i.e. -115 MB while the launcher sits open and idle. Typing wakes the pool again for as long as the user types.

## E4 caret stops blinking after 5 s (commit b26ce8a46, cumulative E1+E3+E2+E4; text_field.rs `reset_blink`)
Scenario now has an extra phase "visible 16s" (launcher shown, query Safari, 16 s later, nothing touched).
Cold (3): idle10 70-77, idle60 50-56, visible 3 s 209-211, **visible 16 s 95-97**, after dismiss 54-56, after 20 cycles 55-58. Warm (3): idle10 37-38, idle60 26-37, visible 3 s 196 (2 runs; one 33: not drawn), **visible 16 s 81-82** (one 32: not drawn), after dismiss 32-41, after 20 cycles 35-43.
=> with the caret solid the GPU goes idle, the 114 MB driver pool turns volatile and leaves phys_footprint: warm launcher open and idle 81 MB instead of about 196 MB. The first 5-6 s after show stay at about 196-210 MB (pool dirty while frames are drawn), so a short peak remains. A typist keeps it dirty while typing.

## E5 no in-app stack symbol resolution (commit 6fe9b4492; file_log.rs resolver returns an empty string, prototype only)
Warm (3): idle10 32.5-33.5 (-5 vs the others 37-40), idle60 29-32, visible 16 s 77-78, after dismiss 36-37, after 20 cycles 38-41. Cold idle10 66-75, idle60 65-69 (noise dominates).

## Results table (median of 3, range in brackets; MB phys_footprint; each row is cumulative on the one above: base, E1, E3, E2, E4, E5)
COLD (fresh profile, as bench-memory)
exp   idle10            idle60           visible 3s        visible 16s       after dismiss     after 20 cycles
base  123.2 (120-132)   73.5 (72-84)     234.5 (215-246)   -                 79.4 (60-91)      80.5 (62-92)
E1    117.6 (114-119)   66.6 (55-87)     225.0 (216-228)   -                 69.8 (61-73)      64.2 (62-74)
E3    87.3 (78-90)      73.4 (72-78)     217.3 (217-218)   -                 62.9 (62-74)      63.0 (53-75)
E2    76.0 (71-82)      55.0 (55-80)     216.6 (216-218)   -                 61.4 (61-62)      63.3 (57-63)
E4    75.0 (70-77)      54.6 (50-56)     209.6 (209-211)   95.2 (95-96)      54.2 (54-56)      56.0 (55-58)
E5    70.7 (66-75)      65.6 (65-69)     212.2 (206-223)   97.6 (91-108)     56.9 (50-68)      51.3 (51-58)
WARM (second start of the same profile)
base  38.6 (37-40)      36.8 (31-39)     193.6 (193-194)   -                 39.0 (38-42)      40.8 (40-43)
E1    38.4 (38-40)      38.1 (37-40)     198.6 (198-200)   -                 44.4 (42-47)      45.6 (44-48)
E3    38.7 (38-39)      38.6 (34-39)     196.9 (196-198)   -                 42.6 (41-45)      44.0 (42-47)
E2    39.7 (40-40)      39.3 (35-40)     195.4 (194-196)   -                 39.1 (36-41)      40.4 (36-42)
E4    37.7 (36-38)      36.5 (26-37)     195.9 (196-196)   81.5 (81-82)      40.5 (32-41)      42.4 (35-42)
E5    32.8 (32-34)      30.7 (29-32)     192.2 (192-193)   77.5 (77-78)      36.6 (36-37)      39.3 (38-41)
Visible values only count runs that drew the window (graphics line present); n=2 where one run did not draw.
Separate probe (gpui copy, env): maximumDrawableCount 2 saves 10 MB while visible (not in the table).
