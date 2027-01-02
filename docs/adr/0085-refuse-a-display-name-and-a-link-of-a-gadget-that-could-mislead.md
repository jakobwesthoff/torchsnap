# 85. Refuse a display name and a link of a gadget that could mislead

Date: 2026-11-27

## Status

Accepted

## Context

The code of a gadget is untrusted (ADR 39). Two texts that come from a
gadget tell the user something they base a decision on:

- **The display name.** Settings, the review before an installation and the
  launcher show it to say which gadget this is. A gadget could call itself
  "Torchsnap" or take the name of another gadget.
- **The target of a link.** A gadget can show Markdown with links. While a
  link has the focus, the launcher shows which host it leads to, such as
  "Opens example.com". The link `https://apple.com@evil.example/` leads to
  `evil.example`, although it starts like one to Apple.

Some of these tricks can't be seen. A Cyrillic "о" looks like a Latin "o",
and a URL can write an IP address as a single number.

## Decision

**The host refuses a name or a link that could pass for another one.** The
host is the part of Torchsnap that runs the gadgets. It changes neither of
the two to make it fit.

**A display name must not look like a protected one.** Protected are
"Torchsnap" and the names of the gadgets that ship with it, and during an
installation also the names of the installed gadgets. The host compares how
the names look, not their letters. Characters that look alike count as the
same, and case, spaces and accents don't count at all.

The name also has to be readable by itself. It can't be blank, can't have
control characters or invisible ones, and has at most 40 characters.

**A link leads to an `http` or `https` address whose host can be read in
only one way.** So the host refuses, for example:

- a user name before the host, as in the link to Apple above,
- letters outside ASCII in the host. A name with such letters has to be
  written in its ASCII form, punycode, which starts with `xn--`,
- an IP address in any other form than four decimal numbers, such as
  `16843009` or `0x7f.1`, as programs turn these into another address than
  the text shows. An IPv6 address in brackets is allowed.

The full rule is the function `parse` in `gadgets/link`. The links in
Torchsnap's release notes pass the same rule.

## Consequences

- A gadget with a refused name is not installed. One that already lies in a
  gadget folder is not loaded, and Settings shows the reason.
- A refused link in Markdown stays in the text as plain words that can't be
  clicked. For one on a settings page, the host refuses the whole manifest
  (ADR 28).
- A gadget can't be installed under the name of an installed one, also when
  neither of them means any harm.
- The rule for links is written by hand and not taken from a URL library. It
  is compiled into every gadget, and such a library would come with it.
