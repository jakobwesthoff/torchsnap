# Mac, real WASM (measured)

Release bundle, unlocked screen, one test instance per build, 10 reps after
2 warm-up, typed and isolated. Same app binary in both bundles (cmp equal);
only `emoji-picker.torchsnap` differs: 366,334 bytes with the index,
419,149 bytes with the fuzzy search (`old-search` made the default feature
in a throw-away edit of the Mac worktree, not committed). Raw:
`ts-idx-raw-new.json`, `ts-idx-raw-old.json`; tables: `tables-new.md`,
`tables-old.md`. `measure2.py` is measure.py without the bursts and with
`:e :smile :heart` in the isolated pass; `analyze.py` has the three extra
steps. Frames came naturally this time.

Linear memory (64 KiB pages, `memory_size(0)`):

| build | before index build | after index build | after first search |
|---|---|---|---|
| index | 61 | 67 | 67 |
| fuzzy | 62 | 62 | 64 |

Gadget call (log `duration`), ms, median / p90 / max, isolated:

| step | new | old (this run) |
|---|---|---|
| `:` | 16.8 / 17.6 / 20.3 | 13.2 / 18.9 / 19.3 |
| `:k` | 7.3 / 8.5 / 11.8 | 77.0 / 77.6 / 79.1 |
| `:ki` | 3.7 / 4.3 / 4.3 | 82.2 / 82.8 / 83.4 |
| `:kis` | 3.5 / 4.5 / 4.5 | 81.5 / 83.2 / 83.6 |
| `:kiss` | 3.3 / 4.0 / 4.2 | 81.8 / 82.9 / 84.4 |
| `:e` | 14.3 / 15.9 / 16.0 | 59.7 / 61.4 / 61.7 |
| `:smile` | 3.9 / 4.2 / 4.2 | 83.2 / 86.3 / 87.4 |
| `:heart` | 3.8 / 5.1 / 6.0 | 83.6 / 84.4 / 85.5 |

Text change to tree on the main thread, ms, median / p90 / max, isolated
(baseline medians from the earlier run 3 in brackets):

| step | new | old (this run) |
|---|---|---|
| `:` | 24.0 / 25.8 / 28.0 | 20.7 / 27.2 / 27.6 (18) |
| `:k` | 11.3 / 13.1 / 14.6 | 79.8 / 80.7 / 82.1 (81) |
| `:ki` | 5.6 / 6.1 / 6.7 | 85.0 / 85.5 / 86.4 (84) |
| `:kis` | 5.1 / 6.3 / 7.6 | 84.0 / 85.8 / 86.2 (84) |
| `:kiss` | 4.9 / 5.5 / 5.7 | 83.5 / 84.5 / 86.1 (84) |
| `:e` | 20.6 / 22.9 / 22.9 | 63.5 / 64.8 / 65.1 |
| `:smile` | 6.2 / 8.0 / 8.2 | 85.3 / 88.4 / 89.5 |
| `:heart` | 7.0 / 8.5 / 9.4 | 86.3 / 87.3 / 88.4 |

Typed (new): `:k` 11.8, `:ki` 6.4, `:kis` 5.6, `:kiss` 4.8 ms to tree.
Text change to cells laid out (new, isolated): `:k` 17.5, `:kiss` 12.1,
`:e` 28.1 ms; old: 87.6, 92.4, 72.2 ms.

Not measured: memory after later searches (only the first search is
logged), Jakob's profile with frecency history (two top-item reads per
keystroke), paint and display present.
