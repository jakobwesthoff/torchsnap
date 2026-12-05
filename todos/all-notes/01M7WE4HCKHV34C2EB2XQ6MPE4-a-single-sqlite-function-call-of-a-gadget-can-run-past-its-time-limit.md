---
title: "A single SQLite function call of a gadget can run past its time limit"
kind: bug
component: gadget-host
impact: low
origin: review
tags: [security, gpui-rewrite]
---
# A single SQLite function call of a gadget can run past its time limit

Found on 2026-11-20 in the lead's second opus diff review of step U2 (guest bounds, branch `rw-u2bounds`). The SQL import stops a gadget's statement at its deadline through SQLite's progress handler. SQLite calls that handler only between VM opcodes, and a built-in function is one opcode (`OP_Function`), so one long function call runs to its end. `sqlite3_interrupt` is checked at the same points and does not help either.

## Problem

`instr`, `replace`, `like` and `glob` search in O(N·M). With values of up to 16 MiB (the length limit U2 sets for guest statements) one call can run for hours. Example from the review:

    WITH h(s) AS (SELECT replace(hex(zeroblob(8000000)),'0','a'))
    SELECT instr(s, substr(s,1,8000000)||'b') FROM h

That is about 8 million comparisons of 8 MiB each. It holds the store thread and the `SqlStorage` mutex, so a disable or quit that meets this call waits far past the call's ceiling (limit + 30 s). Read in the code, not reproduced (2026-11-20). Bundled gadgets do not issue such queries; a hostile third-party gadget could.

## Suggested fix

Either of:
- Run guest statements on a worker thread. The import waits with a timeout; on expiry it fails the call and abandons that thread and its connection (the connection must not be reused).
- Register application-defined replacements for `instr`, `replace`, `like` and `glob` that check the deadline while they work, and lower `SQLITE_LIMIT_LIKE_PATTERN_LENGTH` for guest statements. Lowering `SQLITE_LIMIT_LENGTH` alone does not bring the time under the ceiling.

Test with the query above at a short deadline: the call must end near the deadline.

## Decisions

- 2026-11-20, lead: not part of U2's fix batches; ADR 0118 names it as a known limit. It must be fixed before third-party gadgets are supported (U7).

## Relations

- Relates to: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md), must land before that step
