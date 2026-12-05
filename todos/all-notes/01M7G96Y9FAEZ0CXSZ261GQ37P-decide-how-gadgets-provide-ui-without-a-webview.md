---
title: "Decide how gadgets provide UI without a WebView"
kind: investigation
component: gadget-sdk
status: needs-discussion
impact: high
origin: discussion
tags: [gpui-rewrite, security, ux]
---
# Decide how gadgets provide UI without a WebView

The GPUI rewrite drops custom gadget views (React frontends, `[frontend]` manifest tables, the TypeScript gadget SDK) for the first release. Jakob accepted that loss on 2026-11-15 (asqr 19:25) with the condition that "before a real release the gadget UI design must be solved anyway". Until then gadgets run, but calculator and clipboard may not work fully: a `ShowCustomUI` or inline view falls back to result rows, and the launcher footer says the view is not available yet (decided by Claude for Jakob's review). This investigation settles what replaces them. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; ARCH D14 and DOCS section 3.2 and 3.5 are the sources.

## Context

- Lost today: the calculator result view, the clipboard history view and Cmd+Shift+V, emoji picker and ZeroTier frontends, and the settings panels gadgets rendered (replaced by the declared settings schema, ADR 0077). The six gadget `frontend/` directories and `packages/gadget-sdk` are deleted (fa9fc5d9); ADR 0078 records "custom gadget views are out of scope until their UI is designed" and amends ADR 0021 (CustomUI and InlineUI fall back to rows), 0036, 0056.
- Ten todos about the WebView-era asset protocol and gadget frontends described threats and requirements for gadget UI code. They named only deleted Tauri and React code, so they were deleted on 2026-11-16 and their points are in the list below.
- Two more wait on it: `01KMPDCMJ1W94GTCNK8VWN8T4S` (restore the launcher state when a view closes) and `01M5PMZ9N2ZCND21RTHVTARPQF` (fit gadget views to small displays).

## Requirements carried from deleted todos

- **Escape.** Three cases for views activated by execute or by a global shortcut: (1) query non-empty: clear the query and stay in the view; (2) query empty, activated by a shortcut: dismiss the launcher; (3) query empty, activated by execute: go back to the launcher with the previous query and selection restored (needs the snapshot of `01KMPDCMJ1W94GTCNK8VWN8T4S`). For prefix-activated views: non-empty query clears and stays, empty query returns to the normal launcher. A view needs a "clear query, stay in view" action next to "go back", and the launcher needs to know the activation mode. The Tauri launcher got all three wrong, which is why the rule is written down here.
- **Calculator result.** The Tauri build styled the result by its type (`resultType` tag in `gadgets/calculator/src/lib.rs`). The idea returns only if the design shows a result inline; ARCH D14 accepts the loss until then.

## Points from the deleted WebView-era todos

Written down on 2026-11-16 when the todos that held them were deleted. They are threats and requirements for whatever serves or runs gadget UI code, whether or not it ends up in a WebView.

- **Serve only host-known roots.** The Tauri asset protocol was a generic file reader gated by a path glob over the whole app data directory. Gadget UI code could fetch every gadget's SQLite store (clipboard history), `frecency.sqlite3` and the settings file with tokens such as the ZeroTier one. A replacement serves only the icon cache and each gadget's `files/` blob directory, canonicalised and containment-checked, never `sql/*.sqlite3`, frecency or settings.
- **Bound remote inclusion.** The UI had no CSP and host rights, so it could load remote code and send anything it read to any host. Gadget network I/O belongs behind the host's network capability. A content policy bounds remote inclusion and `eval` but never isolates one gadget from another.
- **Do not reflect the caller.** The scheme copied any request `Origin` into `Access-Control-Allow-Origin`, so every origin could read gadget bytes. Low severity, because the bytes are static plugin code. Serve gadget bytes to the host's own UI only, and keep the Origin-less image loads of entry icons working.
- **Bound asset serving.** One OS thread per asset request had no upper bound. Blocking archive reads belong on a bounded pool, away from the UI thread.
- **Cache assets.** Every request re-read the file, and archive-backed gadgets decompressed it behind the `ArchiveSource` mutex each time. Sources are immutable while loaded (archives are never rewritten in place, directories change only in development), so archive assets can be cached and directory sources left uncached for the dev loop.
- **Resolve a gadget's own assets without its id.** A gadget UI had to build `torchsnap-gadget://localhost/<id>/<path>` by hand. The id should be substituted at build time or supplied by the host. Absolute paths and fully qualified URLs are rejected, as for entry icons, and there is no write access and no cross-gadget reference.
- **Relative entry icons do not resolve in GPUI yet.** The host still rewrites a relative `AssetIcon` to that URL form (`crates/torchsnap-core/src/wasm/bindings.rs`) without validating or percent-encoding the path, and the GPUI launcher shows the fallback icon for it (TODO in `crates/torchsnap-app/src/adapters/launcher.rs`).
- **Two more gaps in the same conversion.** An unparseable `view-response.data` becomes `None` with no log record (`parse_optional_json`). A guest's `SearchResponse::Nothing` and `Results([])` both become empty results although the WIT keeps both variants, and empty results evict stale entries. Decide whether `Nothing` means "not participating" and document it in the WIT.
- **Identify the calling gadget from the host side.** Gadget UI code could call any host command, forge another gadget's log source, clear frecency, or send `gadget_message` with another gadget's id. Trust was the only barrier. The earlier decision was to defer until third-party gadgets exist and then restrict commands per window and check the caller's identity against the source id parameter.
- **Keep the entry-store gate and make it a boundary.** Gadget UI code could launch any installed app through app-launcher by calling `search_execute` for that source, without holding an opener grant itself. Only the entry store stopped it: `resolve_command` in `crates/torchsnap-core/src/gadget_host.rs` resolves a command only for entries of the current search. The code treats that as a UI-correctness invariant, not a security boundary. Severity low as long as it holds. App-launcher and system-preferences should also re-check the path or pane against their discovered lists before opening. A gadget that emits arbitrary filesystem paths as entries with an open action needs review. The durable fix is isolating gadget UI from cross-gadget execute.
- **Names across view kinds.** The manifest accepted the same name in `views` and `inline_views`. Whatever replaces them either keeps the two namespaces apart and says so, or rejects the collision at manifest parse.
- **One list component for two surfaces.** A shared list for gadget UI has to serve a rarely used settings management list and a high-frequency launcher result list with virtualised scrolling and launcher keyboard navigation. Judge it only after both consumers ship and a third gadget needs a list. Close the question as "diverged intentionally" when the calculator's needs fit badly.

## Options

No option has been worked out yet. The design has to cover the points above, an answer for calculator results and for the clipboard view, the Escape rule and an accessibility story.

## Open questions

- What does a gadget author write, and what replaces the TypeScript SDK?
- Which ADRs does the decision supersede or amend?

Must be answered before the first real GPUI release; its outcome goes into an ADR and successor todos, then this todo is closed.

## Decisions

- 2026-11-17, Jakob (asqr 01M7MNTJ7JJGAFGSMY1KR35S8R): work out proposals now, with opus and fable agents in the adversarial style, and write them up as a research document. When the decision is taken is open; the other open work of the rewrite comes first.
- 2026-11-17, Jakob (asqr 01M7MQ56X70H2BPZ45TT9ZN1ED): no release before gadgets can show their own UI again in some form. Until then the calculator stays as it is: math typed without `=` shows nothing, because heuristic mode answers with an inline view (`gadgets/calculator/src/lib.rs` around lines 218 to 236) and inline views fall back to their (empty) rows, and the "Detect math expressions without prefix" switch has no effect. The design must cover that case.
- 2026-11-19, Jakob (chat): the goal is the best solution for the future. Since the gadget UI has to be written anew anyway, a complete restructuring and a clean architecture in the new system are welcome. Effort and closeness to the lost Tauri views are therefore no criteria; the 2026-11-17 recommendation, which weighed effort, is to be judged again under this premise.

## Research (2026-11-17)

The research document is in the rewrite logbook: `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/plans/gadget-ui-research.md` (candidates and review ledger beside it as `gadget-ui-candidates.md` and `gadget-ui-ledger.md`). Two independent drafts (opus, fable) reached the same three designs: A, view kinds the host owns (answer card, list, list with detail, grid) filled with typed WIT data; B, a flat element tree of host components with an update loop; C, the gadget paints a display list. Recommendation: A, with its item and block types shaped so they can become leaves of a B tree later. An adversarial review (opus, fable) raised 36 findings, all fixed in the document, none changed the comparison. Section 12 lists 17 questions for Jakob. The relative entry icon line above is out of date (fixed by 0af57c6f).

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
