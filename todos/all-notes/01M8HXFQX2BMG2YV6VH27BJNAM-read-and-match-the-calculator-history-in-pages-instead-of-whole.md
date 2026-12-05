---
title: "Read and match the calculator history in pages instead of whole"
kind: improvement
component: gadgets
impact: low
origin: implementation
tags: [gpui-rewrite, performance]
---
# Read and match the calculator history in pages instead of whole

Found on 2026-11-28 while giving long lists a row source (task 73 of the rewrite). The calculator's view used to read only its newest 512 history rows; with the row source it reads the whole history (`query_history` in `gadgets/calculator/src/lib.rs` has no LIMIT), so it lists every calculation. Two costs come with that, estimated, not measured.

## Problem

- The whole history goes through one SQL result, which the host caps at 16 MiB; the agent that built the row source estimated a history of about 150,000 rows would fail to load.
- The view matches the whole history against the query on every view call, though it builds rows only for the asked range.

## Suggested fix

Read the history in pages (newest first) and match in SQL where the query allows it, or keep the matched indices between view calls while the query is unchanged. Measure first with a history of 100,000 rows.
