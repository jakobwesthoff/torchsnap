---
title: "Stay on evalexpr 11.3.1 and keep nanoexpr as the candidate for a later switch"
kind: investigation
component: gadgets
horizon: someday
origin: upstream
tags: [dependencies]
---
# Stay on evalexpr 11.3.1 and keep nanoexpr as the candidate for a later switch

The calculator gadget (`gadgets/calculator`) evaluates expressions with `evalexpr = { version = "=11.3.1", default-features = false }`. evalexpr 12.0.0 to 14.0.0 are AGPL-3.0-only; 11.3.1 and 11.3.0 are MIT, and there is no MIT release above 11.3.1. ADR 0036 and `tools/tests/test_evalexpr_pin.py` record and enforce the pin. This todo parks the matter after the research of 2026-12-09, so the findings survive: the full report sits in Jakob's logbook, which is outside this repository, hence the essentials below.

## Decisions

- 2026-12-09, Jakob: stay on `=11.3.1`.

## Research result

The best replacement is `nanoexpr` 0.2.1 (MIT; its one optional dependency `libm` 0.2.16 is MIT). It is `no_std`, forbids unsafe code, allocates nothing, is fuzzed, builds for `wasm32-wasip2` unchanged and has MSRV 1.85. Measured on a tiny `cdylib` with release profile, `opt-level = "s"`, LTO and strip: +63 KB against +196 KB for evalexpr over an 88 KB baseline. Its maturity is the risk: created 2026-10-15 (three releases that day), GitHub activity until 2026-11-28, one owner, 3 stars, one reverse dependency, 0.x with an API that changed between 0.1 and 0.2.

It covers `+ - * / ^`, unary minus precedence (`-2^2` is `-4`), comparisons, `&&`, `||`, `!`, `1e3`, `.5`, our function names and variadic `min` and `max`, and `log(x, base)` in the same argument order. Our 109-line corpus run and every existing gadget test expression passed in a prototype with glue.

### Glue a switch needs (about 40 lines, plus 60 lines rewritten in `evaluate()` in `gadgets/calculator/src/lib.rs`)

- Hex literals: a regex turns `0xff` into `255`.
- Assignment: nanoexpr has none, so the gadget splits on `;`, treats `name = expr` as a variable and passes variables as a context slice (about 15 lines). Only the test `intra_expression_variables` relies on it.
- Boolean result type: comparisons return `1` or `0`. A top-level scan for `< > <= >= == != && ||` outside parentheses restores `true` and `false` (12 lines).
- Function names are case sensitive, so a lowercase pass for the 24 prefixed names stays, or `SQRT(16)` becomes an error.
- Error text: messages are short phrases with a byte span (`unexpected end of expression at 2..2`). `Error.kind` and `Error.span` are public.

### Behaviour differences, evalexpr 11.3.1 against nanoexpr 0.2.1

| Expression | evalexpr today | nanoexpr |
|---|---|---|
| `2^3^2` | `64` | `512` |
| `1/0` | `Infinity` | error "division by zero" |
| `sqrt(-1)`, `0/0` | `NaN` | error "operand out of domain", "division by zero" |
| `1e400` | `Infinity` | error "invalid number" |
| `log(100)` | error | `2` |
| `+5` | error | `5` |
| `10 % 3` | `1` | error in percent mode (use `mod`); modulo if percent mode stays off |
| `100 * 5%`, `5%`, `200 + 15%` | error | `5`, `0.05`, `200.15` |
| `pi`, `e`, `2 * pi` | error "not bound" | constants work |
| `5!`, `2 ** 3`, `5 mod 3`, `2(3+4)` | error | `120`, `8`, `2`, `14` |
| `true`, `1 + true` | `true`, error | error "unknown variable" |
| `1 < 2 < 3` | error | `1` (shown as `true` by the scan) |

Percent mode is `.percent_sign(PercentSign::Percentage)`, implicit multiplication is `.implicit_multiplication(true)`. `200 + 15%` is `200.15`, not `230`, so the reading "add N percent of the left side" is not built in.

