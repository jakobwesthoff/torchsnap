# 86. Evaluate expressions with an MIT-licensed crate

Date: 2026-11-15

## Status

Accepted

## Context

The calculator gadget hands what the user types to the crate `evalexpr`,
which computes the result. Up to version 11 the crate has the MIT licence.
Since version 12.0.0 it has the AGPL-3.0-only, and an app under the MPL-2.0
like Torchsnap cannot include such code.

An update would not show this. Cargo takes a newer version without a word
about its licence, and the gadget still builds.

## Decision

**The calculator stays on `evalexpr` 11.3.1, which has the MIT licence.**
Its `Cargo.toml` asks for exactly this version, and a comment there says not
to raise it.

**A test checks the version and the licence.**
`tools/tests/test_evalexpr_pin.py` fails when `gadgets/Cargo.lock` has any
other version, or when Cargo reports another licence than MIT.

## Consequences

- The calculator does not understand binary numbers such as `0b101` and
  octal ones such as `0o17`, which only later versions can read. Hexadecimal
  ones such as `0xff` work.
- Changing to a later version needs a new decision, as the test fails on it.
