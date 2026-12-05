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

- Doc notes: every package writes a doc note (ARCH section 10 and DOCS section 4, template in `LOG/plans/doc-notes/`) with its delivery; the lead files one todo per settled behaviour on torchsnap-docs branch `gpui-rewrite` (branch from `next`, vault tag added; 12 todos filed at a6f6aac and 1ad9783 from DOCS 4.5, about 25 more follow, plus one umbrella to retake the 30 documentation screenshot pairs from GPUI's in-process rendering). Docs changes for unreleased work go to `next`, never to `main` (torchsnap-docs ADR 0003).
- X5 old ADR backlinks: 13 new ADRs (0073 to 0085, DOCS section 1) plus the ledger's release and bridge ADRs (0086 to 0090) supersede 11 old ADRs (0002, 0003, 0004, 0005, 0013, 0016, 0020, 0022, 0028, 0034, 0070) and amend about 34; the "Superseded by" and "Amended by" lines in the old files are written in one serial pass, one commit per cluster, after every ADR owner is done. ADR text records only what was decided (project rule).
- X7 repository docs and rules: `README.md`, `CLAUDE.md` (workflow, gadgets, Mascots, App icon, Releases and signing sections name Tauri, bun and `src-tauri`), `docs/**`, `docs/control-api.md`, `.gitattributes`, THIRD-PARTY-NOTICES, `CHANGELOG.md` ordering at release (parallel entries merge by `merge=union`).
- X6 todo sweep (lead with Sonnet scan agents, never Haiku alone): about 43 todos delete or convert (32 delete outright, 11 convert into acceptance items, DOCS section 3.1 lists them by ULID, `01M32PK01MG4YHAX15GZENMYAR` goes in the removal commit), 11 gadget-frontend security todos stay and become blocked by the gadget UI design, about 35 are rewritten at the package that owns the area, 5 requirements move into acceptance lists. New todos: the accessibility umbrella and gap todos, the gadget UI design, a Linux build of the GPUI app (kind feature, tag `linux`), conditional ones (calculator result as an entry, welcome preview with real components). Decide whether the vault gets a component `ui` for the GPUI crates (the README list says values are written exactly as listed; the rewrite's UI todos currently use `frontend`) and remove the `gpui-rewrite` tag when the rewrite is done.
- X8 after the release: torchsnap-docs `main` fast-forwarded to `next`, torchsnap-web landing text (the "Optional React frontends" pillar) and docs pages for custom gadget views, check `https://torchsnap.app/updates/latest.json` (README "Making a release").

## Done when

All planned ADRs exist with links both ways; repository docs and `CLAUDE.md` describe the GPUI workspace; the sweep checklist of the `ntropy-todos` skill passes; doc todos exist for every settled behaviour.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Remove Tauri and the React frontend and cut over the repository](01M7G9E6BTZ1X8HEFTE4Q69BGR-remove-tauri-and-the-react-frontend-and-cut-over-the-repository.md)
