# Emoji picker latency (2026-12-08)

Written by the measuring agent, saved by the lead.

## Short answer

- The cost is the gadget's WASM call. `:` is answered after 11 ms of WASM;
  every later key (`:k` … `:kiss`) costs 78 to 82 ms of WASM, and the tree
  reaches the launcher 81 to 84 ms after the text changed.
- Host work is small: 0.6 ms to hand the query to the session, about 3 ms
  lane overhead, 0.0 ms to cross back to the main thread, about 2 ms to
  build and lay out the frame.
- `:k` is where the delay jumps from 18 ms to 81 ms. It is probably also
  the cold call (see below).
- Paint, GPU present and the wait for the next display frame are not
  measured.

## Numbers

Fresh test profile, no frecency history, release build of main plus the
measuring aid. Run 3: 15 repetitions after 3 warm-up repetitions per step,
Mac mostly idle. Median / p90 / max in ms. "Typed": the five texts one
after another, 250 ms apart. "Isolated": field cleared, wait, one text.

Text change to the tree with the grid's cells on the main thread:

| step | typed | isolated | grid items | cells in tree |
|---|---|---|---|---|
| `:` | 18.2 / 19.1 / 24.5 | 23.4 / 24.5 / 24.7 | 1958 | 333 |
| `:k` | 81.4 / 84.3 / 86.7 | 80.6 / 81.8 / 82.3 | 621 | 333 |
| `:ki` | 84.4 / 87.7 / 89.4 | 83.1 / 86.5 / 87.2 | 464 | 333 |
| `:kis` | 84.4 / 86.4 / 91.8 | 83.0 / 86.1 / 87.3 | 287 | 287 |
| `:kiss` | 83.8 / 85.5 / 85.6 | 81.8 / 84.9 / 89.3 | 182 | 182 |

Where the time goes, typed, medians in ms:

| part | `:` | `:k` | `:ki` | `:kis` | `:kiss` |
|---|---|---|---|---|---|
| launcher to session send | 0.0 | 0.6 | 0.6 | 0.6 | 0.5 |
| gadget call (WASM; `duration` in the debug log) | 11.2 | 77.7 | 80.9 | 81.3 | 81.6 |
| lane overhead (send to reply, minus call) | 6.9 | 3.1 | 2.9 | 2.5 | 1.7 |
| lane reply to tree on main thread | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| frame start to layout done | 0.9 | 2.2 | 1.7 | 1.6 | 1.5 |

- After the tree a second call runs (a `selection` event, 3.6 to 6 ms); it
  returns no new tree.
- Run-to-run spread is larger than the difference between steps: medians
  for `:k` to `:kiss` were 72 to 77 ms in run 1 (with a 10-core ffmpeg load
  on the Mac) and 78 to 84 ms in runs 2 and 3. Read one search call on this
  Mac as 70 to 85 ms.

Fast typing, run 3 (`:` to `:kiss`, keys 40, 80 or 120 ms apart):

| gap | last key to final tree | gadget call of final tree | trees |
|---|---|---|---|
| 120 ms | 49.9 / 50.9 / 51.4 | 48.4 / 49.4 / 49.9 | 5 |
| 80 ms | 44.6 / 46.5 / 46.7 | 43.3 / 44.9 / 45.2 | 5 |
| 40 ms | 57.0 / 66.2 / 70.0 | 41.7 / 43.7 / 43.7 | 5 |

- The first search call after the open (`:k`) took 65 to 80 ms in the
  bursts; calls that follow directly took 41 to 49 ms; in paced runs every
  search call took about 80 ms. No key coalescing happened.

Native comparison (Linux x86, release test, best of 7; `native-probe.log`):
the same `find` takes 18.0 ms for `k`, 19.8 for `ki`, 20.2 for `kis` and
`kiss`, 0.02 ms for the empty query. The catalogue has 1958 entries and
2900 shortcodes; the ranking scans everything, so 621 and 182 matches cost
the same.

## How it was measured

