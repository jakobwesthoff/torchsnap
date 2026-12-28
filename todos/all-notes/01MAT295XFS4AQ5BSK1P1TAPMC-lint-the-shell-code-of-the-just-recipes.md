---
title: "Lint the shell code of the just recipes"
kind: chore
component: project
status: needs-discussion
impact: low
origin: review
tags: [cleanup, tooling]
---
# Lint the shell code of the just recipes

`just lint` runs shellcheck over every shell script through `tools/lint-shell`, but not over the shell code inside `Justfile` and `just/*.just`: the recipes are not files (the header of `lint-shell` says so). Much of the build and release logic is bash in those recipes, `just/release.just` above all. The just files shall be linted too. How to do that cleanly needs a detailed analysis first.

## To analyse

- How to get the shell code of a recipe to shellcheck with findings that still point at the line in the just file.
- What to do with `{{ }}` interpolation, which is not shell.
- Recipes with a shebang line run as one script; the lines of other recipes run each in a shell of their own. Some recipes are not shell at all.
- How much the existing recipes would report.

The release recipes themselves stay where they are: moving their checks into tools was decided against on 2026-12-27.
