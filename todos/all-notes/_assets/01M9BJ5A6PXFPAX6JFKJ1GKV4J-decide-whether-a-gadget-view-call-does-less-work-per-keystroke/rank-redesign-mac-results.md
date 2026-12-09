# Mac, real WASM, ui::Matcher (measured)

Release bundle from `just bundle` at main `8ff70cb80` (Prepare 0.17.0-beta.5),
unlocked screen, one test instance on a /tmp profile with `log_file.level`
debug. 10 reps after 2 warm-up, typed (`:` to `:kiss` one key after the
other) and isolated (query cleared and a 400 ms pause before each step, so
each step opens a fresh view session). `8ff70cb80` differs from `4945d8908`
only in CHANGELOG.md, Cargo.lock and the app's Cargo.toml version (git diff
--stat), so the gadget and the launcher code are those of `4945d8908`.

## Deviation from the plan

`just fullcycle` ends in `bundle-smoke`, an unsigned debug build in
`target/bundle-smoke/`, not the release bundle. A debug build is not a
usable latency measurement, and the release bundle needs `just bundle`.
To stay within two builds, the measurement ran on the `just bundle` result at
`8ff70cb80` instead of a bundle at `4945d8908`. Build 1 was the fullcycle
(debug), build 2 the release bundle.

## Method

`tools/bench-view` (control method `view.trace`) times typed keystrokes only.
It has no isolated mode and no gadget call duration, so `bench-iso.py` (this
directory) imports its `type_key` and `intervals` functions and adds both:

- text change to tree: `text_to_send + send_to_reply + reply_to_tree` of
  bench-view, that is `text_changed` to the arrival of the tree on the main
  thread, all stamps on the app's monotonic clock.
- gadget call: the `duration` of the `gadget.ui.open` (step `:` and every
  isolated step) or `gadget.ui.update` with `events="query ..."` (typed
  steps) debug log line of that session. `analyze-rank.py` pairs them by
  session number.
- text change to cells laid out: `to_cells_frame` of bench-view (tree with
  cells, `prepainted` of the frame after it). Frames came naturally.

Memory pages: not measured. The app logs no linear memory size and the
control channel has no method for it.

## Incident

Jakob dismissed the test instance's launcher by accident during the first
complete run (started about 19:04). The instance stayed up with the launcher
hidden (`status`: visible false, `snapshot`: content_visible false). The
whole run was discarded: I stopped my own script and instance (SIGTERM, the
installed app was not touched), removed its profile and socket directory, and
measured again from scratch with a new instance. The tables below come from
that second run only. It has no failed step (every key reached its cells), no
dropped trace steps, and the max values stay close to the medians.

## Gadget call (log `duration`), ms, median / p90 / max, isolated

| step | Matcher (this run) | new (word index) | old (main before) |
|---|---|---|---|
| `:` | 9.1 / 9.3 / 9.8 | 16.8 / 17.6 / 20.3 | 13.2 / 18.9 / 19.3 |
| `:k` | 14.7 / 16.5 / 16.5 | 7.3 / 8.5 / 11.8 | 77.0 / 77.6 / 79.1 |
| `:ki` | 14.8 / 17.5 / 17.7 | 3.7 / 4.3 / 4.3 | 82.2 / 82.8 / 83.4 |
| `:kis` | 15.6 / 16.2 / 17.5 | 3.5 / 4.5 / 4.5 | 81.5 / 83.2 / 83.6 |
| `:kiss` | 13.0 / 13.5 / 13.8 | 3.3 / 4.0 / 4.2 | 81.8 / 82.9 / 84.4 |
| `:e` | 11.5 / 12.6 / 12.7 | 14.3 / 15.9 / 16.0 | 59.7 / 61.4 / 61.7 |
| `:smile` | 13.9 / 15.6 / 16.3 | 3.9 / 4.2 / 4.2 | 83.2 / 86.3 / 87.4 |
| `:heart` | 16.9 / 17.5 / 18.2 | 3.8 / 5.1 / 6.0 | 83.6 / 84.4 / 85.5 |

