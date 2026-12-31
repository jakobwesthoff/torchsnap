# 19. Bound a gadget by its component imports and manifest permissions, guard its paths and defer signing

Date: 2026-04-17

## Status

Accepted

Amended by [18. Distribute gadgets as archives, bundled or installed through a review queue](0018-distribute-gadgets-as-archives-bundled-or-installed-through-a-review-queue.md): the install review shows every permission of an archive before it is installed.

Amended by [21. Run commands only as the manifest rules grant, bind them to what the install review shows and resolve the program at each call](0021-run-commands-only-as-the-manifest-rules-grant-bind-them-to-what-the-install-review-shows-and-resolve-the-program-at-each-call.md): a gadget can run programs, but only as the command rules of its manifest allow.

Amended by [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md): a gadget describes its UI as a tree that the host checks and draws, and the paths of a `[frontend]` table are not read.

Amended by [114. Keep Torchsnap's own files out of the filesystem permission](0114-keep-torchsnap-s-own-files-out-of-the-filesystem-permission.md): the filesystem permission does not reach Torchsnap's own directories, except the gadget's own state and package.

Amended by [120. Let a gadget with a permission of its own learn of every clipboard change](0120-let-a-gadget-with-a-permission-of-its-own-learn-of-every-clipboard-change.md): a gadget with the permission `clipboard-watch` can read what the user copies.

## Context

A user installs a `.torchsnap` archive downloaded from the internet (ADR 18).
That raises the question of what stops a malicious archive from doing damage.
A gadget's WebAssembly component runs inside wasmtime and reaches only the
host imports the WIT worlds define. The manifest references files inside the
archive: the component, icons and SQL migrations. At load time the host reads
those files itself, before anything reaches the guest, so a crafted path such
as `../../.ssh/id_rsa` would get the host to read a file outside the gadget and
escape the sandbox altogether. A `.torchsnap` is a plain zip without a
signature, so nothing proves who built it or that it was not tampered with in
transit.

## Decision

**The imports and the manifest are the sandbox.** A gadget's reach is what the
WIT imports of its world give it and what its manifest permissions grant for
the ones that are gated, such as `http`, `command`, `opener` and
`filesystem`. A gadget gets no network, file, process or clipboard-read access
the host did not define as an import. Adding such an import is a decision of
its own, not an accidental widening. The clipboard import writes only: no
import reads the clipboard, so a gadget cannot silently scrape what the user
copied.

**A path guard blocks traversal.** One lexical validator (`validate_gadget_path`
in `torchsnap-gadget-manifest`) runs on every manifest-referenced path at
parse time: the component, an icon given as a path, and every SQL migration.
It runs again at the `read_file` boundary of `DirectorySource` and
`ArchiveSource` as defense in depth. It rejects an empty path, a NUL byte, a
backslash (paths are forward-slash by policy, matching zip semantics, on every
host), an absolute POSIX path, a Windows absolute path (`C:\...`, `\\...`) on
every platform, and a path whose running depth goes below zero after `.` and
`..` segments are resolved. A manifest that fails the guard does not parse, so
its gadget never loads.

**An install validates before it copies.** Opening the staged archive runs the
manifest parser, so a corrupt zip, a zip without a manifest, a malformed
manifest and a manifest that breaks the path guard all reject the install
(ADR 18).

**Signing is deferred.** No signature scheme ships for gadget archives.
Distribution is person to person, and the trust model for a downloaded
archive is that of any other downloaded file: the user trusts whoever gave it
to them. What a gadget can do is bounded by the imports and permissions above,
and the install review shows every permission before anything is installed
(ADR 18). Signing is to be reconsidered when a distribution channel beyond
direct download appears, when an import widens the reach of a gadget beyond
what the permission model bounds, or when an exploit against this model
appears.

## Consequences

- The supply-chain risk of a downloaded archive stays with the user: the host
  has no proof of authorship or integrity.
- A tampered archive that passes the manifest parser and uses only granted
  imports is indistinguishable from a legitimate one. The sandbox bounds what
  it can do.
- The path guard is load-bearing, and its tests treat it so.
