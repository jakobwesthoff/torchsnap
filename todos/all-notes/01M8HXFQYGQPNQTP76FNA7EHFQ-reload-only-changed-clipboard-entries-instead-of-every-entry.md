---
title: "Reload only changed clipboard entries instead of every entry"
kind: improvement
component: gadgets
impact: low
origin: implementation
tags: [gpui-rewrite, performance]
---
# Reload only changed clipboard entries instead of every entry

Found on 2026-11-28 while giving long lists a row source (task 73 of the rewrite). The clipboard history's view now builds rows only for the asked range (one view call costs about 0.44 ms at 100,000 entries), but each reload still reads every entry from SQLite into memory (the history list in `crates/torchsnap-builtin-gadgets/src/clipboard/`, its reload path). A long history therefore still costs a full read on every change.

## Suggested fix

Read the entries in pages as the excerpt asks for them, or apply only the inserted and deleted entries to the list held in memory. Measure the reload at 10,000 and 100,000 entries before and after.
