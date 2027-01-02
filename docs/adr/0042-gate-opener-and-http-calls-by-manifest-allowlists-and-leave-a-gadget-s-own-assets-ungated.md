# 42. Gate opener and HTTP calls by manifest allowlists and leave a gadget's own assets ungated

Date: 2026-04-19

## Status

Accepted

## Context

The code of a gadget reaches only what the host offers it, and the host is
the part of Torchsnap that runs the gadgets (ADR 39). Three of the things it
offers are opening, web requests and the gadget's own files:

- The interface `opener` opens a URL or a file in the application that the
  system has registered for it, or shows a file in the file manager.
- The interface `http` sends web requests.
- The interface `assets` reads files that the gadget ships in its own
  archive, such as a list of search engines.

The first two reach outside the gadget. If a gadget could open any URL, a
`file://` URL would open a file, and a link such as `slack:` would set off
an action in another application. So a gadget must not get them without
asking. Its own files are another matter: a gadget should be able to read
them without declaring each one.

## Decision

What lies outside a gadget is denied, unless the gadget's manifest grants
it. What the gadget ships itself is trusted because of where it lies, and
needs no grant.

**Opening URLs.** The manifest names each URL scheme that the gadget opens,
such as `schemes = ["https"]` under `[permissions.opener]`. The host parses
every URL and refuses one whose scheme is not in the list. Two entries are
not accepted:

- `"*"` for every scheme. It would let a gadget open files and start
  applications through a permission that only speaks of links.
- `file`. A gadget opens a file by its path, which has a permission of its
  own.

**Opening paths.** `open-path = true` lets a gadget open every file and
start every application, without arguments. `reveal-path = true` lets it
show any file in the file manager. Neither can be narrowed to certain
folders. A malicious author could ship the harmful file in the gadget's own
archive, so a list of folders would not stop them, and useful gadgets need
broad access. The protection is that the user sees the permission before the
gadget is installed (ADR 36).

**Web requests.** The manifest lists the origins that the gadget may reach
under `[permissions.http]`. An origin is the scheme, host and port of a URL,
such as `https://api.example.com`. The host checks it for the request and
again for each redirect. A list of full URLs would be more precise, but a
gadget that puts a search text into its URLs could not use it.

Here `"*"` is accepted and stands for every origin on the internet. The
install review shows it to the user as a warning. Addresses on the user's
computer or local network need more than that (ADR 43).

**Own files.** `assets` needs no permission. A gadget names a file by its
path inside the gadget, and the host refuses a path that leads out of it
(ADR 40).

## Consequences

- The manifest alone tells what kinds of links a gadget opens and which
  origins it reaches. The install review shows both.
- A gadget that opens many schemes has to list them all, and the review has
  a line for each.
- An interface that is added later has to fit one of the two models: a grant
  for what lies outside the gadget, or none for what it ships.
