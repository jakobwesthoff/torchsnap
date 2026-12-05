# 86. Sign update archives with a repository tool on the minisign crate

Date: 2026-11-15

## Status

Accepted

## Context

An installed app updates by downloading `Torchsnap.app.tar.gz`, decoding
the feed's `signature` and the pinned public key, verifying the archive
bytes and then reading the `version:` field of the signature's trusted
comment (`tauri-plugin-updater` 2.14.1, `updater.rs`
`verify_signature` and `verify_signed_version`). The live 0.16.0
signature uses the prehashed algorithm `ED` and the trusted comment
`timestamp:<unix>`, `file:<name>` and `version:<semver>`, separated by
tabs.

Until now `tauri build` or `tauri signer sign` made that signature, which
keeps `@tauri-apps/cli` and a `bun install` on the release host for one
command and needs the key text in `TAURI_SIGNING_PRIVATE_KEY`.

`release-feed` already refuses a signature made with another key or for
another version, so a wrong signature fails the release before anything
ships.

## Decision

`tools/sign-update` (crate `torchsnap-sign-update`, a member of the root
workspace) signs the archive with the `minisign` crate, which is also
what the Tauri CLI uses. It is called with `--key-file`, `--version`,
`--file` and `--pubkey-file` and writes `<file>.sig`:

- The key file is the Tauri key format (base64 of the encrypted minisign
  secret key). Plain minisign key text is accepted as well.
- The password comes from the environment only, from
  `TORCHSNAP_UPDATER_KEY_PASSWORD` first and then from
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, so `release.env` stays as it is.
  There is no password flag. The tool starts no child process, so the
  key and the password never enter another process's environment.
- The signature is prehashed (`ED`), with the untrusted comment
  `signature from tauri secret key` and the trusted comment
  `timestamp:<unix>` TAB `file:<basename>` TAB `version:<version>`. The
  `.sig` holds the base64 of the whole signature file, the form the feed
  expects.
- Before it writes the `.sig`, the tool verifies the signature the way
  the updater does: with `minisign-verify` against the public key file,
  then the `version:` field against `--version`. On failure it writes no
  file and leaves an existing `.sig` as it is.
- Errors name the file path and the class of failure. They contain
  neither the password nor any key text.

`tools/release-feed` reads the public key from a file (`--pubkey-file`)
and writes the top-level `min_macos` from `--min-macos`. Release entries
carry no `min_macos` of their own.

## Consequences

The release host needs no Tauri CLI and no `bun install` to sign. The
key file path replaces the key text in the environment.

The tests sign with throwaway keys only. A key made once by the real
`tauri signer generate` is checked in as a fixture and guards nothing. It
shows that a Tauri-generated encrypted key loads, and a signature made by
`tauri signer sign` with it passes the tool's verifier and has the same
shape as the tool's own output.

The tool and the updater verify with different crates (`minisign` signs,
`minisign-verify` checks), so a format drift shows up in the tool's own
tests and in its self-check.