### Decisions a switch needs

1. `%`: percent (`100 * 5%`) with `mod` for the remainder, or modulo as today.
2. Keep `a = 5; a + 1`, at the cost of the `;` glue, or drop the feature.
3. Show error spans, or the bare phrase.
4. Accept `1/0` and `sqrt(-1)` as errors instead of `Infinity` and `NaN`.

### Files a switch touches

`gadgets/calculator/Cargo.toml` (use `cargo add`), `src/lib.rs`, `src/tests.rs`, the README and CHANGELOG of the gadget, `gadgets/Cargo.lock`, ADR 0036 (amend or supersede, and the licence check for nanoexpr), `tools/tests/test_evalexpr_pin.py` (retarget or drop; the todo "Keep the checks of the cargo workspaces in one place and drop the ones a build already makes" plans to move this rule to the architecture crate) and the todo "Audit and slim heavy gadget dependencies", which calls evalexpr "a last resort". Effort: about one day.

## Alternatives that fell out

- fasteval 0.2.4 (MIT): last release 2020, no `sqrt`, `exp`, `ln`, `log2`, `cbrt`, `atan2`, `pow` or `hypot`, comparisons give 1 and 0, and `log(100, 10)` takes the base first.
- exmex 0.21.0 (MIT OR Apache-2.0): no `%`, no comparisons, no `1e3` or hex, `max(a, b, c)` fails, and it pulls regex for +1.1 MB of wasm.
- meval 0.2.0: last release 2018, no comparisons, `.5` fails, no `log2`, `cbrt`, `pow` or `hypot`, and its `nom` 1.x dependency triggers a future-incompatibility warning.
- fend-core 1.5.9 (MIT): a unit-aware calculator, not a drop-in. No `<` or `>`, `10.5 % 3` is an error, results carry text like `approx. 0.3333333333`, whole integers keep every digit, and it adds 588 KB.
- expr-lang 2.1.0: pest, proc macros and about 50 crates, too heavy. rhai, cel, numbat, kalk and mexprp were judged from their dependency lists only (scripting language, no maths functions, large prelude, an LGPL route through GMP, unmaintained since 2022). evalexpr 12 to 14, flash-evalexpr (AGPL-3.0-only), evalexpr-jit (depends on evalexpr, now AGPL) and calc (GPL-3.0-only) are out on licence.

## Fallbacks

- Vendor evalexpr 11.3.1 as a workspace member such as `gadgets/evalexpr-mit/`: 4,941 lines, MIT (Copyright 2019 Sebastian Schmidt), no dependencies with default features off, builds for wasip2 today. Behaviour stays identical, effort about half a day, and we own every bug. Keep its `LICENSE` and the MIT header on every file. `CLAUDE.md` demands an MPL-2.0 header on every source file, so the rule needs an explicit exemption for vendored third-party code. The pin test and ADR 0036 change to "the vendored `LICENSE` is MIT". nanoexpr can be vendored the same way (4.2k lines) if its maintainer goes quiet.
- Our own parser: a tokenizer, a Pratt parser and an f64 tree walk, about 400 to 500 lines plus 300 lines of tests, about two days. It gives exact control of error texts and semantics (including `200 + 15%` as `230`) and no dependency, but we own every bug. The right answer only if the nanoexpr glue grows beyond the estimate.

## Not checked

Whether evalexpr 12 to 14 fixed bugs that matter to us. The size inside the real gadget (the numbers are deltas of a small `cdylib`). The full gadget test suite against a nanoexpr build (`just fullcycle` was not run).

## Revisit when

- nanoexpr is older and has more than one maintainer, or reaches 1.0.
- evalexpr 11.3.1 shows a bug we need fixed.
- The percent syntax of the todo "Support percentage syntax in calculator expressions" gets scheduled, since nanoexpr brings it.

## Relations

- Relates to: [Support percentage syntax in calculator expressions](01KMXPWE88DKQYKBMCPRQQ8GSK-support-percentage-syntax-in-calculator-expressions.md)