- `measure.py` starts the release bundle's executable as a test instance
  with `log_file.level` = `debug`, shows the launcher, sends `query` over
  the control socket and polls `snapshot` every 30 ms until a step settled;
  `analyze.py` computes the tables.
- The measuring aid adds `view_trace` to `snapshot`: a ring of 512 steps on
  the app's monotonic clock (`text_changed`, `open_sent`, `query_sent`,
  `lane_replied`, `tree`, `render`, `layout`, `drawn`, `ask`), each with the
  tree version and the first grid's item total and cells sent. Socket round
  trips and polling are in no interval.
- Gadget call time: `duration` of the `gadget.ui.open` / `gadget.ui.update`
  records in `torchsnap.log` at debug level, matched to the lane replies by
  order (255/255 and 756/756). It includes the call set-up on the host.
- Each interval starts at the search field's change event, the path a key
  and the control `query` share. The OS keyboard path before it is not
  included.

## Measured and inferred

Measured: text change to tree arrival with its split, item and cell
counts, layout time, fast typing, native ranking time.

Not measured or incomplete:

- Real frames. The Mac screen was locked the whole time, so the occluded
  launcher drew nothing by itself; run 1 has no `layout`/`drawn` events.
  Runs 2 and 3 called `window.screenshot` (build with `window-screenshot`)
  after each step to force one render. Frame start to layout done is
  clean: 0.2 ms empty, 1.5 to 2.3 ms for 333 cells. `drawn` is not a paint
  time and is not used.
- Paint, present and display wait: estimated at most one display frame
  (8 to 17 ms), inferred only.
- Jakob's own profile: with frecency history the gadget reads two top-item
  lists (limit 1958 each) per keystroke, so his calls may be longer by an
  unknown amount.
- Pause sweep (slow after idle): run 4's file was deleted before it was
  copied, run 5 was stopped on request. Cold versus warm numbers come from
  the bursts only.

## Likely cause of the sluggish feeling at `:k`

- The gadget call goes from 11 ms (`:`, no ranking) to about 80 ms at `:k`
  and stays there; all host parts add up to under 10 ms.
- Natively the same ranking takes 18 to 20 ms, so the cost is the ranking
  of 2900 shortcodes plus the name and keyword pass, in WASM about 4 times
  slower. It does not depend on how many emoji match.
- `:k` is the first key that needs ranking.
- Inferred, weaker: `:k` is also the cold call (bursts: first call 65 to
  80 ms, following calls 41 to 49 ms). Why a call is faster after another
  is unknown.

## Options (none decided)

- A prefix or token index of the shortcodes, built once at gadget start;
  rank only candidates.
- The host's native matcher for the ranking.
- Two-stage search: shortcode pass first, then the name and keyword pass.
- Mark the view busy sooner than `BUSY_DELAY`.
- Check the gadget's WASM build profile (opt level, SIMD) first.

## Measuring aid

Branch `worktree-agent-a9ca0dd62c91c19c2` (1b9acd7f2, b3c3f7299,
dc915b99b; all on `private`), not merged. `snapshot.rs` gets `view_trace`
(skipped when empty); `torchsnap-app/src/view_trace.rs` holds the ring;
stamps in `windows/launcher/mod.rs`, `view.rs`, `view_panel.rs`,
`adapters/launcher.rs`.

To keep it: record nothing while the control channel is off; a method of
its own with a "since" parameter rather than a 512-step `snapshot`; tests
(ring, serialization, GPUI order of steps); `docs/control-api.md` and a
CHANGELOG entry; the architecture check for the new module; drop or rename
`drawn` unless a real paint hook is found; scripts to `tools/` with the
licence header. `just fullcycle` not run.

## Mac state

Nothing of the agent's is left on the Mac (profiles, sockets,
`/tmp/ts-emoji-*`, the worktree and its build directory removed). Fetching
from Forgejo on the Mac failed partway ("Permission denied (publickey)",
no ssh agent); the last commit went over as a patch.
