# 111. Install an update only by the atomic swap and offer the download otherwise

Date: 2026-11-30

## Status

Accepted

Amends [79. Update through the existing feed with an own client and a trust override absent from releases](0079-update-through-the-existing-feed-with-an-own-client-and-a-trust-override-absent-from-releases.md) (no two-rename fallback, no install as root)

## Context

ADR 79 let the macOS install replace the app in three ways: the swap with
`renamex_np(RENAME_SWAP)`, two renames with a backup where the file system
cannot swap, and a shell command run as root through `osascript` and its
administrator prompt where the user may not write the app's folder. The
root path built a shell command out of paths and a code requirement, so
text that escapes its quotes runs code as root.

Every supported Mac (11.0 and later) boots from APFS, which supports the
swap, and `/Applications` is writable by the admin group.

## Decision

- **The swap is the only install.** `BundleInstaller::install` and
  `BundleSwap::install` take the staged and the installed bundle and
  exchange them with `renamex_np(RENAME_SWAP)`. The two-rename fallback
  with its backups, the install as root with its script and quoting, and
  the administrator prompt are removed, with `PlatformError::Cancelled`,
  `PlatformError::NotReplaced`, `SwapError::AuthorizationCancelled` and
  `InstallError::AuthorizationCancelled`. A failed swap leaves the
  installed app as it was, so no error names a kept backup and the engine
  always deletes its staging directory.
- **Two more location problems, judged before the download.**
  `LocationProblem::NotWritable` says the user may not change the app's
  folder or the bundle. `LocationProblem::NoAtomicSwap` says the volume
  cannot swap. `BundleInstaller` and `BundleSwap` answer them through
  `bundle_is_writable` and `volume_can_swap`. The update window words them
  like the existing problems, ends each sentence in the download offer and
  shows the download button.
- **A refused swap maps to the same problems.** A swap that fails with
  `ENOTSUP` is `PlatformError::CannotSwap`. A swap that fails with
  `EACCES`, `EPERM` or `EROFS` is `PlatformError::NotWritable`. The
  adapter turns them into `SwapError::Location`, and the engine into
  `InstallError::Location`.
- **A probe that fails counts as a pass.** The install then runs and
  fails with its own error if the app cannot be replaced after all.

## Consequences

An update into a folder the user cannot write, such as an app another user
installed, and an update on a volume without `RENAME_SWAP` offer the
download. The user replaces the app in Finder, which asks for the
administrator password itself.
