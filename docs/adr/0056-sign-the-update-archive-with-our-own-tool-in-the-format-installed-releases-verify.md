# 56. Sign the update archive with our own tool in the format installed releases verify

Date: 2026-09-22

## Status

Accepted

## Context

An installed Torchsnap on macOS updates itself (ADR 59). It downloads an
archive that contains the new app, and before it installs anything, it
checks who made the archive. For this the archive has a signature, made with
a secret key that only the maintainer has. Every installed app has the
public half of that key built in and can check the signature with it. This
is separate from Apple's signature of the app (ADR 53).

The form of the signature can't be chosen freely. Torchsnap 0.12 to 0.16
update through a ready-made updater, `tauri-plugin-updater`. They understand
only signatures of the minisign format, and they also want the version of
the archive to be part of what is signed. When a release does not meet this,
they can't update to it.

## Decision

**A tool of this repository, `tools/sign-update`, signs the update archive
in the form these releases check.** The program that made this form,
`tauri signer sign`, was rejected. It would need the Tauri command line
tools and a `bun install` on the release machine for this one command, and
it wants the text of the key in an environment variable. Our tool uses the
Rust crate `minisign` instead.

**The signature names the version.** minisign can sign a line of text
together with the file, the trusted comment. The tool writes the version
into it. An installed app compares it with the version that the update feed
announces. The feed itself is not signed, so without this check it could
offer an old archive as a new version.

**The tool checks its own signature before it writes it.** It does so in
the same way as an installed app: with the public key and another crate,
`minisign-verify`, and then the version. If the check fails, it writes
nothing. So a wrong key or a change of the format stops the release before
anything is public.

**Key and password stay with the tool.** It gets the key as the path of a
file and the password from the environment only. A password given as an
argument would show in the list of running processes. The tool starts no
other process that could inherit the two, and no error message contains
them.

The same tool and the same key sign the AppImages for Linux (ADR 160).

## Consequences

- The signature has to keep its form. Every installed release checks it
  this way, the ones after 0.16 included.
- The tests use throwaway keys only. One key and one signature among them
  were made by `tauri signer`. They show that the
  tool reads such a key and writes signatures of the same shape.
