# 60. Check an update in a fixed order before anything installed is touched

Date: 2026-09-24

## Status

Accepted

## Context

On macOS, Torchsnap can replace itself with a new version. It asks a feed on
torchsnap.app, downloads the archive that the feed names, unpacks it and
puts the new app in the place of the old one (ADR 59).

Each of these steps can go wrong. The feed can be damaged, the download can
be cut off, and an archive can come from somebody else. None of this may
cost the user the app that works. An update also must not write anywhere
else on the disk.

## Decision

**Torchsnap makes all checks first and replaces the installed app last.** It
stops at the first check that fails. The installed app is then as it was,
and the folder with the unpacked files is deleted. The checks have this
order:

1. **The address.** Feed and archive are fetched over https only. This
   also holds for every redirect and for a feed that
   `TORCHSNAP_UPDATE_FEED` names.
2. **The feed.** It has to be readable and name a version newer than the
   installed one.
3. **The macOS version.** A release that needs a newer macOS is reported to
   the user, but not offered (ADR 57).
4. **The entry for this system.** If the feed has none for a Mac, that is an
   error. On Linux it means that there is no update, as a release can be for
   macOS only.
5. **The size of the download.** It ends at 512 MiB. A server could also
   keep a download alive forever with a byte now and then. So it has to
   reach at least 4 KiB per second on average once two minutes have passed.
6. **The signature.** It has to fit the archive and the updater key that is
   built into the app. The version that was signed has to be the one in the
   feed (ADR 56).
7. **The content.** The archive may contain only plain files and folders,
   all below one `.app` folder. Links are refused, as well as paths that
   lead out of it. There are limits for the unpacked size and the number of
   files. The app inside has to name the signed version.
8. **Apple's signature.** The unpacked app has to be signed by the same
   developer as the running one.

Only a build for tests relaxes points 1, 6 and 8 (ADR 62).

The archive is unpacked only after its signature has been checked. So only
the holder of the updater key can make an archive that gets this far. The
content is checked all the same, as a mistake in signing must not turn into
files somewhere else on the user's disk.

## Consequences

- An installed app keeps the limits it was built with. If an archive ever
  grows beyond 512 MiB, a higher limit helps only the releases after it.
- An archive with a symbolic link fails, also when the link is harmless. So
  the app bundle must not contain any.
- A release signed with the certificate of another developer can't be
  installed as an update. A copy with an ad hoc signature, without a
  certificate, can't update itself at all.
