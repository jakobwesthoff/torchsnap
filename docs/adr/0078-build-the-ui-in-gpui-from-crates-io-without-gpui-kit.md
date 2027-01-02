# 78. Build the UI in GPUI from crates.io without GPUI Kit

Date: 2026-10-23

## Status

Accepted

## Context

Torchsnap draws its windows with GPUI, the UI framework in Rust that the
editor Zed is built with. GPUI gives a program windows, layout and text. It
has no finished buttons, text fields or dialogs, so somebody has to build
them.

There is a library for that, GPUI Kit, made by a company that builds its own
trading app with it. Torchsnap also has components of its own, in the crate
`torchsnap-ui`. So the question is whether we use the Kit instead and have
less code to look after.

`docs/research/gpui-kit.md` compares the two. These findings carry the
decision:

- Moving to the Kit saves an estimated 1 to 7 % of our UI code. The Kit's
  components do more than we need, so there is more code to understand when
  something breaks. Its text field, which is also a code editor, has about
  28,000 lines, ours about 1,500.
- No component of the Kit replaces one of ours as it is, as each would have
  to get our look.
- The launcher's search field can't move. The Kit's text field can neither
  tell a screen reader which result is selected nor show a preview in place
  of the query.
- The Kit asks for one exact version of GPUI.

## Decision

**Torchsnap builds its windows in GPUI and does not depend on GPUI Kit.**
Its components stay in `torchsnap-ui`. Where the Kit solves a problem that
we have too, we may copy that pattern and adapt it, under the terms of the
Kit's Apache-2.0 licence.

**`torchsnap-ui` is built for Torchsnap alone.** Something that only another
program would need, such as a way to exchange its fonts, is added when there
is such a program. The crate can still be moved elsewhere then, by changing
its path.

**GPUI comes from crates.io.** GPUI consists of several crates that ask for
each other in one exact version. So the root `Cargo.toml` lists them in one
place, all with the same version. When we need a fix that is not released
yet, `[patch.crates-io]` takes all of GPUI's crates from its repository
together.

## Consequences

- We decide when we move to a new GPUI, and don't wait for a component
  library to support it.
- What the Kit has and we lack, such as text that the user can select in the
  release notes, we build ourselves when we need it, or go without.
- The research names in its section 8 what would change this decision, for
  example bugs in our text field that keep coming back.
