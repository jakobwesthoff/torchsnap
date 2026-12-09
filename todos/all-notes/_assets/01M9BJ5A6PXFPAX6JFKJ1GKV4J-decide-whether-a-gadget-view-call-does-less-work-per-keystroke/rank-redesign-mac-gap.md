# Why the emoji search costs more on the Mac

Question: the emoji picker's `ui::Matcher` search at main `8ff70cb80` takes
13 to 17 ms per gadget call on the Mac (mac-results.md), while the same
search costs 2 to 4 ms in the WASM bench on mother. Where do the other
10 ms go?

Raw data next to this file in `mac-gap-data/`.

## Step 1: the bench on the Mac

### Method

The bench of `bench-matcher/` (guest sources unchanged apart from the
paths) built on the Mac (imperius, M4 Pro class, 10 performance and
4 efficiency cores) for `aarch64-apple-darwin` and `wasm32-wasip2`, with
the toolchain 1.100.0 of `rust-toolchain.toml`. The matcher guest builds
against `gadgets/gadget-ui` and `gadgets/ui-kit` exported from `8ff70cb80`
(git archive), not against the matcher worktree, which no longer exists.
To compare like with like, mother ran the same guest built against the same
export again: its numbers equal the earlier `bench-matcher/results/` to
within 0.05 ms, so the merged `ui::Matcher` is the one benched before.

The runner is `emoji-latency/before-gpui-bench/runner` (wasmtime 51.0.0,
the app's engine settings: Winch, wide arithmetic, epoch interruption with
a 50 ms ticker). `cargo tree` shows the same wasmtime features for the app
(`torchsnap-app`) and the runner, apart from `cranelift` and
`wasmtime-unwinder` that only the runner has for the Cranelift setting.

