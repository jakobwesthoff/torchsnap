---
title: "Finish the ADRs, repository docs and todo sweep after the rewrite"
kind: docs
component: project
status: blocked
origin: discussion
tags: [gpui-rewrite, rewrite-review]
---
# Finish the ADRs, repository docs and todo sweep after the rewrite

Documentation is part of the rewrite, not an afterthought. Jakob's essential rule (2026-11-15, 19:25): as soon as a decision is made, the lead and every agent documents the change or new system at least roughly so torchsnap-docs can be adapted later, with doc todos on a torchsnap-docs branch, one per thing whose final look, function and behaviour is settled, saying what the docs must change. Public wording stays unchanged until then. This step finishes what the feature steps leave and sweeps the todo vault. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; DOCS (`rewrite-plan-docs.md`) is the specification; PKG, ARCH, REL are the other plan files named in the plan todo.

## Scope

- Doc notes: every package writes a doc note with its delivery (`LOG/plans/doc-notes/`, processed list in `PROCESSED.md`); the lead files one todo per settled behaviour on torchsnap-docs branch `gpui-rewrite` (branch from `next`; more follow as notes become final). The documentation screenshots come from the docs gallery (`just docs-gallery`, rendered on macOS; torchsnap-docs `042a7ef`). Docs changes for unreleased work go to `next`, never to `main` (torchsnap-docs ADR 0003).
- X5 old ADR backlinks: done. Every ADR from 0073 on that supersedes or amends an older one has its "Superseded by" or "Amended by" line in the older file (checked 2026-11-20 by a script over `docs/adr/`), 0078 and 0081 included. New ADRs keep linking both ways as they are written (project rule).
- X7 repository docs and rules: mostly done (checked 2026-11-20). `README.md` and `CLAUDE.md` name Tauri only for the fallback variable `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; `docs/api/logging-system.md` shows no React view; `04-frontend-reception.md` is gone and `06-settings-reactivity.md` names the current modules (`4b7ab935`); `.gitattributes` is gone; `THIRD-PARTY-NOTICES` names no Tauri crate. Left: `docs/api/gadget-development.md` still describes gadget API 0.3.0 (the WIT is `torchsnap:gadget@0.11.0`, gadgets/gadget-sdk/wit/torchsnap-gadget.wit line 9, after the gadget API 0.11 rewrite), and its permission sections are the todo "Update the gadget developer docs after the provisioning refactor"; `docs/strategy/Selfcontained-Gadget-System.md` and `docs/research/webview-garbage-collection.md` stay as historical notes; `CHANGELOG.md` ordering at release.
- R12 release docs: done. README "Releasing" covers `release.env` and its variables, the release order and "The update archive and the feed" with `torchsnap-sign-update`; the doc notes `R5-release-procedure` and `rw-r5b-release-recipes` were read against it and not filed, and `r2-signing-and-notarization` and `r4-update-signing` became torchsnap-docs todos (`LOG/plans/doc-notes/PROCESSED.md`, batches 3 and 5).
- X8 after the release: torchsnap-docs `main` fast-forwarded to `next`, torchsnap-web landing text (the "Optional React frontends" pillar) and docs pages for custom gadget views, check `https://torchsnap.app/updates/latest.json` (README "Making a release").
- The vault sweep (X6) is done: the React and Tauri todos are deleted or converted, the gadget frontend threat todos are blocked on the gadget UI design, the accessibility umbrella with its gap todos, the Linux build and the Homebrew cask todos are filed, and the vault has the component `ui`. Five todos still mention `src-tauri` paths in their text (counted 2026-11-20); a mechanical path pass is optional.

## Done when

All planned ADRs exist with links both ways; repository docs and `CLAUDE.md` describe the GPUI workspace; the sweep checklist of the `ntropy-todos` skill passes; doc todos exist for every settled behaviour.

## Release notes and release order (review 2026-11-17)

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings S3-9 and S3-10, at `629b4af7`).

- `CHANGELOG.md` `[Unreleased]` (about lines 8-396) becomes the release notes users see: `tools/release-feed` puts the dated section into the feed's `notes`, shown in the update window, and README step 2 says so. Much of it is rewrite progress, not notes for a 0.16 user: line 292 compares close speed with an unreleased intermediate state ("seemed slower to close than the Tauri build (median 185 ms … now 32 ms)"); lines 303, 310, 317, 332, 337 say "again" or "as the Tauri build did" about problems that never shipped; about 30 Added bullets describe the developer console, which 0.16 already had; "GPUI" and `just start` appear throughout (for example line 258). The breaking changes (gadget views removed, macOS 11.0, no Intel) are mixed in without a summary. Before `release-build 0.17.0`, rewrite the section against 0.16.0: a short lead-in (new engine, macOS 11.0, gadget views removed), what a 0.16 user gains, loses or must do, and the console and accessibility details as a compact list. A weak guard is possible: a tools/tests check that the published section contains no "GPUI", "Tauri build" or `just ` outside a Removed block.
- CLAUDE.md's release order bullet ("Releases and signing") ends at checking `latest.json` and omits README "Making a release" step 9, the Homebrew cask bump in `jakobwesthoff/homebrew-tap` (`gh workflow run autobump.yml -R jakobwesthoff/homebrew-tap`). An agent that follows CLAUDE.md never merges it and `brew install --cask` users stay on the old version. Add "then merge the homebrew-tap cask bump (not for a pre-release)".

## Beta release notes lead-in (beta audit 2026-12-02, decided 2026-12-03)

The beta-gaps audit of 2026-12-02 (blocker B5) found the same problem for a first beta: `CHANGELOG.md` `[Unreleased]` is a long log of rewrite work, and a tester needs a short lead-in above it. Jakob decided in asqr round 173 (2026-12-03) that this is done later, and asked for it to be remembered here instead of in a second todo. The lead-in is written together with the rewrite of the section above and covers:

- The new engine (GPUI instead of the Tauri WebView), macOS 12.0 as the minimum (ADR 65) and Apple silicon only.
- No theme choice: the app follows the operating system's appearance.
- The old gadget views and 0.16 third-party gadgets do not run (the gadget API is `torchsnap:gadget@0.12.0`, 0.16 shipped `0.2.0`).
- Settings carry over, but a downgrade to 0.16 after the new version has saved loses the renamed settings keys (ADR 0112).
- Where the log file (`~/Library/Logs/Torchsnap/torchsnap.log` in release builds) and `crash.log` (in the app data directory) live, and how to report a problem. The reporting channel is open in the todo "Decide how a beta tester reports a problem and what the beta notes say about it".

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Check the repository cutover on a fresh clone, a signed DMG and CI](01M7G9E6BTZ1X8HEFTE4Q69BGR-check-the-repository-cutover-on-a-fresh-clone-a-signed-dmg-and-ci.md)
