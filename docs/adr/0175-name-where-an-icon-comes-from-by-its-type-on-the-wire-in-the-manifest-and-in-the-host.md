# 175. Name where an icon comes from by its type on the wire, in the manifest and in the host

Date: 2026-12-28

## Status

Accepted

## Context

A gadget can give an icon to each row it shows, to an icon inside a view and
to itself. Such an icon can come from several places. It may be a file in
the gadget's package, the favicon of a website or the icon of an installed
application, for example.

The gadget sends text, and the host, the part of Torchsnap that runs the
gadgets, looks up the picture. If all these places were named by one kind of
text, the host would have to tell a file path from a favicon by how the text
begins. A mistake there matters. The host decodes an icon it made itself on
the shared threads, but one that a gadget chose on a pool of its own, as it
may be built to do harm (ADR 95).

## Decision

Every place an icon can come from has a type of its own. This holds at the
three places where an icon is named.

**In what a gadget sends.** The type `Icon` has one variant for each origin,
such as `Hero` for a name from the Heroicons, `Asset` for a file in the
package and `App` for an installed application. With `Asset`, a gadget can
only name a file inside its package. The host refuses an absolute path and
one with `..` in it.

The type says what the gadget means and proves nothing, as a gadget can send
any text. So the host checks every text that leads to a file. A favicon, for
example, is the name of a file in the host's favicon store, which a gadget
gets when it looks up a website. The host refuses everything that does not
have the form of such a name. Three variants also need a permission in the
manifest: `Favicon`, `App` and `Launchable`, which is the icon of an entry
in the list of applications and settings pages (ADR 182).

WIT, the language the interfaces of the gadget API are written in, describes
a favicon as a record with one field. An alias for a text would be a plain
`String` in the generated code, and the compiler would keep nothing apart.

**In the manifest.** A gadget's own icon is one text there, such as
`heroicons:calculator` or the path of a file in the package. The host reads
it once, when it loads the manifest, into the type `GadgetIcon`.

**In the host.** What passed the check is an `EntryIcon`, and the rest of
the app sees only this type. Its variants say where the host finds the
picture. An application's icon is no variant here. The host draws it once,
keeps the file in its icon cache and passes it on as `Cached`. Only the icon
cache can create that value, so whoever holds one knows that the host made
the file.

## Consequences

- A new origin is a new variant, and the compiler then names the places that
  have to handle it. One of them is `is_picture`, which says whether an icon
  is a picture that has to be decoded first.
- A row whose icon does not pass the check shows the default icon.
- The cached icon of an application is drawn again when the application
  changes on disk.
