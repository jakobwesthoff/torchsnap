# Torchsnap memory on the Mac: Cranelift against Winch, all bundled gadgets

Measured 2026-12-08 on imperius (Apple M-series, 14 cores, 24 GB, macOS 27.0.1) while
Jakob worked on it. Load average at the start of the runs was 1.6 to 5.6. Nothing opened
a window: no Torchsnap app binary, no `open`, no GUI process. The runs used a private
clone with the two Linux throw-away patches (compiler switch, in-process view test) on
`fa5a168c2`, release builds with the toolchain of `rust-toolchain.toml` (1.100.0). The
clone, its target directory and the profiles were deleted afterwards.

Raw data: `mac-raw/` (per run JSON, RSS traces, `/usr/bin/time -l` reports, footprint
JSON, `vmmap --summary`), `mac-raw-use/` (view test), `mac-aggregate.md` (every table),
`mac-scripts/` (build, driver, runner, aggregation, the macOS patch for the view test).

## Method

**Only the two non-GUI harnesses.** The real app was skipped, because it opens a window,
a Dock icon and a menu bar item.

1. `headless --serve` (`torchsnap-core` example, release). It loads the six bundled wasm
   gadgets from a resource directory (`TORCHSNAP_RESOURCE_DIR`, honoured by the example on
   every OS, so the Linux patch needed no change for macOS). The archives came from
   `just stage-bundled-gadgets` in the clone. A run starts on a fresh profile (cold, empty
   compile cache), then restarts on the same profile (warm), then answers 7 kinds of
   queries over the control socket (calculator, bangs, emoji picker, `:k`, open-url,
   awake, dictionary).
2. `zz_engine_memory_use`, the ignored in-process view test (release). It enables all six
   gadgets, opens views without a window, and times the emoji picker `:k` view. One
   discarded warm-up run per engine fills the compile cache, the measured run uses it.
   The Linux `/proc/self/smaps_rollup` reader is replaced by `ps -o rss` and `footprint`
   (`mac-scripts/patch_mac.py`).

**Metrics.** `ps -o rss` (RSS), `footprint -f bytes` (`phys_footprint` and its peak:
resident dirty plus compressed plus swapped memory the process owns, the figure Activity
Monitor shows as "Memory"), `/usr/bin/time -l` per process (maximum resident set size
and peak memory footprint of the whole run, user CPU), `.cwasm` sizes. A `vmmap --summary`
and a `footprint` JSON per warm run are saved in `mac-raw/`.

**Samples.** Cold: seconds after all six `.cwasm` files exist (10, 30, 35, 40, 45, 60 and
90 s). The 30 to 45 s samples give the cold idle value, the whole series is the
compile-heap timeline. Warm: 30, 35, 40, 45 s after start. After queries: 10 s after the
last query, then 4 samples 5 s apart. A run's value is the median of its samples, the
tables show median [min-max] over 5 repetitions. Engines alternate the order per
repetition (Winch first in 1, 3, 5; Cranelift first in 2, 4). Each cold run has a fresh
profile directory.

**Differences from the Linux method.**
- The headless example writes no log. "Time until all gadgets enabled" is the time until
  every gadget's `.cwasm` exists after process start (cold), and until the control socket
  exists (warm, so it says little). Linux took it from the app log.
- Linux reported `RSS` and `VmHWM`. On macOS the stable figure is `phys_footprint`, because
  `ps` RSS drops when the compressor takes idle pages (see below).
- No real app run, so no GPUI, no window and no Mac services in the numbers.
- The binary is a plain release build from `cargo`, not the signed, hardened bundle.

## Results: headless core example, release

Memory in MB. Cranelift / Winch is the ratio of the medians.

