# torchsnap-updates

This crate is Torchsnap's updater. It asks the update feed whether a newer
release exists, downloads and checks the archive, and hands it to the app
to put in place. On Linux it only reports that a newer release exists. On
both systems it names the release file a user can download by hand. The crate also holds the state of the
first-run welcome. You'll end up here when you change how an update is
found, checked or installed, or what the welcome remembers.

## How it fits together

An update has two parts: the feed, which torchsnap.app serves as
`/updates/latest.json`, and the archive `Torchsnap.app.tar.gz` it points
to, signed with a minisign key whose public half is built into the app.

`UpdateMachine` in `state.rs` is the update as the window shows it:
checking, up to date, available, downloading, installing, failed. Manual
checks from the tray or Settings and automatic checks from the scheduler go
through the same machine, and it sorts out requests that overlap. Every
change of its `Phase` goes out through `UpdateConfig::events`.
`schedule.rs` decides when an automatic check is due.

The machine finds and installs updates through the `UpdateBackend` trait in
`backend.rs` and never sees what's behind it. `FeedBackend` in `engine.rs`
is the one backend. It fetches and parses the feed (`feed.rs`), downloads
the archive (`download.rs`), checks its signature (`verify.rs`) and
unpacks it into a staging directory (`extract.rs`). None of these steps
touches the installed app. The download stops at 512 MiB
(`MAX_UPDATE_ARCHIVE_BYTES` in `engine.rs`) and the unpacked app at 2 GiB
(`MAX_UNPACKED_BYTES` in `extract.rs`).

Putting the new app in place needs the operating system, and this crate
depends on `torchsnap-base` alone. So the engine calls the `BundleSwap`
trait, which the app implements over `torchsnap-platform` in
`crates/torchsnap-app/src/adapters/bundle_swap.rs`.

Only the archive is signed, not the feed. That's why `release_notes.rs`
treats the release notes in the feed as untrusted: it skips entries that
don't parse and caps their number and length.

A few smaller parts sit around the update:

- `release_file.rs` says which file of a release fits the running install
  and where to download it. A change of where releases come from is made
  there.
- `location.rs` refuses a copy that can't replace itself, such as one
  started straight from the mounted DMG.
- `marker.rs` leaves a marker before the app quits for the update, so the
  next start shows the launcher once.
- `welcome.rs` holds the state of the welcome window: which revision the
  user finished and what its last step stores.

## Making a change

To change what a check accepts from the feed, start in `feed.rs`.

> [!IMPORTANT]
> Installed releases 0.12 to 0.16 still update through
> `tauri-plugin-updater`. They read the same feed, trust the same key and
> install the same archive. A change to the feed or to the archive has to
> stay readable for them, or they can't update any more. The size caps
> are bound to old releases in a similar way: an installed app keeps the
> caps it was built with, so raising a cap helps only the releases built
> after the raise.

To change how the update window words a failure, look at the `sentence`
methods of `CheckError` and `InstallError` in `backend.rs`.
`failure_sentence` in `src/lib.rs` picks the right one.

To try a whole update on your Mac, run `tools/update-rehearsal`. It builds
the app with the `test-update-trust` feature, which lets the updater trust
the key in `TORCHSNAP_UPDATE_PUBKEY` and an http feed on 127.0.0.1. No
release recipe turns that feature on.

## Tests

The tests are unit tests next to each module, and
`just test-unit torchsnap-updates` runs them. They need no network and no
release key. The engine's tests download through a fake, the downloader's
own tests run against a local mock server, and every archive is signed
with a key pair made for the test run (`src/testkit.rs`). One test reads
the real feed of release 0.16.0 from `tests/fixtures/updater/`, so the
format stays compatible.

## Further reading

- "The update archive and the feed" in
  [docs/releasing.md](../../docs/releasing.md#the-update-archive-and-the-feed)
  shows how a release builds and signs what this crate reads.
- "Trying an update on this Mac" in
  [docs/releasing.md](../../docs/releasing.md#trying-an-update-on-this-mac)
  explains what the rehearsal does.
- "How installed apps check" in
  [docs/releasing.md](../../docs/releasing.md#how-installed-apps-check)
  gives the timing of automatic checks.
