# 77. Split the host into crates with a fixed layering that a test holds

Date: 2026-10-23

## Status

Accepted

## Context

Torchsnap is one program made of several large parts. One part runs the
gadgets and looks after the settings, the updates and the search. We call
it the host logic. Another part talks to macOS or Linux, for example to read
the clipboard. A third draws the windows, with the UI framework GPUI.

If all of this were one Rust crate, every change would rebuild all of it,
and no part could be tested alone. Separate crates solve that. But nothing
in Cargo stops somebody from adding a dependency later that ties two of
them together again.

## Decision

**The parts are separate crates, and it is fixed which crate may depend on
which.** These are the borders:

- `torchsnap-app`, the program itself, is the only crate that sees the host
  logic, the platform and the UI together.
- The host logic does not depend on `torchsnap-platform`, the crate for the
  calls to the operating system, or on `torchsnap-clipboard`, the clipboard
  code it uses. These two do not depend on the host logic either. None of
  them depends on GPUI.
- `torchsnap-ui`, the crate with the UI components, knows nothing of the
  host logic. Its components don't even name the product. Words such as
  "gadget" are refused there, and a component gets its texts from the code
  that uses it.
- The crates in `gadgets/` that the host shares with the gadgets, such as
  the one with the rules for a manifest, know nothing of the host.
- Only `torchsnap-platform` and `torchsnap-clipboard` link the macOS
  frameworks themselves, through the `objc2` crates.

**The host logic is a stack of crates.** Each may use only what lies below
it. At the bottom is `torchsnap-base`, with the settings and the log
records. Above it come the storage, the services that gadgets can call, the
runtime that runs a gadget, and at the top the gadget host, which manages
all gadgets. Smaller crates stand beside the stack. Some are used in it,
such as `torchsnap-markdown` and `torchsnap-helper-compile`. Nothing in it
depends on the others, such as `torchsnap-updates`.

**The host logic reaches the system through traits.** When it needs
something from the operating system, it declares a trait next to the code
that uses it. `torchsnap-app` implements the trait with a service of
`torchsnap-platform` (ADR 199). So neither side has to know the other.

The app names each crate of the host logic by its own name. There is no
crate that only passes the others on.

**A test holds the borders.** The architecture test in
`crates/torchsnap-architecture/` reads the dependencies from
`cargo metadata` and fails on each one that is not allowed. The tables
`CRATE_RULES` and `CORE_FAMILY_LAYERS` in its `dependencies.rs` say what
each crate may use. They are the only full list, as a copy in a document
would fall behind without anybody noticing. What a crate holds is in its
README.

## Consequences

- A new crate or a new dependency inside the host logic is a line in the
  tables and needs no ADR. Changing one of the borders above does.
- Types and functions that another crate of the host logic uses have to be
  `pub`, also when they are not meant for anybody else.
- When tests of another crate need access to something internal, the crate
  that owns it offers it behind a feature named `test-support`. Only
  dev-dependencies may turn it on, so that it never gets into the app. The
  architecture test and `just lint-workspace` check this.
- The libraries are linked into one binary, so they keep Cargo's default
  crate type. Another one, such as `cdylib`, would only add build time.
- The test checks the dependencies for the systems that Torchsnap ships for.
  A new one has to be added to `SHIPPED_TARGETS`.
