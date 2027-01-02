# 199. Keep plain data types described on both sides of the platform border

Date: 2026-12-31

## Status

Accepted

## Context

The crates with Torchsnap's rules, which we call the host logic, need
services of the operating system, such as the clipboard. The crate
`torchsnap-platform` has the code for them, and the host logic may not
depend on it (ADR 77). So the host logic describes each service as a trait.
The app, which knows both sides, implements the trait with an adapter that
calls the platform crate.

Data goes through this border too. What a copy on the clipboard holds, for
example, is a plain enum called `ClipContent`. Each side declares such a
type for itself, and the adapter turns one into the other. The same type
therefore stands in the code twice, which looks like something a shared
crate should solve.

## Decision

**Both sides keep their own declaration, and there is no shared crate for
the types or the traits.** It would gain little:

- **Several adapters do more than copy.** One decodes the icon of an app
  that the platform draws. Another turns a failure of the platform into the
  step of an update that failed. With a shared trait this work would have to
  be done somewhere else.
- **A shared trait would bring the platform's error into the host logic.**
  `PlatformError` also knows cases such as a call from the wrong thread. An
  error type of its own for the host logic would need the adapters again.
- **A crate for the data types alone would save little more than the
  conversion for the clipboard.** And even there, the host logic uses the
  list of clipboard formats from `torchsnap-gadget-ui`, which every gadget
  compiles in. Either that crate depends on the new one too, or there are
  still two lists.

The host logic could also use the types of `torchsnap-clipboard` directly.
Then it would link the clipboard libraries of macOS and Linux.

**Something new from the system gets the same shape.** A trait stands next
to the code that uses it, with the types that this code needs. An adapter in
the app implements it over the platform crate.

**A conversion of plain data takes the source apart completely**, a struct
without `..` and an enum without a wildcard arm. So the compiler finds each
conversion that a new field or variant concerns. An error is no such data.
Its conversion names only the cases that the app tells apart and treats all
others alike.

## Consequences

- When a data type gains a field or a variant, `torchsnap-app` does not
  build until the conversion deals with it.
- A change that both sides need is made twice, plus the conversion.
