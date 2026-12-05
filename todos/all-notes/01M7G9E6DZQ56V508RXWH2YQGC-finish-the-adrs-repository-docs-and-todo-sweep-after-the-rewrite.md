---
title: "Finish the ADRs, repository docs and todo sweep after the rewrite"
kind: docs
component: project
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Finish the ADRs, repository docs and todo sweep after the rewrite

Documentation is part of the rewrite, not an afterthought. Jakob's essential rule (2026-11-15, 19:25): as soon as a decision is made, the lead and every agent documents the change or new system at least roughly so torchsnap-docs can be adapted later, with doc todos on a torchsnap-docs branch, one per thing whose final look, function and behaviour is settled, saying what the docs must change. Public wording stays unchanged until then. This step finishes what the feature steps leave and sweeps the todo vault. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; DOCS (`rewrite-plan-docs.md`) is the specification; PKG, ARCH, REL are the other plan files named in the plan todo.

## Scope

- Doc notes: every package writes a doc note with its delivery (`LOG/plans/doc-notes/`, processed list in `PROCESSED.md`); the lead files one todo per settled behaviour on torchsnap-docs branch `gpui-rewrite` (branch from `next`; more follow as notes become final, plus one umbrella to retake the 30 documentation screenshot pairs from GPUI's in-process rendering). Docs changes for unreleased work go to `next`, never to `main` (torchsnap-docs ADR 0003).
- X5 old ADR backlinks: the new ADRs (0073 to 0091) supersede 11 old ADRs (0002, 0003, 0004, 0005, 0013, 0016, 0020, 0022, 0028, 0034, 0070) and amend about 34. The "Superseded by" and "Amended by" lines in the old files are written in one serial pass, one commit per cluster, after every ADR owner is done; 0078 and 0081 are still to be linked. ADR text records only what was decided (project rule).
- X7 repository docs and rules: `README.md`, `CLAUDE.md` (workflow, gadgets, Mascots, App icon, Releases and signing sections name Tauri, bun and `src-tauri`), `docs/**` including `docs/api/gadget-development.md`, `docs/api/logging-system.md` (both still show React views), `docs/Gadget-Architecture/` (`04-frontend-reception.md` is wholly React, `06-settings-reactivity.md` names `src/settings` code), `docs/Howto-build-on-fedora-43.md` (the Tauri build; replaced by the Linux build todo), `docs/strategy/Selfcontained-Gadget-System.md` and `docs/research/webview-garbage-collection.md` (historical notes), `.gitattributes`, THIRD-PARTY-NOTICES, `CHANGELOG.md` ordering at release.
- R12 release docs: tracked by the packaging todo.
- X8 after the release: torchsnap-docs `main` fast-forwarded to `next`, torchsnap-web landing text (the "Optional React frontends" pillar) and docs pages for custom gadget views, check `https://torchsnap.app/updates/latest.json` (README "Making a release").
- The vault sweep (X6) is done: the React and Tauri todos are deleted or converted, the gadget frontend threat todos are blocked on the gadget UI design, the accessibility umbrella with its gap todos, the Linux build and the Homebrew cask todos are filed, and the vault has the component `ui`. About 113 older todos still mention `src-tauri` paths in their text; a mechanical path pass is optional.

## Done when

All planned ADRs exist with links both ways; repository docs and `CLAUDE.md` describe the GPUI workspace; the sweep checklist of the `ntropy-todos` skill passes; doc todos exist for every settled behaviour.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Remove Tauri and the React frontend and cut over the repository](01M7G9E6BTZ1X8HEFTE4Q69BGR-cut-over-the-repository-to-the-new-recipes-and-move-the-mascot-assets.md)
