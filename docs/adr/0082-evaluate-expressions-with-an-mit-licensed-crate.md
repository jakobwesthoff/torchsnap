# 82. Evaluate expressions with an MIT-licensed crate

Date: 2026-11-15

## Status

Accepted

## Context

The calculator gadget evaluates expressions with the `evalexpr` crate.
`evalexpr` 12.0.0 changed its licence from MIT to AGPL-3.0-only, which
an app shipped under MPL-2.0 cannot include. The gadget required
`evalexpr = "13.1"`, and `torchsnap-core` declared an `evalexpr`
dependency it did not use.

## Decision

- `gadgets/calculator/Cargo.toml` pins `evalexpr = { version =
  "=11.3.1", default-features = false }`. 11.3.1 is MIT. The pin
  carries a comment that it must not be bumped (commit bd55c324).
- The unused `evalexpr` dependency is removed from `torchsnap-core`
  (commit 5300fee5).
- `tools/tests/test_evalexpr_pin.py` asserts that `gadgets/Cargo.lock`
  holds exactly evalexpr 11.3.1 and that `cargo metadata` of the gadgets
  workspace reports its licence as MIT.

## Consequences

- Binary (`0b101`) and octal (`0o17`) literals, which `evalexpr` 13
  added, do not parse in the calculator. Hexadecimal literals (`0xff`)
  work. Calculator tests pin this set.
- Moving to a later `evalexpr` needs a new decision, because the pin
  test fails on any other version.
