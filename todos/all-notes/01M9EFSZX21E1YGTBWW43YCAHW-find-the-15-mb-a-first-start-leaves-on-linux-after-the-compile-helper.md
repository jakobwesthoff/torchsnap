---
title: "Find the 15 MB a first start leaves on Linux after the compile helper"
kind: investigation
component: gadget-host
origin: implementation
tags: [memory, linux]
---
# Find the 15 MB a first start leaves on Linux after the compile helper

Since gadgets compile in the compile helper and the app streams the WASM and
the compiled component past its heap (ADR 147, ADR 33), a first start on macOS
ends close to a warm start, but on Linux the app keeps about 15 MB more
than after a warm start. Linux builds ship since 0.18.0-beta.2. The extra memory appears once,
after a first start or the first start after an update, when every gadget
compiles.

## Figures

Measured 2026-12-09 on the release app, six bundled gadgets (calculator,
emoji-picker, bangs, open-url, awake, dictionary), three runs, sampled 30
to 45 s after every gadget is enabled, medians:

| | cold | warm |
| --- | --- | --- |
| resident memory | 76.0 MB | 61.4 MB |
| `Pss_Anon` | 23.2 MB | 11.9 MB |
| anonymous mappings outside `[heap]` | 19.0 MB | 7.8 MB |
| `[heap]` | 1.7 MB | 1.7 MB |

On a Mac (headless example, five runs) the cold idle `phys_footprint` is
24.5 MB against 10.5 MB warm.

## Diagnosis so far

Measured before the payloads were streamed, when the cold idle was 97.5 MB:

- `malloc_trim(0)` once after the last compile: 82 to 92 MB. `[heap]`
  dropped to 1.4 MB, the anonymous mappings outside it stayed at 36 to
  38 MB. glibc's per-thread arenas live in such mappings, so they are the
  suspect; not confirmed.
- `MALLOC_MMAP_THRESHOLD_=131072` in the environment, which fixes the
  threshold above which glibc maps an allocation on its own: 71.3 MB,
  `Pss_Anon` 20.3 MB, anonymous mappings 16.5 MB. Not measured with the
  streamed payloads.

## Options

Options to weigh, not a plan:

- Find which threads allocate during a first start and keep large or many
  allocations off fresh threads. The supervisor starts a stdout reader
  thread per helper, which allocates each 64 KiB piece of the compiled
  component (`read_payload_piece` in `crates/torchsnap-base/src/helper/wire.rs`).
  Downside: more code in the supervisor for a saving that only shows after
  a first start, and the residue may come from elsewhere, such as
  `deserialize_component` on the acquiring thread.
- Fix the mmap threshold at start with `mallopt(M_MMAP_THRESHOLD, ...)`,
  Linux only. Downside: it holds for the app's whole life, so every
  allocation above the threshold becomes a mapping of its own, with a
  system call and fresh page faults each time; it needs an `unsafe` call
  into glibc in the app.

## Done when

The source of the residue is known, and either a change brings the Linux
cold idle within a few MB of warm, or the residue is accepted with the
reason recorded.