Best and median of 15 runs after 3 warm-ups, per setting: native, WASM
`winch epoch` (the app's), `cranelift epoch`, `winch plain`. The Mac had a
load average of 2 to 14 during the runs of this note (Jakob's session,
`makemkvcon`, WindowServer); mother was idle.

New in the bench, `src/picker_view.rs`: the picker's whole view call
without the host. `view-call` runs `find` (frecency left out), builds the
tree that `PickerView::view` builds (code copied from
`gadgets/emoji-picker/src/lib.rs`) and runs the SDK's
`excerpt::render` on it with an opening's asks, which builds the cells of
the first excerpt (333 cells, the 1,000-node budget) and encodes the tree
to JSON (174 KB for `:k`), then the SDK's fingerprint of the JSON.
`view-tree` is the tree part alone for matches found before. The blank
query is the `:` step, which browses.

### Results

`matcher+cells` (search plus the shortcodes of 333 cells plus the
caption highlights, as before), best ms, mother / Mac:

| query | native | winch epoch | cranelift epoch | winch plain |
|---|---|---|---|---|
| `k` | 0.77 / 0.31 | 2.24 / 1.19 | 1.39 / 0.57 | 2.11 / 1.21 |
| `ki` | 1.06 / 0.45 | 3.00 / 1.66 | 1.98 / 0.80 | 2.85 / 1.74 |
| `kis` | 1.10 / 0.45 | 3.15 / 1.86 | 2.09 / 0.82 | 3.01 / 1.87 |
| `kiss` | 1.04 / 0.41 | 3.01 / 1.71 | 1.98 / 0.79 | 2.89 / 1.68 |
| `e` | 0.48 / 0.15 | 1.19 / 0.55 | 0.79 / 0.26 | 1.13 / 0.57 |
| `smile` | 1.18 / 0.46 | 3.27 / 1.97 | 2.21 / 0.89 | 3.15 / 1.90 |
| `heart` | 1.31 / 0.57 | 3.64 / 2.10 | 2.47 / 0.94 | 3.51 / 2.11 |

`view-call` (the whole guest work of a picker call), best ms, mother / Mac:

| query | native | winch epoch | cranelift epoch | winch plain |
|---|---|---|---|---|
| `(blank)` | 0.72 / 0.36 | 2.24 / 1.24 | 1.33 / 0.55 | 2.13 / 1.24 |
| `k` | 1.47 / 0.65 | 4.43 / 2.48 | 2.69 / 1.09 | 4.17 / 2.44 |
| `ki` | 1.76 / 0.77 | 5.20 / 2.92 | 3.29 / 1.30 | 4.93 / 2.98 |
| `kis` | 1.72 / 0.75 | 5.07 / 2.93 | 3.22 / 1.27 | 4.80 / 2.84 |
| `kiss` | 1.45 / 0.66 | 4.25 / 2.49 | 2.70 / 1.09 | 4.04 / 2.47 |
| `e` | 1.19 / 0.51 | 3.38 / 1.73 | 2.09 / 0.84 | 3.20 / 1.79 |
| `smile` | 1.67 / 0.69 | 4.82 / 2.91 | 3.12 / 1.18 | 4.59 / 2.76 |
| `heart` | 2.03 / 0.89 | 5.89 / 3.41 | 3.79 / 1.44 | 5.61 / 3.31 |

The Mac is not slower. On its performance cores it runs the matcher 1.7 to
2.2 times faster than mother under Winch, and Winch's arm64 code costs about
the same against Cranelift on both machines (Winch / Cranelift: 2.1x on the
Mac, 1.6x on mother). The epoch checks cost nothing measurable on the Mac
and 6 % on mother. The Matcher's part of a call is 0.6 to 2.1 ms on the
Mac, the whole guest work of a call 1.2 to 3.4 ms. The app's call is 9 to 17 ms, so 8 to 13 ms of it are not the
guest code running at the bench's speed.

### The same bench on the efficiency cores

`taskpolicy -c background` clamps a process to the background QoS class,
which macOS runs on the efficiency cores. `-c utility` is the next class
up. `view-call` under main's engine, best / median ms:

| step | unclamped | `-c utility` | `-c background` | background / unclamped |
|---|---|---|---|---|
| `(blank)` | 1.23 / 1.29 | 1.26 / 1.30 | 4.20 / 5.02 | 3.9x |
| `k` | 2.41 / 2.53 | 2.46 / 2.57 | 7.46 / 10.16 | 4.0x |
| `ki` | 2.90 / 3.04 | 3.06 / 3.32 | 8.44 / 11.35 | 3.7x |
| `kis` | 2.80 / 2.89 | 3.13 / 3.34 | 9.38 / 11.51 | 4.0x |
| `kiss` | 2.41 / 2.56 | 2.46 / 2.61 | 6.99 / 8.57 | 3.3x |
| `e` | 1.76 / 1.86 | 1.82 / 1.98 | 6.75 / 7.98 | 4.3x |
| `smile` | 2.72 / 2.88 | 2.88 / 3.21 | 8.74 / 10.28 | 3.6x |
| `heart` | 3.38 / 3.50 | 3.45 / 3.60 | 10.78 / 13.71 | 3.9x |

On the efficiency cores the guest work of a call is 3.3 to 4.3 times
slower and noisy (best and median far apart), and it lands close to the
app's numbers: app median minus the background median is 4.1 ms at `:`,
4.5 at `:k`, 4.4 at `:kiss`, 3.5 at `:e`, 3.2 at `:heart`, a near constant
rest.

The earlier run's own log points the same way (ts-rank-raw.json). The
first session after the start, a warm-up that the tables left out, was as
fast as the bench on the performance cores: open 2.1 ms, `query k` 3.3 ms,
`ki` 3.8, `kis` 3.5, `kiss` 3.0. From the second session on, three
seconds later, the same calls took 7 to 20 ms and stayed there, with
single fast calls in between (session 9 `query k` 7.3 ms, open 21 3.9 ms).

## Step 2: where the app's call goes

### Method

One app build (the only one): a `git worktree` of the Mac checkout at
`8ff70cb80` under `~/scratch/ts-matcher-gap/wt`, `just bundle` with
`TORCHSNAP_RELEASE_TARGET_DIR=/private/tmp/ts-matcher-gap-release`, with
throw-away probes (`scripts/tsgap.patch`, never committed; worktree and
target removed afterwards):

- SDK (`gadgets/gadget-sdk/src/views.rs`, new `probe.rs`): the guest's
  own clock around the model call (`open`/`update` with `find`),
  `view()`, `excerpt::render` (cut, cell building, JSON encoding), images,
  fingerprint and `into_wit`, written at the end of each `ui` export as one
  `TSGAP` log record.
- Emoji picker: `used_emoji` (both frecency imports), `rank` or `browse`,
  the cell source's closure, the caption.
- Host (`runtime/instance.rs`, `ui_open_traced` and `ui_update_traced`):
  fields on the call's operation for `begin_call`, the guest call
  (`call_open`/`call_update`, which includes lifting and lowering), the
  thread's CPU time during that call, `drop(call)`, and the calling
  thread's QoS class. With `TSGAP_QOS` in the environment the calling
  thread lifts itself to user-interactive (`0x21`) before the call.

`scripts/gap-iso.py` (bench-iso.py with fewer keys) ran one test instance
on a /tmp profile at a time, typed `:` to `:kiss` and isolated `:`, `:k`,
`:kiss`, `:e`, `:heart`, 10 reps after 2 warm-ups, first as started, then a
second instance with `TSGAP_QOS=1`. `gap-analyze.py` pairs each call's host
record with its `TSGAP` record.

### Results

Isolated steps, medians in ms. `guest` is the guest's own clock from the
start to the end of the export; `lift/lower` is the guest call's time
minus that; `outside call` is the operation's `duration` minus the guest
call (begin and drop). `render-cells` is the excerpt cut plus the JSON
encoding.

| step | QoS | duration | guest call | its CPU time | guest | frecency | rank/browse | cells | caption | render-cells | hash+wit | lift/lower | outside call |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `:` | default `0x15` | 9.10 | 9.10 | 8.99 | 8.84 | 0.24 | 0.07 | 1.51 | 0.04 | 6.47 | 0.32 | 0.26 | 0.00 |
| `:k` | default | 14.55 | 14.50 | 14.41 | 14.27 | 0.23 | 7.52 | 1.21 | 0.07 | 5.03 | 0.28 | 0.23 | 0.10 |
| `:kiss` | default | 14.75 | 14.70 | 13.94 | 14.46 | 0.24 | 10.56 | 0.67 | 0.07 | 2.69 | 0.16 | 0.19 | 0.10 |
| `:e` | default | 11.50 | 11.45 | 11.39 | 11.18 | 0.23 | 4.35 | 1.31 | 0.07 | 5.05 | 0.28 | 0.23 | 0.00 |
| `:heart` | default | 17.65 | 17.55 | 17.41 | 17.30 | 0.24 | 10.96 | 1.09 | 0.08 | 4.36 | 0.24 | 0.24 | 0.05 |
| `:` | `0x21` | 8.80 | 8.75 | 8.74 | 8.48 | 0.23 | 0.07 | 1.51 | 0.04 | 6.24 | 0.29 | 0.22 | 0.10 |
| `:k` | `0x21` | 14.70 | 14.65 | 14.64 | 14.41 | 0.23 | 7.71 | 1.22 | 0.07 | 4.65 | 0.28 | 0.24 | 0.10 |
| `:kiss` | `0x21` | 12.90 | 12.90 | 12.79 | 12.69 | 0.23 | 8.40 | 0.66 | 0.07 | 2.68 | 0.16 | 0.22 | 0.00 |
| `:e` | `0x21` | 12.15 | 12.10 | 12.01 | 11.87 | 0.24 | 4.17 | 1.57 | 0.08 | 5.36 | 0.29 | 0.23 | 0.10 |
| `:heart` | `0x21` | 17.20 | 17.15 | 17.16 | 16.92 | 0.23 | 10.75 | 1.11 | 0.08 | 4.25 | 0.25 | 0.24 | 0.10 |

The typed steps look the same (`gap-analyze.py app/app-default.json`).
The tree JSON is 96 to 176 KB per call (`json_bytes` in the records).

What this rules out:

- The host around the guest: lifting the answer and lowering the request
  take 0.2 ms, `begin_call` and the drop under 0.1 ms. The frecency
  imports take 0.23 ms on a profile without history.
- Waiting: the thread's CPU time during the guest call equals its wall
  time to within 1 %. Nothing blocks, nothing preempts the thread.
- The thread's QoS class: the gadget calls run at the default class
  `0x15` (the lane drains its queue on a tokio blocking thread,
  `runtime/lane.rs`). Lifting it to user-interactive changes
  nothing.
- App Nap: `ps -M` on the instance during 12 rounds of `:heart`
  (`app/state.json`) shows every thread at priority 31 or 37, none at
  the throttled 4, and the control channel reports the launcher visible
  and focused, while the calls took 14 to 19 ms.

So the time is the guest's own code. Yet the same code ran 2.5 to 3.4 ms
in the bench on the same Mac. The pattern of the log again: in all three
instances the first calls after the start match the bench (open 2.7 and
2.8 ms, `query k` 3.0 and 2.8 ms, `:heart` 4.4 and 3.8 ms), then within
about two seconds every call is 3 to 5 times slower.

### The difference: back to back against after a pause

The bench runs each step 18 times back to back. The app runs one call per
keystroke, with the cores idle in between. `view-call-cold` in the bench
times the same call alone after the thread slept, medians in ms (15 runs
after 3 warm-ups, `mac-cold/`, `mother-cold/`):

| `k` after | Mac WASM | mother WASM | Mac native | mother native |
|---|---|---|---|---|
| back to back (`view-call`) | 2.34 | 4.37 | 0.63 | 1.51 |
| 0 ms idle | 3.22 | 4.44 | 1.68 | 1.51 |
| 5 ms idle | 4.34 | 4.46 | 2.37 | 2.38 |
| 20 ms idle | 9.77 | 13.51 | 4.36 | 4.63 |
| 50 ms idle | 12.99 | 13.42 | 2.56 | 4.64 |
| 100 ms idle | 12.05 | 13.53 | 3.88 | 4.66 |
| 200 ms idle | 11.35 | 13.30 | 3.79 | 4.68 |
| 400 ms idle | 9.99 | 8.25 | 3.33 | 4.76 |
| 700 ms idle | 9.71 | 8.04 | 3.71 | 4.76 |

After 700 ms idle the blank query takes 6.64 ms on the Mac (1.22 back to
back) and 5.95 on mother (2.22); `heart` 15.76 on the Mac (3.22) and 9.74
on mother (5.80).

From 20 ms of idle time on, one call of the picker costs 4 to 5 times its
back-to-back time on the Mac and 2 to 3 times on mother. The Mac's
isolated `:k` in the bench, 10 to 13 ms, is the app's 14.5 ms minus the
parts the bench leaves out (frecency, SDK, lift and lower, about 1 ms) and
the noise of this measurement.

Why one call after a pause is slower, this run does not show. The usual
suspects are the clock of an idle core or cluster ramping up again, caches
lost while the core slept, and on the Mac a thread that wakes on an
efficiency core before the scheduler moves it. The guest's working set is
large for a 2 ms call: 3.7 MB of compiled code, 1,958 entries with their
strings, 135 KB of matcher buffers, 174 KB of JSON written. The first
seconds after the start are fast because the start keeps the cores busy.

## Conclusion

The Mac does not run the matcher slower than mother. Run the same way,
back to back, it runs it 1.7 to 2.2 times faster. The gap came from
comparing two different measurements: mother's numbers are a warm loop,
the Mac's are the app's calls, each one alone after the user's pause.
Taken alone after 20 ms or more of idle time, the same call costs 10 to
13 ms on the Mac and 8 to 13.5 ms on mother. The app on Linux would most
likely show the same 10 to 17 ms per call; that is not measured.

In the app's call, 98 % is the guest's own code: on `:k`, `rank` 7.5 ms,
the tree's cut and JSON encoding 5.0, the cells 1.2, the rest under 1 ms.
On `:`, which does not search, the tree alone takes 8 ms. Because the
cold factor applies to all of it, what helps is less work per call, not
faster host code.

The old fuzzy search (about 70 ms) showed no gap because a 70 ms call
ramps the cores up within itself, so the cold start is a small part of it.

How sure: high that the host, waiting, QoS class and App Nap are not the
cause (measured in the app); high that the Mac's WASM code is not slower
(bench); medium to high that the cold-call effect is what makes the app's
calls 4 to 5 times the bench, since the cold bench reproduces the size and
the app's first warm calls match the warm bench. The mechanism behind the
cold effect (clock, caches, core type) is not pinned down.

## Options

1. Send a smaller excerpt. Building, cutting and encoding up to 333 cells
   (174 KB of JSON) is 3.4 to 8 ms of every cold call, `:` included,
   while the screen shows only the visible rows of ten cells each. A
   first excerpt of about 100 cells (the visible rows plus a margin)
   should cut that part to about a third; not measured. Size: small to medium, an
   SDK or host default for a grid's first excerpt and checks that
   scrolling asks for more in time; no change to the picker.
2. Rank less per key. The search is 4 to 11 ms cold. The word index
   prototype measured 7.3 ms per Mac call at `:k`, 3.3 to 3.9 for the
   longer queries, but 14.3 at `:e` and 16.8 at `:` (mac-results.md); narrowing from the
   previous key's hits when the query only grew (`k` to `ki`) saves the
   full scan after the first letter. Size: medium for the word index
   (exists as a prototype), small to medium for the narrowing inside the
   picker.
3. Compile the gadget with Cranelift. Its code runs this call 2.1 to 2.4
   times faster than Winch on the Mac (1.6x on mother) back to back; the
   cold call should shrink by a similar factor, not measured. ADR 0017 chose Winch for memory (about
   242 against 110 MB RSS with 7 gadgets), so this is a trade-off to
   decide, perhaps only for gadgets that ask for it. Size: small in code,
   a memory measurement and an ADR.

A fourth way, keeping the cores warm (a spin before the call, a busy
ticker), would spend battery to hide the effect and is not worth it.

## Files

- `mac-gap-data/mother/`, `mac-gap-data/mac/`: step 1, both guests, four
  settings each (`main-*` is the guest of main before the matcher).
- `mac-gap-data/mac-qos/`: the matcher guest under `taskpolicy -c utility`
  and `-c background`.
- `mac-gap-data/mac-cold/`, `mac-gap-data/mother-cold/`: the run with the
  `view-call-cold` steps (an earlier Mac run with only the 700 ms pauses
  gave `k` 12.93 and `heart` 13.59 ms, in line with these).
- `mac-gap-data/app/`: the probe build's runs (`app-default.json`,
  `app-qos.json` with records and debug log, `state.json` with `ps -M`);
  `mac-gap-data/gap-analyze.py` turns them into the step 2 table.
- `mac-gap-data/scripts/`: the bench sources as built on the Mac
  (`bench-src/`, with `picker_view.rs` and the cold steps), the build and
  run scripts, the app probe patch `tsgap.patch`.

Everything on the Mac is removed again: `~/scratch/ts-matcher-gap/` with
its worktree (`git worktree remove`), `/private/tmp/ts-matcher-gap-release`.
The Mac checkout is still clean at `8ff70cb80`; no test instance runs.
