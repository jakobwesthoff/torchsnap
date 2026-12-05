---
title: "Benchmark tools change the real profile and kill a running Torchsnap"
kind: bug
component: project
origin: review
tags: [gpui-rewrite, rewrite-review, tooling]
---
# Benchmark tools change the real profile and kill a running Torchsnap

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings S3-8 and S3-12, at `542da996`). `tools/bench-memory` and `tools/bench-speed` work on the maintainer's real profile: they switch the control channel on in the real `settings.json` and kill the running Torchsnap. `tools/bench-memory-windows`, the newer tool, uses a throw-away profile.

## Problem

- `tools/bench-memory`: lines around 43-45 set `SETTINGS_DIR` to `$HOME/Library/Application Support/app.torchsnap`, `SETTINGS_FILE`, and `SOCK` to the real control socket; around 222-233 it creates that directory and sets `controlChannel.enabled` to true with jq (via `settings.json.tmp` and `mv`); around 240-243 it runs `pkill -x torchsnap` on any running instance without asking.
- `tools/bench-speed`: around 49-51 the same paths; `ensure_control_enabled()` (around 271-283) rewrites the real `settings.json`; `launch()` adopts an existing instance found by `pgrep -x`, and `stop()` (around 319-325, called around 382) sends it SIGTERM at the end.
- `docs/control-api.md` (around 482-483) documents `TORCHSNAP_PROFILE_DIR` and `TORCHSNAP_TEST_INSTANCE` for exactly this case.

Read in the code (2026-11-17).

## Impact

Running a benchmark while using Torchsnap kills the session; the real settings keep the control socket switched on, a local attack surface the user never chose; a failed jq or mv can damage the real settings file; bench-speed measures against the user's real gadgets and settings, which is not reproducible.

## Suggested fix

Both tools start a fresh instance on a temporary profile (`TORCHSNAP_PROFILE_DIR` plus `TORCHSNAP_TEST_INSTANCE`), take the socket path from the profile (the socket moves to the per-profile directory), never write the real `settings.json`, and never signal an instance they did not start (refuse to run when one with that process name runs).

## Test

PATH-shimmed tools/tests cases (a `test_bench_speed.py` exists) with `HOME` set to a temporary directory: no file is written below `$HOME/Library`, and no kill is issued for a pre-existing pid.