| scenario | metric | Winch | Cranelift | ratio |
|---|---|---|---|---|
| first start, idle (30 to 45 s) | phys_footprint | 75.2 [74.9-79.0] | 86.1 [83.1-90.4] | 1.15 |
| | RSS (ps) | 160.7 [58.5-164.8] | 195.0 [101.7-203.6] | 1.21 |
| | startup peak, phys_footprint (`time -l`) | 113.9 [110.2-118.7] | 200.7 [198.3-205.6] | 1.76 |
| | startup peak, max RSS (`time -l`) | 163.2 [157.7-166.6] | 232.2 [229.4-238.1] | 1.42 |
| | time until all `.cwasm` exist | 0.23 s [0.22-0.24] | 1.05 s [1.03-1.09] | 4.5 |
| | user CPU of the whole cold run | 0.74 s [0.74-0.75] | 3.04 s [3.00-3.14] | 4.1 |
| warm start, idle | phys_footprint | 22.0 [21.3-23.5] | 21.8 [19.2-23.0] | 0.99 |
| | RSS (ps) | 58.6 [41.0-60.2] | 49.5 [46.9-50.7] | 0.84 |
| | peak, phys_footprint | 22.2 [21.6-23.8] | 22.1 [19.5-23.3] | 0.99 |
| warm, after queries | phys_footprint | 23.8 [23.2-25.2] | 22.1 [19.3-24.7] | 0.93 |
| | RSS (ps) | 66.5 [51.5-68.0] | 57.3 [54.6-58.4] | 0.86 |
| | peak, phys_footprint | 24.3 [23.7-25.8] | 22.7 [21.4-25.2] | 0.93 |
| | max RSS of the whole run (`time -l`) | 67.1 [58.3-68.6] | 57.8 [55.1-58.9] | 0.86 |

Query round trips over the socket are about 19 ms for every gadget under both compilers
(the cost is the socket and the host search, not guest code).

## Results: after use, views included (in-process test, warm cache, 5 repetitions)

The absolute numbers include the test binary and one engine per gadget, so read the
deltas.

| metric (MB) | Winch | Cranelift |
|---|---|---|
| phys_footprint before use | 27.6 [27.6-28.1] | 28.1 [27.8-30.9] |
| phys_footprint after use | 29.3 [29.3-29.8] | 29.9 [29.7-32.7] |
| phys_footprint growth from use | 1.77 [1.69-1.80] | 1.78 [1.69-1.88] |
| RSS before use | 61.7 [61.6-62.1] | 53.1 [52.9-55.9] |
| RSS growth from use | 3.69 [3.64-3.75] | 3.75 [3.66-3.83] |
| emoji picker `:k`, open to first tree (median of 49 calls) | 4.51 ms [4.42-4.61] | 3.04 ms [3.02-3.06] |
| emoji picker `:k`, first call | 5.16 ms [5.05-5.19] | 3.63 ms [3.55-3.72] |

## Results: compile cache on disk (`.cwasm`, six gadgets)

Sizes are identical in all 5 repetitions.

| gadget | Winch MB | Cranelift MB |
|---|---|---|
| calculator | 8.41 | 4.92 |
| emoji-picker | 3.72 | 2.63 |
| bangs | 1.86 | 1.14 |
| open-url | 6.16 | 3.83 |
| awake | 1.53 | 0.97 |
| dictionary | 4.13 | 2.37 |
| total | 25.80 | 15.86 |

## Compile-heap timeline (cold run, seconds after all `.cwasm` exist)

Median [min-max] over 5 repetitions, MB.

| t | Winch phys_footprint | Winch RSS | Cranelift phys_footprint | Cranelift RSS |
|---|---|---|---|---|
| 10 s | 75.3 [75.2-79.0] | 161.0 [59.1-165.1] | 86.2 [82.9-90.4] | 195.1 [135.8-203.6] |
| 30 s | 75.2 [74.9-79.0] | 160.7 [59.9-164.8] | 86.1 [83.1-90.4] | 195.0 [101.7-203.6] |
| 60 s | 75.2 [65.6-79.0] | 154.7 [58.6-164.8] | 86.1 [83.1-90.4] | 195.0 [101.8-203.6] |
| 90 s | 75.2 [48.0-79.0] | 139.1 [60.3-164.9] | 86.1 [83.1-90.4] | 195.1 [102.5-203.6] |

The warm idle footprint is about 22 MB, so the compile leaves about 53 MB (Winch) or
64 MB (Cranelift) of `phys_footprint` behind that nothing returns on its own.

Per repetition, `phys_footprint` at 10/30/60/90 s: nine of ten runs are flat to 0.1 MB
for the whole 90 s (Winch 79.0 / 76.7 / 75.2 / 74.9 flat; Cranelift 86.1 / 87.2 / 90.4 /
84.5 / 83.1 flat). The exception is Winch rep 4 (75.3 / 75.0 / 65.6 / 48.0), where the
footprint did shrink during the last minute. I have no explanation for that one run.

