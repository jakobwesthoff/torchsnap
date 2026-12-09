# Torchsnap memory: Cranelift against Winch, all bundled gadgets

Measured 2026-12-08 on mother (Fedora, 4 cores, 31 GB RAM, Linux 7.2.11), for Jakob.
Nothing was committed to main or pushed. Worktree
`/home/jakob/Development/github/jakobwesthoff/torchsnap/.claude/worktrees/engine-memory`,
branch `engine-memory` from `fa5a168c2`, two throw-away commits on top
(`624aa1791` compiler switch, `83bb027b5` in-process view test).

## Method

**Build.** One release binary serves both compilers. The throw-away commit makes
`WasmRuntime::with_limits` read `TORCHSNAP_ENGINE`: `cranelift` selects
`Strategy::Cranelift`, anything else keeps `Strategy::Winch` (the code of main).
Cranelift needs the `cranelift` feature of wasmtime, so it is linked into the binary
in both runs. Winch runs therefore carry unused Cranelift code in the file, which
costs no resident pages. A second commit adds `TORCHSNAP_RESOURCE_DIR` to the Linux
`Unsupported` platform (the Linux app has no resource directory otherwise, so it loads
no bundled gadgets) and to the headless example.

**Two harnesses.**

1. `app`: the real release `torchsnap` binary as a test instance
   (`TORCHSNAP_PROFILE_DIR`, `TORCHSNAP_TEST_INSTANCE=1`, fresh profile per run),
   with no `DISPLAY` and no Wayland. It starts, loads and enables every gadget, and
   serves its control socket. It cannot open the launcher window without a display,
   so a `query` over the socket reaches no gadget view. Time to ready comes from its
   own log (`log_file.level` info): the moment the sampler sees `Enabled <id>` for all
   six wasm gadgets.
2. `headless`: the `torchsnap-core` example `headless --serve` (release), the same
   core and gadget host without GPUI. It answers `query` over a control socket by
   running the host search, which reaches search gadgets only (bangs, open-url). Its
   process memory is the app's minus GPUI, windows and the other app services.

