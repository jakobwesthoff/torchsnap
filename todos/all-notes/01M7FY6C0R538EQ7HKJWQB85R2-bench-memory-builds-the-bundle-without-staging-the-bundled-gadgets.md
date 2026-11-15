---
title: "bench-memory builds the bundle without staging the bundled gadgets"
kind: bug
component: project
origin: implementation
tags: [tooling, memory]
---
# bench-memory builds the bundle without staging the bundled gadgets

Found on 2026-11-15 while taking a memory baseline of 0.16.0 for the
GPUI launcher experiment. `tools/bench-memory` builds the app with
`bun run tauri build -b app`, but never runs `just stage-bundled-gadgets`
first, so the bundle it measures can carry stale gadget archives.

## Problem

Read in the script: step 1 of `tools/bench-memory` runs only
`bun run tauri build -b app`. The bundled gadgets that end up in
`Contents/Resources/gadgets/` come from the staging step, which the
script skips. On 2026-11-15 staging happened to change nothing (all five
archives unchanged), so that baseline was not affected.

## Impact

A benchmark after a gadget change measures the previous gadget build
without any warning.

## Suggested fix

Run `just stage-bundled-gadgets` before the build, or build through the
project's own recipe. The experiment branch `gpui-launcher` adds an
opt-in `--stage-gadgets` flag to `tools/bench-memory` (commit ae5c8807);
making it the default would close this.
