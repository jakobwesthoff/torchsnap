---
title: "Rebuild the gadget API and gadget UI on one declarative model"
kind: plan
component: gadget-sdk
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Rebuild the gadget API and gadget UI on one declarative model

Coordinates the rebuild of the gadget API and the introduction of gadget-drawn UI in the launcher, as designed in `plans/gadget-ui2/architecture.md` in the GPUI rewrite logbook (sections 1, 2, 14). Each step of section 14 is its own todo that points at this one with a *Part of* line. The order of the steps is decided (below).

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

The recommended order of architecture 14.1, by what each step delivers:

1. Settle by throwaway tests the open technical questions that decide the package split, the epoch deadline, the `matcher` feature and the ADR (spike). Done: the results are in ADRs 0115, 0117 and 0118 and in the todos of steps R3 and U5.
2. The new interface: both packages at 0.4.0, reduced `lifecycle`, optional exports, fail-closed gate, effects as the return of `execute` and shortcuts. Every built gadget breaks once.
3. Guest bounds: hostcall fuel, memory limit, epoch deadline and a hardened `filesystem.read_file`.
4. Gadget state as a value with one `Gadget` trait and one `update`; every WASM gadget migrates.
5. Settings actions and stats without `messaging`.
6. Async and subscriptions at gadget scope: the `requests` interface, the request table, the SDK executor, `refresh-search`, `report-problem`; the blocking imports go. The largest and riskiest API step.
7. Results as a tree with the inline view, together with results in the open tree (the model crate, the `tree` interface, the validator, the inline in the launcher).
8. The catalog as published data.
9. Remove the legacy interfaces the earlier steps replaced.
10. Launcher views with lists.
11. Large collections, the grid and the detail pane.
12. Async tasks in views.
13. Third-party readiness: both packages 1.0.0.

Progress (2026-11-21): steps 1 to 5 are done on `gpui-rewrite`, each closed with its step todo: the spike (`9af65f01`), the new interface (`593d24c8`, ADR 0117), the guest bounds (`556bc7ed`, ADR 0118), gadget state as a value (`0c133459`) and the settings actions (`92b80f1c`). Step 6 (R3) is done on `gpui-rewrite` too (branch `rw-r3async` fast-forwarded to `dfd8884d`, ADR 0119), closed with its step todo (`da9115f9`). Steps 7 to 9 are done on `gpui-rewrite`, each closed with its step todo: the inline view (U3 with R5, `6a2c8c98`, ADR 0120), the published catalog (R4, `eb348cb5`, ADR 0121) and the removal of the legacy interfaces (R6, `ea99e37c`, ADR 0122). Step 10 (U4) is done (ADR 0124), closed with its step todo. Step 11 (U5) is merged (`0a92f967`, the commit that brings the changelog and the development notes in step with U5). Step 12 (U6, async tasks in views) is merged (`60b47087`, 2026-11-21). The gadget API 0.11 lockstep (U7) is merged on 2026-11-24.

The order is decided (2026-11-20, Jakob; architecture open point O3): the gadget API first, then the views. The steps run in the order of the list above, which is U0, U1, U2, R1, R2, R3, U3 with R5, R4, R6, U4, U5, U6, U7 in the architecture's step names. The API rebuild and the migration of every gadget come before the first view, so views are built once on the final shape and the blocking imports are gone before any view exists. The price: the calculator's `2+2` answers again from step 7, the `=` view from step 10 and the clipboard history from step 11. In the rewrite today the clipboard history cannot be opened at all (the launcher says the view is not available), `=2+2` lists history rows without the result, and `:` lists emoji as rows; that stays so until those steps.

Panels and forms and a revisit of the gadget chip are later options outside this sequence (architecture 3.4, 9.4).

## Docs

Each step writes a doc note (what users and gadget authors see, what the docs must say) to `plans/doc-notes/<slug>.md` in the GPUI rewrite logbook. After the last step, one docs pass turns every note of the rebuild into torchsnap-docs todos and checks every gadget todo already in torchsnap-docs `gpui-rewrite` against the new API: rewritten, merged or closed. The rebuild overtakes at least the todos on the logging API for WIT 0.3.0, the `shortcut-pressed` export, the manifest `api` field, the gadget development setup and the gadget views. Haiku agents do the analysis of which todo the rebuild overtakes and how; sonnet agents rewrite the todos (decided 2026-11-20, maintainer).

The in-repo author docs (`docs/api/`, `docs/Gadget-Architecture/`) were rewritten for gadget API 0.5.0 after R3 (branch `rw-docs`, merged in `6dbecc65` and on `gpui-rewrite` since `8e8a00a7`), and brought up to API 0.8.0 once U3, R4 and R6 had landed (branch `rw-docsland`). The later steps (U4 to U7) do not edit them: each marks the passages its change affects with a `<!-- docs-rewrite: changes with <step> -->` comment and writes its doc note. The docs pass after the last step rewrites the marked passages and turns the doc notes into the torchsnap-docs work.
