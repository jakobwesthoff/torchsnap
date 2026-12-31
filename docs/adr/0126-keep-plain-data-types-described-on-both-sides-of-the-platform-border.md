# 126. Keep plain data types described on both sides of the platform border

Date: 2026-12-31

## Status

Accepted

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

## Context

The host logic, the crates below the app that hold Torchsnap's rules,
reaches services of the system, such as the clipboard, through traits. It
does not depend on `torchsnap-platform`, which implements those services
(ADR 33, ADR 86). So each trait stands next to the code that uses it, and
`torchsnap-app` implements it with an adapter over the platform service.
Some of the data that passes through is a plain struct or enum, such as
`ClipContent` or `OpenLimit`. Each side declares such a type for itself,
and the adapter converts one into the other.

A crate that both sides depend on could declare these types once, and the
traits with them. It gains little:

- Several adapters do more than copy. `PlatformAppLookup` decodes the icon
  the platform draws and refuses a template icon, one without colours of
  its own. `PlatformBundleSwap` turns a platform failure into the step of
  an update that failed. A shared trait leaves that work to be done
  elsewhere.
- A shared trait answers with `PlatformError`, which also names a call the
  platform does not have and a call from the wrong thread. That error
  becomes part of the host logic, or a second error type brings the
  adapters back.
- A crate of data types alone mostly replaces the clipboard conversion.
  Even there, `ClipContent::format` of the host logic returns the
  `ClipFormat` of `torchsnap-gadget-ui`, which every gadget compiles in,
  and `torchsnap-clipboard` has a `ClipFormat` of its own. One definition
  means that `torchsnap-gadget-ui` depends on the new crate, or else the
  two stay.
- Using the types of `torchsnap-clipboard` in the host logic links the
  clipboard libraries of macOS and Linux into it.

## Decision

Plain data types on the two sides of this border stay declared on each
side. There is no shared crate for them or for the traits.

When the host logic needs something new from the system, it gets the same
shape:

- a trait next to its user, with the types that user needs;
- an adapter in `torchsnap-app` that implements it over the platform
  service.

Where an adapter converts a type into the other side's declaration of it,
it takes the source apart completely: a struct without `..`, an enum
without a wildcard arm.

## Consequences

- A field or a variant that the source type gains stops the build of
  `torchsnap-app` until the conversion deals with it.
- A change that both sides need is made twice, plus the conversion.
