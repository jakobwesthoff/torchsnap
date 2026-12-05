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
- Nine existing security and requirement todos are blocked by this design and form its threat and requirement list: `01KNCG1HSXXDZYZ92EXHZZ9PVK`, `01KWH4J9BPTRAYF451YZD2145T`, `01KWH4J9BPTRAYF451YZD2145B`, `01KWH4J9BPTRAYF451YZD2145R`, `01KWFZ4KKAQ7SPWNM2NCKET1FT`, `01KWFZ4KKAQ7SPWNM2NCKET1FW`, `01KQFR32MHXEAHD78W4TXQ2ZJ1`, `01KQF1AT1HE1EM7KFW6XA2RWFD`, `01KWFZ4KKAQ7SPWNM2NCKET1G7`, each with a *Blocked by* line that names this design. They name the deleted Tauri code and say so.
- Two more wait on it: `01KMPDCMJ1W94GTCNK8VWN8T4S` (restore the launcher state when a view closes) and `01M5PMZ9N2ZCND21RTHVTARPQF` (fit gadget views to small displays).

## Requirements carried from deleted todos

- **Escape.** Three cases for views activated by execute or by a global shortcut: (1) query non-empty: clear the query and stay in the view; (2) query empty, activated by a shortcut: dismiss the launcher; (3) query empty, activated by execute: go back to the launcher with the previous query and selection restored (needs the snapshot of `01KMPDCMJ1W94GTCNK8VWN8T4S`). For prefix-activated views: non-empty query clears and stays, empty query returns to the normal launcher. A view needs a "clear query, stay in view" action next to "go back", and the launcher needs to know the activation mode. The Tauri launcher got all three wrong, which is why the rule is written down here.
- **Calculator result.** The Tauri build styled the result by its type (`resultType` tag in `gadgets/calculator/src/lib.rs`). The idea returns only if the design shows a result inline; ARCH D14 accepts the loss until then.

## Options

No option has been worked out yet. The design has to cover the threat list above, an answer for calculator results and for the clipboard view, the Escape rule and an accessibility story.

## Open questions

- What does a gadget author write, and what replaces the TypeScript SDK?
- Which ADRs does the decision supersede or amend?

Must be answered before the first real GPUI release; its outcome goes into an ADR and successor todos, then this todo is closed.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
