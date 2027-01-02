# 129. Keep the check of gadget UI in a host crate that no gadget depends on

Date: 2026-11-25

## Status

Accepted

## Context

A gadget sends its UI as a tree of elements in JSON (ADR 128). The host, the
part of Torchsnap that runs the gadgets, checks each tree before it draws
it, since the gadget's code is untrusted (ADR 39).

Both sides need the types of this tree: the gadget to write it, the host to
read it. Only the host needs the check. If types and check were in one
crate, every gadget would depend on the check through the SDK, and its
author could use parts that are meant for the host.

One other place needs the check as well. In a gadget's own tests, the SDK
stands in for the host. There a tree has to fail for the same reasons as in
Torchsnap.

## Decision

**The check is in a crate of its own, `torchsnap-gadget-ui-host`, and no
gadget depends on it.** The crates are divided by who needs them:

- `torchsnap-ui-kit` (`gadgets/ui-kit`) has the elements of a tree and the
  components built from them.
- `torchsnap-gadget-ui` (`gadgets/gadget-ui`) has the rest that an author
  uses, such as the rows of a search answer and the commands a view sends.
- `torchsnap-gadget-ui-host` (`gadgets/gadget-ui-host`) reads a tree from
  JSON and checks it. Of the crates of Torchsnap, it may use only the two
  above and what they use.

**The SDK gets the check only for tests.** It names the host crate as an
optional dependency, which its feature `testing` turns on. So the tests of a
gadget use the same check as Torchsnap, and the gadget that is built for use
doesn't contain it.

**The architecture test enforces both.** It fails when a crate in `gadgets/`
other than the SDK names the host crate, when the SDK names it without the
feature, and when the host crate uses another crate of Torchsnap.

## Consequences

- What the check reads from the two shared crates has to be `pub` there, so
  an author can see it too, although it is not meant for them.
- Reading a tree can't be a method of the tree's own type, because Rust
  allows such a method only in the crate of the type. It is the trait
  `FromWire` of the host crate.
- The split doesn't make gadgets smaller. The compiler had left the check
  out of the finished gadgets before.
