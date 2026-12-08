---
title: "Finish the ADRs, repository docs and todo sweep after the rewrite"
kind: docs
component: project
origin: discussion
tags: [gpui-rewrite, rewrite-review]
---
# Finish the ADRs, repository docs and todo sweep after the rewrite

Documentation is part of the rewrite, not an afterthought. Jakob's essential rule (2026-11-15, 19:25): as soon as a decision is made, the lead and every agent documents the change or new system at least roughly so torchsnap-docs can be adapted later, with doc todos on a torchsnap-docs branch, one per thing whose final look, function and behaviour is settled, saying what the docs must change. Public wording stays unchanged until then. This step finishes what the feature steps leave and sweeps the todo vault. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; DOCS (`rewrite-plan-docs.md`) is the specification; PKG, ARCH, REL are the other plan files named in the plan todo.

## Scope

- Doc notes: every package writes a doc note with its delivery (`LOG/plans/doc-notes/`, processed list in `PROCESSED.md`); the lead files one todo per settled behaviour on torchsnap-docs branch `gpui-rewrite` (branch from `next`; more follow as notes become final). The documentation screenshots come from the docs gallery (`just docs-gallery`, rendered on macOS; torchsnap-docs `042a7ef`). Docs changes for unreleased work go to `next`, never to `main` (torchsnap-docs ADR 0003).
- X5 old ADR backlinks: done and overtaken. `d4ec87ed5` (2026-12-05) consolidated all ADRs into one list, 0001 to 0065 in `docs/adr/`, and rewrote the references to their numbers. New ADRs keep linking both ways as they are written (project rule).
- X7 repository docs and rules: mostly done (checked 2026-11-20). `README.md` and `CLAUDE.md` name Tauri only for the fallback variable `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; `docs/api/logging-system.md` shows no React view; `04-frontend-reception.md` is gone and `06-settings-reactivity.md` names the current modules (`4b7ab935`); `.gitattributes` is gone; `THIRD-PARTY-NOTICES` names no Tauri crate. Left: `docs/strategy/Selfcontained-Gadget-System.md` and `docs/research/webview-garbage-collection.md` stay as historical notes, and `CHANGELOG.md` ordering at release. `docs/api/gadget-development.md` is current since: it describes gadget API 0.12 (the WIT is `torchsnap:gadget@0.12.0`, `gadgets/gadget-sdk/wit/torchsnap-gadget.wit` line 9), checked 2026-12-05; the todo "Update the gadget developer docs after the provisioning refactor" no longer exists.
- R12 release docs: done. README "Releasing" covers `release.env` and its variables, the release order and "The update archive and the feed" with `torchsnap-sign-update`; the doc notes `R5-release-procedure` and `rw-r5b-release-recipes` were read against it and not filed, and `r2-signing-and-notarization` and `r4-update-signing` became torchsnap-docs todos (`LOG/plans/doc-notes/PROCESSED.md`, batches 3 and 5).
- X8 after the release: torchsnap-docs `main` fast-forwarded to `next`, torchsnap-web landing text (the "Optional React frontends" pillar is gone from `torchsnap-web-gpui-rewrite`, checked 2026-12-05, so only a read against the new gadget views is left) and docs pages for custom gadget views, check `https://torchsnap.app/updates/latest.json` (README "Making a release").
- The vault sweep (X6) is done: the React and Tauri todos are deleted or converted, the gadget frontend threat todos are blocked on the gadget UI design, the accessibility umbrella with its gap todos, the Linux build and the Homebrew cask todos are filed, and the vault has the component `ui`. Eight todos still mention `src-tauri` (counted 2026-12-05), some of them only as history; the 2026-12-05 todo sweep brings the paths up to date.

## Done when

All planned ADRs exist with links both ways; repository docs and `CLAUDE.md` describe the GPUI workspace; the sweep checklist of the `ntropy-todos` skill passes; doc todos exist for every settled behaviour.

## Release notes and release order (review 2026-11-17)

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings S3-9 and S3-10, at `629b4af7`).

