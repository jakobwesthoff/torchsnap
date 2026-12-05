---
title: "The full cycle needs a newer bash than macOS ships for one gadget recipe"
kind: bug
component: project
impact: low
origin: review
tags: [gpui-rewrite, tooling]
---
# The full cycle needs a newer bash than macOS ships for one gadget recipe

Found in the plan review of the doctor coverage work (rw-doctor, 2026-11-18). The recipe `stage-bundled-gadgets` in `just/gadgets.just` (around line 176) runs as `#!/usr/bin/env bash` and uses `mapfile -t ids <<< "$ids_output"`. `mapfile` is a bash 4 builtin; the `/bin/bash` that macOS ships is 3.2.57. `just fullcycle` reaches this recipe, so it passes only where a newer bash (Homebrew) comes first on `PATH`. `just doctor` checks neither that bash is there nor its version. Read in the code, not reproduced on a machine with the stock bash only.

## Impact

A contributor with the stock shell sees `mapfile: command not found` in the middle of `just fullcycle`.

## Suggested fix

Read the ids with a `while IFS= read -r id` loop, which bash 3.2 runs, or have `just doctor` require bash 4 and name it in the README's tool list. The loop needs no new tool.
