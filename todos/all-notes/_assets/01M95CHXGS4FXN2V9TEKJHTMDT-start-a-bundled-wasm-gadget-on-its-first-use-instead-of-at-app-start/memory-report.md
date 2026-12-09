# Memory of Torchsnap 0.17.0-beta.3: what changed since QA3, and what to save

2026-12-05, Mac (Apple M4 Pro, 24 GB, macOS 27.0.1), release builds of `main` 84e764b6, measured as test instances on throw-away profiles. All MB are `phys_footprint` (`footprint`, `tools/memsnap`). Sources: `notes-attribution.md`, `notes-history.md`, `notes-optimize.md`, `notes-code.md`, `warm-vs-cold.out`, `idle-breakdown.out` in this folder.

## The benchmark measured a cold start

`just bench-memory` starts each run on a fresh profile. The gadgets' compile cache and the app icon cache are empty, so the first minute compiles five WASM gadgets in parallel and draws every app and settings icon. Same build, same profile:

| State | MB |
|---|---|
| cold, 10 s | 113 (the benchmark's idle value) |
| cold, 60 s | 56 |
| warm (second start), 10 s and 60 s | 37-39 |
| warm, launcher open with "Safari" | 194-198 |
| warm, 5 s after dismiss | 40-43 |

Warm idle by gadgets: 22 MB with every gadget off, +3 MB for the native gadgets, +15 MB for the five WASM gadgets (most of it heap that stays after their start, not live data).

## What changed since QA3 (23 MB idle, 2026-11-15)

QA3 measured the bare binary without WASM gadgets. The history series measured the commits between QA3 (46c74fbb) and 84e764b6 the same way, warm and cold:

| Change | Effect | Commit |
|---|---|---|
| App and settings-pane discovery with icon extraction moved into the platform crate (merge of `rw-t1`) | cold start 23 -> 80 MB, gone after 15-60 s; warm unchanged | db4edd24 (line 38) |
| Warnings of Torchsnap's own code write their stack to the log file | warm idle +5 MB, launcher open +16 MB (a 6 MB symbol table loaded at the first WARN, kept for the process life) | 7f924b83 |
| Inter Italic bundled | launcher open +12 MB | 4648ce2b |
| Footer hints wrap, room for a second line | launcher open +17 MB | 271c3aa2 |
| WASM gadgets' share grew from 9 to 17 MB warm | warm idle +8 MB over time | not bisected |
| later work | launcher open +8-10 MB | not bisected |

Warm idle today: host 22-25 MB, with the gadgets 37-43 MB. Launcher open: about 158 MB at QA3's time, 195-209 today.

## Where the launcher's memory goes

With the launcher open, about 155 MB above idle are graphics memory: 114 MB GPU driver pool, 30 MB for three window-sized drawables (1616 x 1592 px each), 10 MB GPU buffers and atlases. All of it is freed when the launcher closes.

The 114 MB pool does not depend on window size, shadow, layer opacity or the query. It stays in the footprint because the launcher redraws twice a second for as long as it is open: the text caret blinks forever (`crates/torchsnap-ui/src/text/text_field.rs`, `reset_blink`, `cx.notify()` every 500 ms). A window that stops drawing (the settings window without a focused field) lets the driver mark the pool volatile, and it leaves the footprint.

## Measured optimizations (prototypes on branch `memopt`, Mac worktree `torchsnap-memopt`)

| Experiment | Saving | Notes |
|---|---|---|
| E4: caret stops blinking after 5 s without input | launcher open 196 -> 77-82 MB (warm); the first 5-6 s still about 200 MB; typing restarts it | 9 lines in `text_field.rs`; a UX decision |
| E3: autorelease pool around each icon draw | cold idle at 10 s 123 -> 87 MB | `platform/src/macos/icons.rs`; warm unchanged |
| E2: compile the gadgets of a first start one at a time | cold about -10 MB | mutex in `cached_component.rs` |
| E5: no in-process symbol resolution of stacks | warm idle 38 -> 33 MB (history: launcher open -16) | prototype drops the stack text; production would log raw addresses and symbolize offline |
| Two drawables instead of three | launcher open -10 MB | needs a GPUI patch (`metal_renderer.rs` hardcodes 3) |
| E1: `malloc_zone_pressure_relief` | nothing | drop |

Not tried: starting WASM gadgets on first use, smaller linear memories, loading emoji or bang data on demand, fewer font faces, the footer's second line.

Side finding: after the settings, welcome or update window closes, its drawables (17-52 MB) can stay in the footprint until the next such event.

## Benchmark

`tools/bench-memory` measures only the cold start. A warm phase (start once, wait, start again on the same profile) would show what a user sees from the second start on; the cold phase still matters, as every first start and every update compiles again.

## Outcome (added 2026-12-07)

What became of the findings above, after asqr rounds 207 to 212:

- Caret blink (E4): left as it is (round 207); the memory is freed when the launcher closes.
- E3: built properly, on GitHub main as cce737eaf (pools around icon drawing, application lookup and the pasteboard type check, with a footprint test). Measured: cold idle at 10 s about -30 MB; cold idle at 60 s not lower (2 of 3 runs higher); warm idle about -1 MB (notes-e3.md, e3-results.txt).
- Benchmark: `tools/bench-memory` measures a cold and a warm start, on GitHub main as 970420752 (notes-bench.md, bench-data/).
- E2, E5, WASM gadgets on first use, two drawables: todos with `needs-discussion` and their downsides (27322e087).
- Side finding (closed windows' drawables): only the settings window is affected; welcome refuses `window.close` and the update window and launcher free at once. Three investigations found no owner and no fix (notes-windows.md, notes-instruments.md, notes-teardown.md, instruments-gui/). Everything is in todo 01M965Z8C9 ("A closed settings window sometimes keeps its Metal layer and up to 52 MB of graphics memory", last updated f34f6a766); paused by Jakob on 2026-12-07.
- How to record the app with Instruments' Allocations (a copy signed with `get-task-allow`): `docs/development.md`, "Profiling with Instruments" (153cf625a, ab5ea4858).
