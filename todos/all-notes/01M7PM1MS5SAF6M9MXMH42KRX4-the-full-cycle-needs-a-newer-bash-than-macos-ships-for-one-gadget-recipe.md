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

## Decision

Jakob (asqr 2026-11-18): require a modern bash rather than writing for 3.2 ("von mir aus sogar bash 5"). `just doctor` checks that the `bash` found first on `PATH` is version 5 or newer and names Homebrew's `bash` as the fix; the README's tool list and the Brewfile name it. The recipes keep `#!/usr/bin/env bash` and may use bash 5 features.