- `CHANGELOG.md` `[Unreleased]` becomes the release notes users see. `7f0d00ea5` ("Prepare 0.17.0-beta.3", 2026-12-05) moved the whole log into the section `[0.17.0-beta.3] - 2026-12-05` (lines 10 to 1542), so these notes are that section until the 0.17.0 section replaces it: `tools/release-feed` puts the dated section into the feed's `notes`, shown in the update window, and README step 2 says so. When the finding was made, much of it was rewrite progress, not notes for a 0.16 user: a comparison of close speed with an unreleased intermediate state ("seemed slower to close than the Tauri build (median 185 ms ... now 32 ms)"), "again" or "as the Tauri build did" about problems that never shipped, about 30 Added bullets on the developer console, which 0.16 already had, and "GPUI" and `just start` throughout. `bb1ea8ebc` (2026-12-05) consolidated the section against the code as it is, but it is still a work log: it still says "GPUI" (for example lines 243, 268, 286, 831), `just start` (831) and "Tauri updater" (886) (line numbers of 2026-12-05 after the beta.3 move), and has no summary of the breaking changes (gadget views removed, macOS 12.0 per ADR 65, no Intel). Before `release-build 0.17.0`, rewrite the section against 0.16.0: a short lead-in (new engine, macOS 12.0, gadget views removed), what a 0.16 user gains, loses or must do, and the console and accessibility details as a compact list. A weak guard is possible: a tools/tests check that the published section contains no "GPUI", "Tauri build" or `just ` outside a Removed block.
- CLAUDE.md's release order bullet ("Releases and signing") ends at checking `latest.json` and omits README "Making a release" step 9, the Homebrew cask bump in `jakobwesthoff/homebrew-tap` (`gh workflow run autobump.yml -R jakobwesthoff/homebrew-tap`). An agent that follows CLAUDE.md never merges it and `brew install --cask` users stay on the old version. Add "then merge the homebrew-tap cask bump (not for a pre-release)".

## Beta release notes lead-in (beta audit 2026-12-02, decided 2026-12-03)

The beta-gaps audit of 2026-12-02 (blocker B5) found the same problem for a first beta: `CHANGELOG.md` `[Unreleased]` is a long log of rewrite work, and a tester needs a short lead-in above it. Jakob decided in asqr round 173 (2026-12-03) that this is done later, and asked for it to be remembered here instead of in a second todo. The lead-in is written together with the rewrite of the section above and covers:

- The new engine (GPUI instead of the Tauri WebView), macOS 12.0 as the minimum (ADR 65) and Apple silicon only.
- No theme choice: the app follows the operating system's appearance.
- The old gadget views and 0.16 third-party gadgets do not run (the gadget API is `torchsnap:gadget@0.12.0`, 0.16 shipped `0.2.0`).
- Settings carry over, but a downgrade to 0.16 after the new version has saved loses the renamed settings keys (ADR 0003).
- Where the log file (`~/Library/Logs/Torchsnap/torchsnap.log` in release builds) and `crash.log` (in the app data directory) live, and how to report a problem. The reporting channel is open in the todo "Decide how a beta tester reports a problem and what the beta notes say about it".

## Decisions (2026-12-08, asqr round 232)

- The notes of 0.17.0 are a new section `[0.17.0]` written against 0.16.0: the lead-in above, then what a 0.16 user gains, loses or must do, under 32 KiB so the update window does not cut it. The beta sections stay below it in `CHANGELOG.md` as history. Jakob reviews the draft before `release-build`. Jakob approved the draft on 2026-12-08 (asqr rounds 233 and 234); it lies in the rewrite logbook, `/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux/design/release-0.17.0/notes-0.17.0.md`, and goes into `CHANGELOG.md` at the release preparation, with what `[Unreleased]` holds by then. Its memory sentence is "Torchsnap needs about a quarter of the memory 0.16 did" by Jakob's choice; the measurements behind it (2026-11-15 and 2026-12-05) show that factor in the background after use, 60 to 70 % with the launcher open and about the same right after a cold start.
- How to report a problem goes into these notes only: the GitHub issues page, the log file and `crash.log`.
- torchsnap-docs: Jakob wants it in a clean state before the release if possible, otherwise after it. Not decided yet; remind him before the release.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
