# 53. Sign with the Developer ID and notarize the app and the DMG

Date: 2026-09-22

## Status

Accepted

## Context

When a user opens a downloaded app for the first time, Gatekeeper, a part
of macOS, checks where it comes from. It looks for two things. The app has
to be signed with a Developer ID, a certificate that Apple gives to a
registered developer. And it has to be notarized, which means that Apple has
scanned it and issued a ticket for it.

A signature without a certificate is possible too. It is called ad hoc and
needs no Apple account. But a user who downloads such an app first has to
approve it in the system settings, under "Open Anyway".

Torchsnap is handed out as an app inside a DMG, and macOS checks both. A DMG
that is signed but not notarized is rejected as `Unnotarized Developer ID`.

## Decision

**A release is signed with the Developer ID and notarized, the app as well
as the DMG.** The user then sees only the question that macOS asks for
every app from the internet.

**Both carry their ticket with them.** The release build attaches, or
staples, the ticket to the app and to the DMG. For that the app is
notarized first, and the DMG is built from the finished app.

**The check is made on the copy that users run.** At the end the release
build mounts the finished DMG and checks the app inside it: that Gatekeeper
accepts it, that the ticket is there and that signature and version are
right (`tools/check-notarized`). A check of the app the DMG was built from
would say nothing about that copy.

**The app runs with the hardened runtime.** This is a mode of macOS that,
among other things, keeps a program from running code that is not signed.
Apple notarizes only programs that use it. Torchsnap needs two exceptions
from it, as it runs the compiled code of gadgets from files that have no
signature (ADR 33). The helper programs in the bundle are
signed one by one and get no exceptions (ADR 146).

**Signing is a step of its own.** `just bundle` leaves the app unsigned, so
that the debugger lldb can attach to it. `just signed-bundle`,
`just notarized-bundle` and `just signed-dmg` build on it, and each one runs
the ones it needs before it. Without a Developer ID, the first two sign ad
hoc and skip notarization with a message, and `just signed-dmg` refuses to
run.

## Consequences

- A release needs a paid Apple Developer account and a connection to
  Apple's servers.
- A build that goes to other people has to be signed. macOS calls a
  downloaded copy of an unsigned one damaged.
- A new program in the bundle needs its own signature with the hardened
  runtime, or Apple does not notarize the app.
- `docs/releasing.md`, "Signing macOS builds", lists the recipes and the
  credentials and says how to check a signed build.