Per repetition, RSS at 10/30/60/90 s (MB):

| rep | Winch | Cranelift |
|---|---|---|
| 1 | 142 / 109 / 100 / 100 | 136 / 136 / 123 / 123 |
| 2 | 165 / 165 / 165 / 165 | 195 / 195 / 195 / 195 |
| 3 | 162 / 161 / 161 / 161 | 204 / 204 / 204 / 204 |
| 4 | 161 / 161 / 155 / 139 | 195 / 195 / 195 / 195 |
| 5 | 59 / 60 / 59 / 60 | 191 / 102 / 102 / 103 |

RSS falls in five of ten runs (Winch 1, 5 and 4 late, Cranelift 1 and 5) while the
footprint of the same run stays flat. That is the macOS compressor: idle anonymous pages
leave RSS but still count in `phys_footprint`. RSS is therefore not a usable figure on
this machine under memory pressure, which is why the tables lead with the footprint.

## Comparison with Linux

- **Warm steady state is the same story.** Warm idle footprint is 22.0 against 21.8 MB,
  and after queries and views Cranelift is equal or slightly lower (24.3 against 22.7 MB
  peak after queries, equal growth in the view test). Linux showed the same: RSS 61.1
  against 59.4 MB warm, Cranelift ahead after use. The warm-start decision does not depend
  on the OS.
- **Cranelift's cost is the first start, and it is larger on the Mac in peak terms.** Cold
  idle footprint is +11 MB (1.15, Linux +26 MB RSS, 1.13). The startup peak is +87 MB
  (114 against 201 MB `phys_footprint`, ratio 1.76) and max RSS +69 MB (ratio 1.42).
  Linux VmHWM was +37 MB in the app (ratio 1.19) and +33 MB headless (ratio 1.18). The
  footprint falls back after the compile to a value close to Winch's, while the peak is
  higher than on Linux.
- **Compile time.** Winch needs 0.23 s and Cranelift 1.05 s until all `.cwasm` exist (4.5
  times), against 0.52 s and 2.80 s on Linux (5.4 times). Cranelift's compile CPU is 4.1
  times Winch's (3.04 s against 0.74 s), against about 5.6 times on Linux. The M-series
  cores compile about 2.7 times faster than mother's in wall time (1.05 against 2.80 s
  for Cranelift).
- **Disk.** `.cwasm` sizes are 25.8 MB (Winch) and 15.9 MB (Cranelift): Cranelift is 39 %
  smaller, Linux showed 26 %. Winch's files are about the same size on both OSes (25.8
  against 24.4 MB), Cranelift's are 12 % smaller on arm64 (15.9 against 18.0 MB).
- **Speed of a view.** The `:k` view opens in 3.04 ms with Cranelift and 4.51 ms with
  Winch (1.48 times), against 1.27 times on Linux. Absolute times are about half of
  Linux's.
- **Compile heap after the first start.** Neither OS returns it on its own: Linux kept
  141 or 170 MB anonymous after 30 s, macOS keeps the footprint flat for 90 s in nine of
  ten runs. A restart brings both back to the warm value.
- **RSS is not comparable.** `ps` RSS counts shared system libraries and mapped files
  (the warm idle RSS of about 59 MB sits against a 22 MB footprint), and the compressor changes it during a run. Compare the
  footprints, or ratios.

## What was skipped, and caveats

- The real app (window, Dock icon and menu bar item), so there is no GPUI memory and no
  tray, hotkey or app discovery service in the figures.
- Time until "all gadgets enabled" from a log: the headless example has no log. The
  warm value is the time until the control socket exists (17 to 50 ms) and says little
  about gadget startup.
- The per-mapping `.cwasm` resident split of Linux. `vmmap --summary` reports mapped
  files as one row (20.4 MB resident in the saved warm run, which includes the binary and
  system libraries), so the compiled-code share could not be isolated.
- A hardened, signed bundle, which is not reproduced.
- The machine was in use. Other processes ran, the load average was 1.6 to 5.6. The
  footprint ranges are tight (about 1 to 5 MB), the time ranges too (0.22 to 0.24 s and
  1.03 to 1.09 s), so load did not move the figures noticeably. RSS did move with memory
  pressure, as shown above.
