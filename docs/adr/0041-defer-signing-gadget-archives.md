# 41. Defer signing gadget archives

Date: 2026-04-17

## Status

Accepted

## Context

Users install gadgets from `.torchsnap` archives, which are plain zip files.
Such a file says nothing reliable about where it comes from. Torchsnap can't
tell who built it, or whether somebody changed it on the way to the user.

A signature could answer both. The author would sign the archive with a
private key, and Torchsnap would check the signature before it installs the
gadget.

## Decision

Torchsnap does not sign gadget archives and checks no signature, for now.

Archives are passed from person to person. A signature says who built an
archive, but here there is nobody whose signature the user could weigh. So a
gadget is like any other downloaded file: the user trusts whoever gave it to
them.

What a gadget can do is bounded in another way. It reaches only what the
host's interfaces and the permissions in its manifest allow (ADR 39), and
the user sees every permission before the gadget is installed (ADR 36).

The question of signing comes up again when one of these happens:

- Gadgets reach users in another way than by direct download.
- A new interface gives gadgets a reach that the permissions do not bound.
- Somebody finds an attack that works against this model.

Letting gadgets read what the user copies (ADR 191) was not such a case. A
permission grants it, the review shows it, and a gadget without the
permission does not start. It was no new kind of reach either, as a gadget
that may run a program such as `pbpaste` can read copied text too.

## Consequences

- The risk of a downloaded archive stays with the user.
- Torchsnap can't tell a changed archive from the original, as long as its
  manifest is valid and it uses only what its permissions grant. Only the
  sandbox bounds what such a gadget does.