## Text change to tree on the main thread, ms, median / p90 / max, isolated

| step | Matcher (this run) | new (word index) | old (main before) |
|---|---|---|---|
| `:` | 16.1 / 17.3 / 17.5 | 24.0 / 25.8 / 28.0 | 20.7 / 27.2 / 27.6 |
| `:k` | 21.0 / 23.6 / 24.0 | 11.3 / 13.1 / 14.6 | 79.8 / 80.7 / 82.1 |
| `:ki` | 20.7 / 23.4 / 24.4 | 5.6 / 6.1 / 6.7 | 85.0 / 85.5 / 86.4 |
| `:kis` | 20.9 / 22.0 / 23.2 | 5.1 / 6.3 / 7.6 | 84.0 / 85.8 / 86.2 |
| `:kiss` | 17.0 / 17.3 / 17.4 | 4.9 / 5.5 / 5.7 | 83.5 / 84.5 / 86.1 |
| `:e` | 18.3 / 19.8 / 20.9 | 20.6 / 22.9 / 22.9 | 63.5 / 64.8 / 65.1 |
| `:smile` | 18.7 / 19.9 / 20.9 | 6.2 / 8.0 / 8.2 | 85.3 / 88.4 / 89.5 |
| `:heart` | 22.6 / 23.5 / 24.5 | 7.0 / 8.5 / 9.4 | 86.3 / 87.3 / 88.4 |

## Typed (Matcher, this run), ms, median / p90 / max

| step | gadget call | text change to tree | text change to cells laid out |
|---|---|---|---|
| `:` | 7.2 / 9.3 / 10.2 | 13.9 / 16.6 / 18.8 | 21.0 / 25.6 / 28.7 |
| `:k` | 14.3 / 15.0 / 17.6 | 20.9 / 22.5 / 23.7 | 33.8 / 38.6 / 41.6 |
| `:ki` | 14.1 / 15.6 / 20.4 | 21.0 / 22.5 / 24.2 | 32.3 / 39.7 / 39.8 |
| `:kis` | 13.4 / 14.8 / 15.4 | 19.9 / 20.7 / 21.3 | 28.3 / 35.2 / 35.3 |
| `:kiss` | 11.9 / 13.2 / 13.5 | 16.4 / 17.8 / 18.6 | 23.4 / 30.2 / 32.2 |

## Text change to cells laid out, isolated (Matcher), median / p90 / max

`:` 24.0 / 30.4 / 31.0, `:k` 27.6 / 33.3 / 34.4, `:kiss` 26.2 / 30.6 / 30.8,
`:e` 28.6 / 30.9 / 31.8, `:smile` 26.9 / 31.0 / 32.6, `:heart` 33.5 / 36.9 /
37.5 ms. Earlier runs: word index `:k` 17.5, `:kiss` 12.1, `:e` 28.1; old
87.6, 92.4, 72.2.

## Reading

- The Matcher is far below the old fuzzy search (about 80 ms) and about 10 ms
  above the word index for the keys after `:k`: a gadget call of 12 to 17 ms
  against 3 to 4 ms, a tree after 17 to 23 ms against 5 to 7 ms.
- The Matcher's call time does not fall after the first letter, as the word
  index's does: `:k` to `:heart` all take 11 to 17 ms. It scans the whole
  catalogue per key instead of narrowing by a word.
- `:` is faster than with the word index (9.1 against 16.8 ms), which pays its
  index build in that call.
- Not measured: Jakob's profile with frecency history, paint and display
  present, linear memory.

## Files

- `ts-rank-raw.json`: raw records of the second run (per key the trace steps
  and intervals), plus the instance's debug log and `info`.
- `bench-iso.py`: the script that ran on the Mac (needs the checkout's
  `tools/`).
- `analyze-rank.py`: turns the raw file into the rows above.