3. `in-process view test`: a throw-away ignored test in
   `crates/torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs`
   (`zz_engine_memory_use`, release build). It enables all six gadgets (one engine per
   bridge, unlike the app's single engine), opens views the way the launcher does
   (calculator `calc` on four expressions, emoji picker on `""`, `k`, `smile`, `pizza`,
   `heart`, dictionary `dict hello`) and searches (bangs `!g rust`, open-url). It prints
   `/proc/self/smaps_rollup` before and after and times the emoji picker's `:k` view
   (open until first tree, 50 calls). Per engine, one discarded warm-up run compiles
   the cache, the measured run uses it.

**Scenarios per repetition** (`scripts/run.py`, driven by `scripts/all.sh`):

1. First start on an empty profile (cold compile cache). Wait until every gadget is
   enabled (app) or every cache file exists (headless), wait 30 s, take 4 samples 5 s
   apart. This is "idle after first start". `VmHWM` at that point is the startup peak.
2. Stop, start again on the cache the first start wrote (warm), same wait and samples.
3. Headless only: query bangs, open-url and the other gadgets' search, then wait 10 s and
   sample again. This is the weak "after use" (views are not reached, see the in-process
   test for those).

Each sample reads `VmRSS`, `VmHWM`, `smaps_rollup` (Rss, Pss, Pss_Anon, Pss_File,
Private_Dirty, Swap) and a per-mapping split of `smaps` (compiled-code files, the
binary, anonymous, heap). A run's value is the median of its 4 samples. The tables show
median [min-max] over 5 repetitions per cell. The order of the two compilers alternates
per repetition. A repetition builds and deletes its own profile.
Raw per-run JSON: `raw/`, RSS traces of 50 ms: `raw/*.trace.tsv`, app logs of each
start: `raw/app-*-{cold,warm}.log`, the in-process output: `raw-use/`. Aggregated by
`scripts/aggregate.py` (`aggregate-all5.md` has every table).

**Machine.** Load average 0.1 to 0.9 in reps 1 to 3. In reps 4 and 5 other sessions ran
`rustfmt` and similar jobs next to the runs (load 2 to 5 recorded in `raw-run.log`). It
shows in the time columns (see the ranges), not in memory, whose ranges stay tight.
Swap on mother is 96 % full (7.9 of 8 GB) from other work, but no measured process
had any swap (`Swap` 0 in every sample).

**Gadgets loaded.** Release build: the six bundled wasm gadgets `calculator`,
`emoji-picker`, `bangs`, `open-url`, `awake`, `dictionary` (from `gadgets/bundled.toml`,
staged by `just stage-bundled-gadgets`, found through `TORCHSNAP_RESOURCE_DIR`), plus the
built-in gadgets. The dictionary has no dictionary installed. The debug-only unlisted
gadgets (`hello-world`, `template`, `zerotier`, `link`) are not loaded: the dev root is
compiled out of release builds. The built-in `clipboard-manager` fails to enable
without `DISPLAY` (logged error), so its clipboard watcher is absent in all runs.
The tray, hotkeys and app discovery are `Unsupported` on Linux and log warnings.

## Results: the real app, release, headless windowing

Memory in MB. PSS split is `Pss_Anon` and `Pss_File` of `smaps_rollup`.

| scenario | metric | Winch | Cranelift | Cranelift / Winch |
|---|---|---|---|---|
| first start, idle after 30 s | RSS | 198.2 [194.3-200.7] | 224.4 [211.5-238.6] | 1.13 |
| | PSS | 195.3 [191.5-197.8] | 221.6 [208.8-235.8] | 1.13 |
| | Pss_Anon / Pss_File | 141.3 / 44.5 | 170.1 / 43.5 | 1.20 / 0.98 |
| | Private_Dirty | 150.8 [146.6-152.9] | 178.3 [165.6-192.0] | 1.18 |
| | peak (VmHWM) | 201.6 [201.2-208.2] | 239.1 [217.3-244.5] | 1.19 |
| | time until all gadgets enabled | 0.52 s [0.48-0.96] | 2.80 s [2.62-5.04] | 5.4 |
| warm start, idle after 30 s | RSS | 61.1 [59.8-62.5] | 59.4 [59.2-63.3] | 0.97 |
| | PSS | 58.4 [57.2-59.8] | 56.8 [56.6-60.6] | 0.97 |
| | Pss_Anon / Pss_File | 12.0 / 36.2 | 12.3 / 36.2 | 1.03 / 1.00 |
| | Private_Dirty | 21.7 [21.6-23.6] | 20.7 [20.4-24.2] | 0.96 |
| | peak (VmHWM) | 61.1 [59.8-62.5] | 59.4 [59.2-63.3] | 0.97 |
| | time until all gadgets enabled | 0.052 s [0.042-0.121] | 0.043 s [0.041-0.105] | 0.8 |
| mapped compiled code, warm | Rss of the `.cwasm` mappings | 9.5 [9.3-9.6] | 8.3 [8.2-8.4] | 0.87 |

## Results: headless core example (no GPUI), same builds

| scenario | metric | Winch | Cranelift | Cranelift / Winch |
|---|---|---|---|---|
| first start, idle | RSS | 180.1 [171.1-184.0] | 212.5 [195.4-218.4] | 1.18 |
| | PSS (anon / file) | 177.3 (140.2 / 27.3) | 209.7 (175.0 / 26.6) | 1.18 |
| | peak | 185.2 [177.3-187.2] | 218.5 [203.0-227.4] | 1.18 |
| warm start, idle | RSS | 38.8 [38.6-40.9] | 37.8 [37.3-37.9] | 0.97 |
| | PSS (anon / file) | 36.4 (7.7 / 19.1) | 35.3 (7.7 / 19.3) | 0.97 |
| after search queries | RSS | 50.9 [50.7-52.8] | 47.8 [47.7-48.2] | 0.94 |
| | PSS (anon / file) | 48.2 (11.3 / 23.3) | 45.1 (11.2 / 23.4) | 0.94 |
| | `.cwasm` mappings Rss | 13.6 | 10.7 | 0.79 |

## Results: after use, views included (in-process test, warm cache, 5 repetitions)

Absolute numbers include the test binary (about 50 MB before use) and one engine per
gadget, so read the deltas.

| metric (MB) | Winch | Cranelift |
|---|---|---|
| RSS before use | 53.5 [49.6-53.6] | 51.2 [50.7-51.6] |
| RSS after use | 60.6 [57.8-61.1] | 56.7 [56.1-57.0] |
| RSS growth from use | 7.4 [6.9-8.2] | 5.4 [5.1-5.6] |
| PSS growth (anon / file) | 7.2 (1.8 / 5.3) | 5.3 (1.8 / 3.4) |
| emoji picker `:k` view, open to first tree | 8.5 ms [8.3-8.6], first call 9.2 | 6.7 ms [6.5-6.8], first call 7.5 |

The `:k` timing includes the session open and the tree handover, not just guest code.
Cranelift is 1.27 times faster here, not the 2.1 to 2.4 times of the Mac bench of the
search itself.

## Results: disk, compile cache (`.cwasm`, total of six gadgets)

| gadget | Winch MB | Cranelift MB | Winch compile ms (cold, app log) | Cranelift compile ms |
|---|---|---|---|---|
| calculator | 7.97 | 5.65 | 468 | 2750 |
| emoji-picker | 3.55 | 2.90 | 214 | 1320 |
| bangs | 1.74 | 1.25 | 196 | 836 |
| open-url | 5.87 | 4.38 | 286 | 2090 |
| awake | 1.40 | 1.04 | 196 | 563 |
| dictionary | 3.89 | 2.74 | 291 | 1620 |
| total | 24.4 | 17.95 | about 1.65 s | about 9.2 s |

The sizes are identical in every repetition. The gadgets compile in parallel, so the
wall time to all-enabled is 0.52 s against 2.80 s.

## Stability

Warm idle numbers are tight: RSS spreads under 3 MB over five runs and the two
compilers' ranges overlap (Winch 59.8 to 62.5, Cranelift 59.2 to 63.3), so the 1.7 MB
median difference is within noise. The cold-start rows spread more (Winch 194 to 201,
Cranelift 212 to 239), the Cranelift ones mostly through where glibc leaves the compile
garbage, but the gap of about 26 MB between medians holds in all five pairs. Times
move with machine load (Cranelift first start 2.6 s unloaded, 5.0 s in rep 5 with other
builds running). Deltas of the in-process test are stable to about 1 MB.

## What this answers, and does not

- With the file-backed cache and a warm start, compiled code costs the same resident memory
  under both compilers: warm idle RSS is 61 MB (Winch) and 59 MB (Cranelift) in the app.
  Cranelift's `.cwasm` files are about 26 % smaller (17.95 against 24.4 MB), and after use
  fewer of its pages are touched (10.7 against 13.6 MB mapped resident), so Cranelift
  is slightly ahead after use, not behind.
- The costs of Cranelift are in compile: about 5.6 times the compile CPU time, 2.8 s
  instead of 0.5 s to the first all-enabled start, and about 26 MB more resident after that first start (198 MB
  against 224 MB at the median), with a peak 37 MB higher (239 against 202 MB). The first-start figures stay high because the
  compile's heap stays resident until the process exits (anonymous memory 141 MB or
  170 MB after 30 s idle); a restart drops to the warm figures. This holds for Winch
  too, so the first start of either compiler is far from the warm idle value.
- The ADR 0017 figure for Cranelift (242 MB) was a process with Cranelift code in anonymous
  heap. With the file-backed cache the steady state (warm start) has no such cost any more.
  The ADR's 52 MB for Winch plus cache compares to 58 to 61 MB here, with GPUI included
  on both sides in the app and a different OS and wasmtime version.
- Not measured: the launcher window's views in the real app (no display on mother), so
  "after use" in the real app is the in-process figure, one engine per gadget. A hardened
  runtime on macOS is not reproduced here. The Mac needs its own run for
  absolute numbers, the Linux ratios should carry over.

## Files

- `scripts/run.py`, `scripts/all.sh`, `scripts/aggregate.py`, `scripts/ctl.py`
  (a small control client, mother has no socat), `scripts/use.sh`.
- `raw/` (80 files), `raw-use/`, `raw-run.log`, `raw-use.log`, `aggregate-all5.md`.
- Build logs: `/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux/logs/*-em-*.log`.
