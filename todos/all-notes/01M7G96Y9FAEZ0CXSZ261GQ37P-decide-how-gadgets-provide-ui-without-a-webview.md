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

- Lost today: the calculator result view, the clipboard history view and Cmd+Shift+V, emoji picker and ZeroTier frontends, and the settings panels gadgets rendered (replaced by the declared settings schema, a separate todo). Six gadget `frontend/` directories and `packages/gadget-sdk` are deleted at the removal step; ADR 0078 (planned) records "custom gadget views are out of scope until their UI is designed" and amends ADR 0021 (CustomUI and InlineUI fall back to rows), 0036, 0056.
- 11 existing security todos describe the threat list of gadget frontends (asset protocol scope and CSP, CSS breakout, launching apps through the app launcher, origin reflection, caching headers, favicon protocol allowlist, and more; DOCS section 3.2 lists their ULIDs). They are kept and set blocked by this design at removal.
- ESC rule from `01KN263F5KHQA9CZPHPA19STZG` (ESC in gadget views) becomes a requirement here.

## Options

No option has been worked out yet. The design has to cover the threat list of the 11 security todos, an answer for calculator results (ARCH Q8: calculator result as an entry) and for the clipboard view, the ESC rule and an accessibility story (DOCS section 3.5, item 3).

## Open questions

- What does a gadget author write, and what replaces the TypeScript SDK?
- Which ADRs does the decision supersede or amend?

Must be answered before the first real GPUI release; its outcome goes into an ADR and successor todos, then this todo is closed.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
