---
title: "Support percentage syntax in calculator expressions"
kind: feature
component: gadgets
---

# Support percentage syntax in calculator expressions

Users expect percentage expressions in the calculator gadget to work, for example `100*5%` as `100 * 0.05 = 5`. In `evalexpr`, `%` is the modulo operator, so a trailing `%` is a syntax error (a missing right operand) and percentages need a preprocessing step that tells the two uses apart. Deferred during the calculator gadget's planning to keep the first version focused.

## Problem

Users expect `100*5%` to evaluate as `100 * 0.05 = 5`, and `200 + 15%` possibly as `200 + (200 * 0.15) = 230`. `evalexpr` 11.3.1 (pinned in `gadgets/app-torchsnap-calculator/Cargo.toml`, the last MIT release) reads `%` as binary modulo with the precedence of `*` and `/` (its README's operator table), so `10 % 3` is `1` today behind `=`, and `100*5%` fails to parse.

## Approach

Expand percentages before `evaluate` (`gadgets/app-torchsnap-calculator/src/eval.rs`) passes the expression to `evalexpr`, next to the existing `preprocess_math_functions`. A `%` counts as a percent sign when no operand follows it (end of input, a closing parenthesis or an operator); otherwise it stays modulo.

- Simple form: `N%` becomes `(N/100)`.
- "Add N percent" form: `X + N%` becomes `X + X * (N/100)`, and `X - N%` likewise.

## Open questions

- Which percentage semantics to support: only `N%` as `N/100`, or also the "percent of the left operand" reading after `+` and `-`.
- Whether modulo stays available at all once `%` means percent in some positions.

## Done when

- The heuristic detection in `try_extract_math` recognizes percentage expressions with a left operand (`100*5%` yes, a bare `5%` no); today its `BINARY_OP` pattern `[+*/^]` leaves `%` out.
- Tests cover `N%` after each operator, `%` as modulo between two operands, nested parentheses, and a bare `5%` that the heuristic ignores.
