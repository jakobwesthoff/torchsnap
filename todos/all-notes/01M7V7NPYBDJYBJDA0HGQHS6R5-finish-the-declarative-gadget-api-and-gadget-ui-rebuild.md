---
title: "Finish the declarative gadget API and gadget UI rebuild"
kind: plan
component: gadget-sdk
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Finish the declarative gadget API and gadget UI rebuild

Coordinates what remains of the rebuild of the gadget API and the introduction of gadget-drawn UI in the launcher, as designed in `plans/gadget-ui2/architecture.md` in the GPUI rewrite logbook (sections 1, 2, 14). Each remaining step is its own todo that points at this one with a *Part of* line.

## Goal

The target picture (architecture sections 1, 2 and 14.3):

- A gadget describes its UI as a tree of generic host components. The host draws it with `torchsnap-ui` components and owns every key, focus, selection, scroll, size, colour, the footer and the accessibility tree. A gadget never sees a key, a pixel size or a colour. No node kind names a use case.
- The tree is typed in Rust and open on the wire: a flat table of nodes whose kind is a name and whose properties are an open list, so the vocabulary grows without breaking built gadgets. A vocabulary file and a conformance test do the checking a closed WIT variant would have done.
- Gadget UI appears in the launcher only. Panels and forms are a later option outside these steps. Settings stay data, drawn by the host from the manifest.
- A search result is always a row. A gadget may return one inline view beside its rows (needs the `inline-view` permission). Views are sessions in the Elm shape (`open`, `update`, `view`, `subscriptions`, `close`) on a small view stack of at most 4 levels.
- Everything that reaches a view is an event; everything a view wants leaves in the result as a tree, effects and subscriptions. Capabilities keep their manifest grants; effects only touch the host's own UI and are bounded by a user-stamp rule.
- Application-level async: waiting code runs in a task (`Cmd::run`, `Cmd::task`) on a small SDK executor; no export is async, local capabilities including SQL stay synchronous. The blocking `http.fetch` and `command.run` go.
- Gadget-wide state is a value the SDK holds: one `Gadget` trait replaces `Lifecycle`, `Search`, `Tasks` and `Messaging`. The catalog is published data. Settings pages stay data. One effect type everywhere. Every gadget, native or WASM, uses the same Rust traits.
- Two packages, `torchsnap:host` (services) and `torchsnap:gadget` (model and exports), at 0.x minors rebuilt in lockstep with the bundled gadgets until the third-party readiness step, then 1.0.0 and additive only.
- Guest bounds (time, memory, data) are in place before any gadget draws UI.

## Steps

Steps 1 to 12 of architecture 14.1 are done on `gpui-rewrite` (checked 2026-12-01): the spike, the new interface, the guest bounds, gadget state as a value, the settings actions, async and subscriptions, results as a tree with the inline view, the published catalog, the removal of the legacy interfaces, launcher views with lists, large collections with the grid and the detail pane, and async tasks in views, closed with their step todos (ADR 0026 and the gadget ADRs from 0035 on, renumbered by the ADR consolidation of 2026-12-05). The gadget API 0.11 lockstep (U7) merged on 2026-11-24 and the packages are at 0.12.0 now. The clipboard history and the `=` view are launcher views again.

One step remains: third-party readiness, both packages 1.0.0 (the todo that makes both gadget packages 1.0.0 with the additive-only promise). The plan closes when that step lands.

The order was decided (2026-11-20, Jakob; architecture open point O3): the gadget API first, then the views, so views were built once on the final shape.

Panels and forms and a revisit of the gadget chip are later options outside this sequence (architecture 3.4, 9.4).

## Docs

Each step writes a doc note (what users and gadget authors see, what the docs must say) to `plans/doc-notes/<slug>.md` in the GPUI rewrite logbook. After the last step, one docs pass turns every note of the rebuild into torchsnap-docs todos and checks every gadget todo already in torchsnap-docs `gpui-rewrite` against the new API: rewritten, merged or closed. The rebuild overtakes at least the todos on the logging API for WIT 0.3.0, the `shortcut-pressed` export, the manifest `api` field, the gadget development setup and the gadget views. Haiku agents do the analysis of which todo the rebuild overtakes and how; sonnet agents rewrite the todos (decided 2026-11-20, maintainer).

The in-repo author docs (`docs/api/`, `docs/Gadget-Architecture/`) were rewritten for gadget API 0.5.0 after R3 (branch `rw-docs`, merged in `1911e7b2` and on `gpui-rewrite` since `24b1e05b`), and brought up to API 0.8.0 once U3, R4 and R6 had landed (branch `rw-docsland`). The later steps (U4 to U7) do not edit them: each marks the passages its change affects with a `<!-- docs-rewrite: changes with <step> -->` comment and writes its doc note. The docs pass after the last step rewrites the marked passages and turns the doc notes into the torchsnap-docs work.
