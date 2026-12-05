---
title: "Delete the dead Tauri-era tools/verify-bundle-plist"
kind: chore
component: project
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, tooling]
---
# Delete the dead Tauri-era tools/verify-bundle-plist

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S3-1, at `542da996`). `tools/verify-bundle-plist` is dead and describes the Tauri bundle; `tools/verify-bundle` replaced it.

## Scope

No recipe, test, CI step or doc runs it; only its own header, a comment at `tools/verify-bundle` (around line 12) and ADR 0052 (around line 47) mention it. Its header (around lines 13-16) says the registration lives in `src-tauri/Info.plist`, `bundle.fileAssociations` and `tauri.conf.json`, and that `just fullcycle` never builds a bundle (false since bundle-smoke). ADR 0052 says it runs via `just verify-bundle`, a recipe that does not exist (it is `bundle-verify`). `verify-bundle`'s `check_plist` makes all its checks; it has no tests.

## Done when

The script is deleted, the comment in `tools/verify-bundle` and ADR 0052's sentence name `tools/verify-bundle` and `just bundle-verify`. Optional guard: a tools/tests check that every file in `tools/` is referenced by a recipe, CI, a test or a doc, with an allowlist for manual tools.
