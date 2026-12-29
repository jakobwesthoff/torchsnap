# 112. Name each URL scheme a gadget opens and refuse the file scheme

Date: 2026-12-29

## Status

Accepted

Amends [20. Gate opener and HTTP calls by manifest allowlists and leave a gadget's own assets ungated](0020-gate-opener-and-http-calls-by-manifest-allowlists-and-leave-a-gadget-s-own-assets-ungated.md)

## Context

A gadget opens URLs and paths through the host's `opener` interface, and its
manifest grants each use under `[permissions.opener]` (ADR 20). The list
`schemes` names the URL schemes the gadget may open. The booleans `open-path`
and `reveal-path` grant the two calls that take a path.

The list also took the entry `"*"` for any scheme. With it, the host did not
parse the string it was given. A `file://` URL, a bare path and a link that
another application handles, such as `slack:`, all reached the system's opener.
So a gadget with the entry could open files and start applications without
`open-path`.

## Decision

A gadget names each URL scheme it opens. The manifest parser refuses `"*"`
with a message that says to list the schemes.

The host parses the URL of every `open-url` call before it compares the
scheme. A string that is no URL, an absolute path included, is `invalid-url`.

The scheme `file` is always refused. The manifest parser refuses it in any
letter case with a message that names `open-path`, so no grant holds it.

`open-path` and `reveal-path` stay as they are. `open-path = true` means that
the gadget can open every file and start every application, without
arguments.

The origin `"*"` of `[permissions.http]` is a different grant and stays.

## Consequences

- A gadget built for the host's API with `"*"` or `file` in `schemes` does
  not load, and the Gadgets page shows the parser's message.
- A gadget built for an older API shows the message of its API version
  (ADR 26), as the parser reads no permissions for it.
- A gadget that opens many schemes lists all of them, and the install review
  shows one line for each.
