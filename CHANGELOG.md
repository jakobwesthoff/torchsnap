# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

- The log no longer shows a warning about a missing table `_torchsnap_jobs`
  before your first dictionary import. For gadget authors: reading the status
  of a job that never ran, or resuming it, runs no query that fails.
- Changing a setting of a gadget that is switched off no longer writes an error
  with "bug:" to the developer console and the log file.
- A command whose output Torchsnap cannot read fails, where the gadget was told
  that it succeeded and wrote nothing.
- A value of the wrong type in `settings.json`, such as a word where a switch
  belongs, could stop a part of Torchsnap, for example the control channel,
  until the next start. That part uses the default now, and the log says so.

## [0.19.0-beta.3] - 2027-01-02

### Added

- The developer console and the log file follow what you do: at level Debug
  they name each search with the typed text, the entry you ran, each clipboard
  copy that arrived and what Clipboard did with it, what an HTTP request came
  back with and how many old entries a clean-up deleted. None of the records
  about the clipboard holds what you copied, and the URLs in the records of a
  search, an entry you ran and an HTTP request lose the part after `?`.
- The log file names the Torchsnap version at every start, at every level but
  off. An update check that finds nothing new says so.
- The update window has "Download in Browser". It opens your browser on the
  file of the new version that fits your install, beside "Install and Restart"
  and after a download or install that failed.
- For gadget authors: `ui::ButtonKind::Tinted(scale)` draws a button on the
  pale steps of a scale, for a second action beside a filled one.
- For gadget authors: the developer console warns when an action of an inline
  view is marked `.destructive()`. The launcher runs the actions of an inline
  view without asking, so the mark has no effect there.
- Control API: `key` presses a key in the launcher, such as `cmd-enter`, and
  `select` selects an entry or the inline view by the ids that `snapshot`
  reports.
- Control API: `run` runs an action of an entry or of the inline view and
  answers with what became of it. So while the Control API is on, every program
  you run can trigger the launcher's actions.

### Changed

- The gadget API is 0.20. Gadgets built for 0.19 no longer load until they are
  rebuilt with this SDK.
- For gadget authors: `Cmd::show_message(text)` is now `Cmd::fail(text)`, and the
  effect `show-message` is `fail`. The launcher and the settings page show the
  text as an error. An action that worked returns no text.
- The messages in the developer console and the log file say what came of a
  call, such as "Handled a clipboard copy" for a gadget that took in what you
  copied. Names, counts and reasons also stand as fields of their records.
  The messages are worded alike: they start with a verb in the past tense, and
  a failure starts with "Could not". Gadgets no longer write a line of their
  own when they are turned on or off, as Torchsnap records both.
- When something fails, the launcher and the settings pages say what did not
  work and why, such as "Could not change the network: no ZeroTier token is
  configured". The launcher puts the entry's title or the gadget's name in
  front.
- For gadget authors: the launcher shows the text of `Cmd::fail` behind
  `<title>:`, no longer behind `<title> failed:`. Write it as a whole sentence,
  such as "Could not copy the quote: ...".
- A copy of Torchsnap that cannot update itself downloads the new version's
  file directly: the disk image on macOS, and on Linux the AppImage or the
  tarball, whichever you run, in place of the release page.
- The update window is wider, and "Skip This Version" and "Later" stand at its
  left.

### Fixed

- A command that a gadget runs is ended as soon as it writes more than its
  limit. One that kept running after that held the gadget's call until the
  timeout.
- The review of a gadget and the gadget's page in Settings show that a gadget
  can ask you for a file to read, as the line "Can read files you choose" under
  "Files".
- When a result changes just before you press Enter and you then type, move the
  selection or point at another result, Enter runs at once. It said "Changed,
  press again" although you had chosen what is on screen.
- When the view of a gadget above the results goes away by itself while it is
  selected, Return no longer runs the first result by mistake. For a moment the
  launcher asks you to press again, as for a result that changed.
- The question before a destructive action, such as emptying the trash, stays
  open when a gadget still wants to close the launcher because of something
  you did before.
- "Clear" on the pages Frecency and Website Metadata, and the switch "Launch at
  login", take effect also when you close Settings right after the click while
  Torchsnap is busy.
- An entry, a gadget's shortcut or a button on a gadget's settings page that
  fails is written to the developer console and the log file with its reason,
  also when the window has closed by then. The console no longer says "Ran the
  entry" about an entry that failed.
- When a gadget reports an error and the launcher is already closed, or you
  have gone on to something else, the text of the error is written to the
  developer console and the log file.
- A broken gadget can no longer fill the log file with warnings about what it
  answers, such as a refused catalog.
- The developer console and the log file name the service of a gadget's call
  that failed, such as an HTTP request or an SQL statement.
- A gadget that does not start writes one error with its cause, instead of two
  or three records of one failure.
- Bangs no longer reports the import of its bundled database as done when the
  import failed.
- A gadget's error message says the error in words, such as "the request timed
  out" in the note about a failed refresh of the bang database, instead of
  showing code such as `Failed(TimedOut)`.
- Typing fast or pasting can no longer leave the launcher with results that do
  nothing on Enter, and without an inline view such as the calculator's, until
  you type again.
- A start with `TORCHSNAP_TEST_INSTANCE` but without `TORCHSNAP_PROFILE_DIR`
  is refused also while your own Torchsnap runs. It no longer hands that
  Torchsnap the launch, which opened or closed its launcher.
- The "Acknowledgements" file in Settings holds the licence texts of the emoji
  data and of the colour scales. It only named where they lie in the source
  code.
- Security: a gadget could have a program read a file that the gadget had
  written, such as a configuration file that names code to run. It worked when
  a fixed argument of its command rule held the path and a folder on the way
  had a space in its name, as Torchsnap's data folder on macOS does. It also
  worked when the path stood right behind a short option, as in
  `-c/home/ada/file`. Torchsnap refuses such a gadget.
  It also refuses one whose fixed path goes through a symbolic link that leads
  nowhere yet.
- Security: a gadget's manifest could hold a limit for a command's argument
  that Torchsnap ignored without a word. An argument marked as any text, with
  a pattern beside it, looked limited to the pattern and took everything.
  Torchsnap refuses a manifest with a key that does not belong to the kind of
  limit it stands in.
- Security: a pattern in a gadget's command rule could be written so that an
  argument had to match it only at its start or its end, and the rest of the
  argument could be anything. Torchsnap refuses a manifest with such a pattern.
- Security: a link on a gadget's settings page could pass for another address,
  as `https://apple.com@evil.example/` does, which leads to `evil.example`.
  Torchsnap refuses a gadget with such a link, as it already did for links in
  Markdown.
- A gadget that was built for a newer Torchsnap and names a system this version
  does not know is refused with the sentence that says to update Torchsnap, no
  longer with an error about the manifest's text.
- When a gadget's code cannot be compiled, the developer console and the log
  file also give the cause that the compiler named.
- Uninstalling a gadget also removes the icons that Torchsnap cached for it.
- Removing the dictionary right after a second import was started also stops
  that import. It came back once the first one was cleaned up. For gadget
  authors: `jobs::cancel` drops a start that waits for that clean-up.
- The developer console and the log file leave out the part after `?` of a URL
  also in the reason a gadget gives for a failure and in the record of a search
  that failed. That part can hold a password or a key.
- For gadget authors: after SQLite rolled a transaction back, `open_blob` and a
  read of a stored blob fail until the gadget ends the transaction, as every
  other call on the database does.
- Security: website metadata no longer reaches your computer or your network. A
  gadget with the permission `website-metadata`, or a website that redirected a
  lookup, could make Torchsnap open a page at a private address, such as the
  one of your router, and the gadget could read its title and description. A
  website could also name a favicon there. These lookups now ignore the proxy
  environment variables, as the requests of gadgets do.
- When ZeroTier stops, or refuses the token, while Torchsnap runs, a search
  about ZeroTier says so. It showed no hint until the next start of Torchsnap.
- When the statistics on a gadget's settings page cannot be shown, the developer
  console and the log file say why.
- The list behind the footer's "… N more" shows its scrollbar only under the
  pointer, as the other lists of the launcher do.
- An error that a gadget's view reports on the gadget's settings page is red, as
  errors are in the launcher. It was grey, as if it were a note.
- A gadget's settings page shows the default of a setting whose stored value has
  the wrong type. It showed such a setting as off or empty.

## [0.19.0-beta.2] - 2026-12-31

### Added

- For gadget authors: the Rust SDK makes HTTP requests shorter to write.
  `Request::put`, `patch`, `delete` and `head` stand beside `get` and `post`,
  `Request::json` sends a value as JSON, and `text()` and `json()` read the body
  of a response.
- For gadget authors: `ui::whole_view_area` in the Rust SDK makes a view take
  the launcher's whole view area, however little it holds. It is shorthand for
  a `div` with a least height of 100 %.
- Gadgets can work with content that is too large for their memory. Torchsnap
  keeps the content, called a blob, and the gadget reads it piece by piece. This
  needs no permission. In the Rust SDK it is the `blobs` module.
- Gadgets can keep large content in their own database, for example a copied
  image or a big file they read in parts. A gadget stores the content as a blob
  under a key, in the same transaction as its own rows, and reads it back piece
  by piece. It can also list its keys, for example to find content it no longer
  needs. In the Rust SDK, start with `put_blob` and `create_blob` on a
  transaction, and `open_blob` and `blob_keys` on the database handle.
- Gadgets can show pictures from their own database, in a view and in an inline
  view. A gadget does not load such a picture into its memory, and one picture
  may have up to 64 MiB. In the Rust SDK, use `ImageSource::Blob` with the key
  the picture is stored under.
- Gadgets can work with what you copy, for example to keep a clipboard
  history. Such a gadget gets everything you copy, in any app, also while the
  launcher is closed. It needs a permission of its own, and the install review
  warns you about it. Content that an app marks as secret never reaches a
  gadget. A password without that mark does.
- For gadget authors: to get the user's copies, declare
  `clipboard-watch = true` under `[permissions]` and list `Sub::clipboard()`
  among your subscriptions. Each copy then arrives as
  `GadgetEvent::ClipboardChanged`, and `clipboard_watch::waiting_changes`
  gives you its content. In a test, `testing::copy` plays a copy. Without the
  Rust SDK, use the subscription `clipboard`, the event `clipboard-changed`
  and the interface `clipboard-watch`.
- For gadget authors: the Rust SDK has the bounds of a `div`'s `aspect` as
  `ui::ASPECT`, so your code need not repeat them. An `aspect` is width over
  height and lies between 0.25 and 4, and Torchsnap refuses a tree with one
  outside that range. When you size a box from a picture, clamp the picture's
  ratio to it.
- For gadget authors: `transaction` on the database handle of the Rust SDK runs
  your closure in a database transaction. An `Ok` commits it, and an error rolls
  it back.
- For gadget authors: `SqlValue::list` of the Rust SDK passes a list to a query
  as one parameter, for example the ids of an `IN`. The statement reads it with
  `json_each`.
- For gadget authors: a picture on the clipboard names its format, so you can
  also write one as a JPEG, a WebP or another picture type your system knows,
  not only as a PNG. In the Rust SDK, `ClipItem::image` takes an
  `images::ImageFormat` beside the bytes, and `ClipFormat::Image` carries it.
- For gadget authors: your gadget can read what a picture's file says, such as
  its size, and write the picture in another format or a smaller size, for
  example as a preview. It works on a blob, so the picture need not fit the
  gadget's memory, and it needs no permission. In the Rust SDK it is the
  `images` module. In a test, `testing::answer_transform` answers a
  transformation, and `Fakes::set_image_info` says what `info` returns.
- The search of the clipboard history finds parts of words. It also finds
  copied files by their folders, and copies of HTML or RTF by the text inside.

### Changed

- The clipboard history shows a small preview of each copied picture, also of a
  photo with dozens of megapixels. It appears a moment after the copy, and
  pasting still gives the picture as you copied it. A picture in a format
  Torchsnap can't read, such as HEIC or AVIF, has no preview, and its title
  names the format.
- The clipboard history keeps a copied picture in the format its app wrote,
  such as JPEG, WebP or HEIC, and pastes it unchanged, a 16-bit or grayscale
  PNG too. Before, Torchsnap turned each picture into an 8-bit PNG on macOS and
  kept only PNG pictures on Linux. For gadget authors: such a copy arrives with
  that format in `ClipFormat::Image`, and a picture your gadget copies now
  reaches the clipboard unchanged on macOS too.
- On macOS, copied files show a file icon in the clipboard history, no longer
  the picture Finder copies with them.
- While a gadget starts, you can't change its switch in Settings. If the start
  takes longer than a second, Settings show "Starting `<name>`...". You can
  change other settings meanwhile.
- For gadget authors: turning a gadget off no longer cuts its start. A start
  runs to its end or to its time limit, and only quitting Torchsnap cuts it.
- The gadget API is 0.19. A gadget built for 0.18 no longer loads until its
  author rebuilds it with the SDK of 0.19.
- For gadget authors: one SQL query can return up to 64 MiB, before it was
  16 MiB. A single value can still be 16 MiB long. In tests,
  `Fakes::limit_sql_results` sets a smaller bound.
- Names that start with `torchsnap_blob` are reserved in a gadget's database. SQL
  that uses such a name fails, also for a table the gadget created earlier.
- A gadget's view can show larger PNGs, such as a screenshot of several screens.
  A PNG may have 16,384 pixels a side and take 256 MiB to decode. Before, one
  over 4,096 pixels a side showed a placeholder. Other formats and icons keep the
  limits of 4,096 pixels and 64 MiB.
- A gadget can no longer read Torchsnap's own files, such as the settings, the
  log or the data of another gadget, even when its file permission covers the
  folder they are in, as `${home}/**` does. Its own data and its own package
  stay readable, and so does a file you pick yourself.
- Torchsnap starts a crashed gadget again by itself. At the fourth crash within
  an hour, the gadget stays off until you click **Retry** in its box in Settings
  or start Torchsnap again. Its switch stays on. If a view of the gadget is open
  in the launcher when it crashes, the view closes and the footer says that the
  gadget stopped working.
- On Linux, the clipboard history keeps copies of up to 512 MiB. Before, it left
  out everything over 64 MiB. On some desktops, such as GNOME, it still leaves
  out content that takes longer than 12 seconds to arrive.
- On macOS, the clipboard history keeps at most 512 MiB of one copy. An app can
  offer the same copy in several formats, such as plain and formatted text, and
  a format that no longer fits is left out.
- Torchsnap overwrites what a gadget deletes from its database. Before, deleted
  content stayed readable in the database file until SQLite used the space
  again. A copy can still remain for a while, and `db.vacuum()` clears it. A
  full-text index keeps deleted words longer, unless the gadget turns on FTS5's
  `secure-delete` for it.
- A gadget can shrink its database however large it is, as `db.vacuum()` has no
  time limit any more. The exception is a call that Torchsnap waits for when you
  turn the gadget off or quit, such as `stop`. There the limit of the call still
  applies.
- A gadget can put a blob on the clipboard without reading it into its memory,
  for example a large image. In the Rust SDK, `clipboard::write` now takes a
  list of `ClipItem`s. Each one is a format of the copy, such as text or an
  image, with its content.
- When Torchsnap cannot watch the clipboard, the clipboard history still starts,
  so you can use the entries it has. The launcher says "Clipboard cannot watch
  the clipboard", and the gadget's page in Settings gives the reason. Before, the
  gadget failed to start.
- The clipboard history starts empty after the update. **What it held before
  is gone:** Torchsnap deletes the old files at the first start. It now keeps
  up to 4 GiB, and when a new copy has no room, the oldest entries go. In
  Settings it shows as a bundled gadget, with its version and its
  permissions.
- For gadget authors: the devtools console lists the effects Torchsnap drops
  after a view call under `gadget.effect`, no longer under `gadget.lane`. One
  record stands for each kind of effect and call, with the fields `effect` and
  `count`. When an action asks for two views, the second one is listed there
  too.

### Removed

- The Rust SDK's `clipboard::write_text` and `clipboard::ClipContent`. A
  `ClipItem` replaces both. To copy a plain text, call
  `clipboard::write(&[ClipItem::text(&text)], WriteMarks::default())`.

### Fixed

- When you clicked **Retry** on a gadget that had failed to start, the message
  "Retrying `<gadget>`..." could disappear before the retry had ended. It now
  stays until then.
- When you copied the selected entry again while the clipboard history was
  open, the "Copied" time beside the list stayed old. It now updates.
- When you turned a gadget on again on its page in Settings, parts of the page
  could keep saying that the gadget was not running or did not answer. The page
  now fills them in once the gadget runs.
- When you closed the app you had copied from, GNOME could put the copy back on
  the clipboard with less in it, and the clipboard history showed that as a
  second entry: the plain text of formatted text, or a picture from Firefox
  without the HTML that came with it. Neither adds an entry now. The same holds
  for copied files, whose paths GNOME offered again as text. The plain text also
  adds none when you copy formatted text and then the same words as plain text
  yourself.
- A gadget's view that showed one picture after another kept the memory of
  every picture until it closed. Torchsnap now frees a picture once the view
  no longer shows it.

## [0.19.0-beta.1] - 2026-12-30

### Added

- Gadgets can run Torchsnap's own commands: quit, open the settings, check for a
  new version and open the developer tools. The manifest names each command
  under `[permissions] app-commands`, the install review shows one line for each,
  and a command runs only after a key press or a click. In the Rust SDK they are
  the `app_commands` module.
- Gadgets can ask the computer to lock the screen, sleep, restart, shut down,
  log out, empty the trash, start the screen saver or eject a disc, as far as
  the system offers it. The manifest names each action under
  `[permissions] system-actions`, the install review shows one line for each,
  and an action starts only after a key press or a click. In the Rust SDK they
  are the `system_actions` module.
- Gadgets can read whether the computer is in dark mode and turn it on or off.
  The manifest asks for it with `[permissions] dark-mode = true`, and the
  install review shows a line for it. A gadget may do this at any time, also
  without a key press or a click. In the Rust SDK it is the `dark_mode` module.
- Gadgets can list the installed applications and the pages of the system
  settings, show their icons and open them. The manifest names each kind under
  `[permissions] launchables`, the install review shows one line for each, and
  opening needs a key press or a click. In the Rust SDK it is the
  `launchables` module.
- Settings has a button that quits Torchsnap, on the General page under About.
- On Linux, a gadget can show the icon of an installed application, which it
  names by its desktop file ID, such as `org.gnome.Nautilus.desktop`.
- On Linux, System Commands lists the commands your desktop can carry out, such
  as **Lock Screen**, **Sleep** and **Restart**. We tried it on GNOME, KDE
  Plasma, XFCE, MATE and Cinnamon.
- Gadget SDK (Rust): `Edges::symmetric(x, y)` in the UI kit, and
  `Fakes::take_messages(level)` for tests.
- Torchsnap logs when it migrates a database, with the version before and after.
  In the developer console, the records about one database share a thread, such
  as `migration:frecency` or `migration:` followed by a gadget's id.

### Changed

- A spin in a gadget's view is accepted only around a Heroicon, the only icon
  that turns. Torchsnap refuses a view that spins any other icon.
- A gadget's new catalog entries show in the open search at once, without
  another key press.
- A gadget's catalog can hold 20,000 entries, and its answer to a query 1,024
  rows. Both ended at 512 before. A list in a gadget's view still holds 512.
- On macOS, **Sleep** puts the computer to sleep with the system's `pmset`
  tool, so it needs no permission to control other apps.
- You can turn System Commands off. It is now a bundled gadget, which Settings
  lists with a switch, and its subtitles say "this computer" where they said
  "this Mac".
- App Launcher and System Settings are now bundled gadgets. **Rescan now** on
  their pages shows a spinner and then how many applications or pages it found,
  and does nothing while a scan still runs. A scan that fails shows on the
  gadget's card.
- Quit, Settings, Check for Updates and Developer Tools now come from a bundled
  gadget named Torchsnap Commands. Settings lists it as **Always on**, since you
  can't turn it off. If it crashes, **Restart** on its card starts it again.
- The button in an error box of Settings, such as **Retry** or **Restart**, has
  a border, so you can tell it from the text.
- When a system command fails, the launcher shows only the reason the system
  gave.
- The gadget API is 0.18. Gadgets built for 0.17 no longer load until they are
  rebuilt with this SDK.
- Gadget SDK (Rust): `Icon::HeroIcon`, `AssetIcon`, `AppIcon` and `DataUrl` are
  now `Hero`, `Asset`, `App` and `Data`. A website's favicon is
  `Icon::Favicon(Favicon)`, and `website_metadata::CacheEntry.favicon` is an
  `Option<Favicon>`.
- Gadget SDK (Rust): every query returns `Row`, a transaction dereferences to
  its `SqlHandle`, and a job's step gets `&Transaction<'_>`. A gadget that
  uses SQL changes its source when it moves to this SDK.
- Gadget SDK (Rust): `Gadget::query` takes `&mut self`. A gadget with a
  `query` changes its signature when it moves to this SDK.
- ZeroTier gadget: it keeps only the id and the name of a remembered network,
  and removes what else it had stored.
- Gadget template: it reads a setting where it uses it, and it no longer asks
  for the permission to open links, which it had no use for.
- A gadget's page in Settings shows everything its row on the Gadgets page
  shows: a failed start together with a reported problem, and the notes about
  slow or stuck calls. When a change waits for a restart, the page names it
  under the gadget's switch.
- The launcher shows several notices at once, each with its own **Dismiss**,
  instead of one line that counts the gadgets with a problem. From four
  notices on, the third line reads "and 2 more" and leads to the gadget
  settings. Crashed gadgets come first.
- When a name is too long for the sidebar of Settings, the whole name shows at
  once as you move the pointer over it.
- The install review says of a gadget with `open-path` that it can open any file
  and start any app. It said "open files and folders" before.
- The launcher closes at once in winter, also when it is full of snow. If you
  want to see the snow slide off first, turn on "Let full snow slide off" in
  Settings under Appearance. If you have set the switch before, it stays as you
  set it.

### Removed

- Gadget SDK (Rust): the hook `Gadget::catalog_published` with
  `CatalogOutcome`, and `StatsReply::into_rows`. The SDK writes the warning
  about a refused catalog itself.
- Gadget SDK (Rust): `sql_storage::query_one` and `query_all`, now methods of
  `SqlHandle`, and `jobs::Tx`.
- The `status` answer of the control API no longer has `target_monitor`,
  which was always `null`.
- The entry `"*"` in `[permissions.opener] schemes`. A gadget names each
  scheme it opens, and its manifest does not load with `"*"`.
- The scheme `file` in `[permissions.opener] schemes`. A gadget that opens files
  asks for `open-path` instead, which lets it open every file and start every
  application, without arguments.

### Fixed

- The `windows` method of the control API answered an empty list when
  Torchsnap did not answer in time. It now returns the error.
- A settings button that asks before it runs, such as one that deletes data,
  was drawn like any other button even when the gadget marked it destructive.
- An app's icon could stay the old one after an update.
- A gadget that panics while you type no longer stops the search. The other
  gadgets' results arrive, and the log names the gadget that failed.
- The launcher didn't tell you that a gadget had crashed while it showed a
  notice about your settings, such as a damaged settings file. It now shows
  both.
- In a masked field, such as a secret in a gadget's settings, the keys that
  delete a word now delete only the selection when there is one, as in other
  fields. They deleted everything on one side of the cursor before.
- A gadget with the id `catalog` no longer makes its own rows or the
  applications and commands disappear from the result list.
- A gadget could show a website's stored favicon without the
  `website-metadata` permission.
- In the dark theme, the Calendar gadget's days of the previous or next month
  could not be seen in the highlighted week.
- Gadget SDK (Rust): a test fails when a gadget dismisses the launcher or shows
  a message right after the user chose a file, as Torchsnap drops both there.
- For contributors: `tools/memsnap`, the script that measures how much memory
  Torchsnap uses, lost every sample when you ended it with Ctrl-C. It now writes
  them to the output file.

## [0.18.0] - 2026-12-27

Torchsnap 0.18 runs on Linux, in beta, and lets it snow in the launcher.
Gadgets answer faster, and a new Calendar gadget shows the month with its
week numbers.

Before you update:

- The clipboard history starts empty once, as it is stored in a new form.
  The old entries are deleted.
- The first start compiles every gadget once more.
- Gadgets made for Torchsnap 0.17 do not load. The bundled gadgets are
  updated with the app. A gadget from elsewhere needs a new version built
  for the gadget API 0.17.
- If you installed the ZeroTier gadget of the Torchsnap repository, uninstall
  it in Settings before you install its new version, and set it up again. It
  has a new id, and its settings and data stay with the old one.

This list covers what changed since 0.17.0. Every step in between is in the
sections of the 0.18.0 betas in
[CHANGELOG.md](https://github.com/jakobwesthoff/torchsnap/blob/main/CHANGELOG.md).

### Added

- Torchsnap for Linux, in beta, as an AppImage and a tarball, for x86_64 and
  for 64-bit ARM such as a Raspberry Pi 4 or 5. You open the launcher with a
  keyboard shortcut of your desktop, and Torchsnap tells you about new
  versions with a link to the download.
  [Installing on Linux](https://docs.torchsnap.app/start/installing-on-linux/)
  shows how to set it up.
- In winter it snows in the launcher, in December and January and in the
  southern hemisphere in June and July. Snow settles on the card and on
  Snappy, grows with every opening and while the launcher stays open, and
  slides off when the launcher closes with too much of it. On the Appearance
  page of Settings, the switch "Let it snow in the launcher" turns the snow
  off, and "Let full snow slide off" only the sliding. It never snows while
  the system reduces motion.
- The Calendar gadget shows a month with its ISO week numbers. Type `cal` and
  a space for this month with today marked; `cal 3`, `cal 2027-02`, `cal +1`
  or `cal -12` show other months. Its settings switch the names between
  English and German.
- The launcher has a "Check for Updates" command.
- `--show-launcher` on the command line shows the launcher, whether Torchsnap
  is already running or starts with it.
- In the developer console, a row with details expands to show them.
- The Developer page of Settings has a View trace switch, off by default. With
  it and the Control API on, the Control API method `view.trace` records the
  steps of a gadget view's keystrokes, the search text included.

### Changed

- A gadget view in the launcher is as tall as what it shows, up to the height
  of a full page of results, so the Calculator with one answer no longer
  leaves an empty area below.
- The launcher ranks an app, a command or another entry by its best text: a
  keyword that matches the search better than the name counts. A name still
  wins over a keyword that matches as well.
- The launcher's window has 16 points more room above Snappy. On a small
  screen the search field sits a little lower.
- Gadgets are compiled with another compiler, in a process of its own. Their
  code answers a view call 1.3 to 2.4 times faster in our measurements, and
  the compiler's memory is free again when it is done.
- On macOS a global shortcut now belongs to one app. While Torchsnap holds
  one, other apps that registered the same combination no longer get the key
  press. A combination another app holds for itself alone is now reported in
  Settings, where before it did nothing.
- When an update fails, the update window shows the reason in a red banner.
  "Copy details" still copies the full detail.
- When an entry of the clipboard history cannot be put on the clipboard, the
  view says so and the entry keeps its place.
- The Developer Tools and Software Update windows have the title bar of
  Settings and Welcome, and a scrolled Settings page no longer shows under it.
- The System Settings gadget shows "Settings" under a pane's name.
- The install review says that a gadget with the clipboard permission can "put
  text, files or images on the clipboard".
- Running the `torchsnap` binary again while Torchsnap runs toggles the
  launcher, where it used to only show it. When the running Torchsnap does not
  answer within five seconds, the second one says so and exits instead of
  replacing it.
- A crash writes `crash.log` into `~/Library/Logs/Torchsnap/`, next to the log
  file. You can delete a `crash.log` and `crash.seen` that an earlier version
  left in `~/Library/Application Support/app.torchsnap/`.
- The compiled code of gadgets lives in
  `~/Library/Caches/app.torchsnap/compile-cache/`. You can delete the
  `compile-cache` folders in
  `~/Library/Application Support/app.torchsnap/gadget-home/<gadget>/`.
- The gadgets of Torchsnap have new ids that start with `app-torchsnap-`. The
  first start moves the settings, data and usage history of the bundled and
  built-in gadgets to the new ids.

### Fixed

- A notice with no results under it, such as "2 gadgets failed to start", no
  longer draws a line past the card's rounded corners.
- A gadget that is turned off and on again compiles again when its compiled
  file went missing in between, instead of failing until Torchsnap restarts.
- The list behind the footer's "… N more" shows all its hints when the
  launcher holds a single row.
- A text limited to one line shows whole when its row has room for it, instead
  of ending in an ellipsis a few characters early.
- A name that writes an accent as a separate mark, such as `Café` with the
  accent after the `e`, lights up the letters the search matched.
- The launcher fades out after an action too, instead of vanishing at once.
- While the system reduces motion, the launcher's window is removed after an
  action instead of staying behind.
- The app icon no longer shows thin dark lines where two colours of the owl
  meet.
- The calculator shows very large and very small results with their whole
  exponent. `10^20` read `1.000000e2` instead of `1e20`.
- `asinh`, `acosh`, `atanh`, `exp2` and `hypot` show their result in the
  launcher without the `=` in front, like the calculator's other functions.
- A dictionary imported while the old one was still being removed is no longer
  deleted along with it, and the Dictionary no longer shows "Downloading"
  after a download has ended when its database could not be written.
- When a URL cannot be opened, the launcher shows the reason in plain words.
- When a gadget is turned off and on in Settings and fails again, the launcher
  shows its notice again, also after the last one was dismissed.
- The page of a gadget that is removed on restart no longer offers Retry when
  the gadget failed to start.
- The launcher's busy bar shows whenever a gadget's view is slow to answer.
- Escape together with Shift, Cmd or another modifier no longer discards the
  text typed into a field in Settings.
- The clipboard history no longer mixes the formats of two copies made right
  after each other into one entry.
- Turning off the Control API disconnects the clients that are connected.

### Security

- Gadgets run on wasmtime 52.0.1, with fixes for security issues where a
  gadget could crash Torchsnap or corrupt its memory.
- The bundled SQLite is 3.54.1, which no longer hands out stale bytes of the
  app's memory when it opens a crafted database with its `-wal` file
  (CVE-2026-119375, RUSTSEC-2026-0459).
- A gadget opens links and files and writes to the clipboard only within 30
  seconds of something you did, such as an action on a row or a shortcut.
- The folders, paths and fixed values in a gadget's command rules cannot point
  into Torchsnap's cache and log folders, as before into its data folder.

### For gadget authors and scripts

- The gadget API is 0.17; Torchsnap 0.17 shipped 0.14. Set `api = "0.17"` and
  build the gadget again.
- `cargo torchsnap build` builds a gadget and stamps its manifest, and
  `cargo torchsnap bundle` packs it into `<dir>.torchsnap`. `cargo torchsnap
  bundle --no-build` replaces `cargo torchsnap pack`.
- The template gadget is `gadgets/com-example-template/`.
- `open_url`, `open_path`, `reveal_path` and writing to the clipboard need a
  user action in the last 30 seconds. The time counts from the action also in
  a task it started. Without one the call fails with `Denied` and the text
  "needs a user action".
- `clipboard::write` puts several formats of one copy on the clipboard: text,
  HTML, RTF, files and a PNG image. Its marks `own_write` and `concealed` keep
  the copy out of the clipboard history. `Fakes::clipboard_writes` returns the
  writes with their formats and marks.
- With the newer SQLite, a column `DEFAULT` that calls a function a gadget may
  not call fails the `CREATE TABLE` with "not authorized to use function", not
  only the insert that uses it. A trigger nested too deep fails with "triggers
  nested too deep".
- `subscriptions` of a gadget and of a view returns `Vec<Sub<Msg>>`.
  `Sub::batch` and `Sub::none` are gone.
- `[gadget] platforms` in the manifest names the systems a gadget runs on,
  `"macos"` and `"linux"`. Without it the gadget runs everywhere.
- `time::local_now()` gives the host's time with the offset of the user's time
  zone. Tests set it with `Fakes::set_local_now`.
- `ui::Column` has the option `fill`, which takes the free height of its
  parent. A `Column` written out field by field needs it too.
- A gadget's view asks for the launcher's full height by setting its root's
  least height to 100 %.
- `ui::Matcher::score` scores every text after the first one point below the
  same match on the first text.
- Behind a search prefix, the launcher lists rows of equal score in the order
  the gadget answered with, and a selection the user moved stays on its row
  when a refresh puts rows above it.
- A `path-under` argument of a command reaches the program as its canonical
  path. A command rule cannot name programs that open other programs, such as
  `kde-open` or `gtk-launch`, and cannot declare variables that load code into
  a program, such as `GTK_MODULES` or `QT_PLUGIN_PATH`.
- The control socket is
  `~/Library/Application Support/app.torchsnap/run/control.sock`.
- The Control API's `window.open` answers once the window is shown. A window
  closed before it existed answers `-1`, a launcher whose show was refused
  `-3`, and the developer console answers `-1` while it is off.

## [0.18.0-beta.3] - 2026-12-23

### Added

- The Developer page of Settings has a Control API section that holds the
  Control API switch and a new View trace switch, off by default. The
  Control API method `view.trace` records the steps of a gadget view's
  keystrokes, the search text included, only while both switches are on,
  and answers error `-1` while View trace is off. The View trace switch is
  greyed out while the Control API is off and keeps its value. A test
  instance (`TORCHSNAP_TEST_INSTANCE`) turns it on.
- The clipboard history runs on Linux and is on by default, as on macOS.
  It records text, HTML, RTF, files and images from every app, on X11 and
  on Wayland. A copy that a password manager such as KeePassXC marks as
  secret stays out. Clipman on XFCE can bring such a password back without
  the mark, and so can GNOME when the password manager crashes; the
  history then records it. Turn the Clipboard gadget off in Settings if
  you don't want a history.
- On Linux, a keyboard shortcut of the desktop can trigger a gadget's
  shortcut: `torchsnap --trigger <gadget id>/<shortcut id>`, such as
  `torchsnap --trigger app-torchsnap-clipboard-manager/open-clipboard`
  for the clipboard history. The gadget's page in Settings shows the
  command and copies it.
- On Linux, content copied from Torchsnap stays available after
  Torchsnap quits, where the desktop has a clipboard manager that takes
  it over.
- For gadget authors: `clipboard::write` puts several formats of one copy
  on the clipboard: text, HTML, RTF, files and a PNG image. Its marks
  `own_write` and `concealed` keep the copy out of the clipboard history.
  `clipboard::write_text` works as before.

### Changed

- For gadget authors: the gadget API is at 0.17. A gadget built for 0.16
  does not load: set `api = "0.17"` and build it again with
  `cargo torchsnap build`.
- For gadget authors: `Fakes::clipboard_writes` of the SDK's `testing`
  module returns the writes with their formats and marks, not only texts.
- The gadgets of Torchsnap have new ids that start with
  `app-torchsnap-`: `calculator` is now `app-torchsnap-calculator`, and
  the same goes for the other bundled gadgets, the gadgets built into
  the app and the gadgets of the repository. The application launcher is
  `app-torchsnap-launcher`. The first start of this version moves each
  gadget's settings, data and usage history to its new id. A gadget you
  install may not use one of the old ids.
- ZeroTier is now `app-torchsnap-zerotier`, and its settings and data
  stay with the old `zerotier` gadget. Uninstall the old ZeroTier gadget
  in Settings first, as the new one may not take its name while it is
  installed. Then build the new one with
  `just bundle-gadget app-torchsnap-zerotier`, install it and set it up
  again.
- For gadget authors: the template gadget is
  `gadgets/com-example-template/`, with the id `com-example-template`.
- The Control API answers `window.open` of the developer console while
  the console is off with error `-1` instead of `-3`, the same code
  `view.trace` answers while View trace is off.
- For gadget authors: `cargo torchsnap build` builds the gadget's
  component and stamps its manifest without packing an archive.
  `cargo torchsnap bundle` builds the gadget and packs it into
  `<dir>.torchsnap`, and `cargo torchsnap bundle --no-build` packs a
  gadget that is built already, in place of `cargo torchsnap pack`.
- The launcher ranks an app, a command or another catalog entry by its
  best text: a keyword that matches the search better than the name
  counts, where it used to count only after the name. A name still wins
  over a keyword that matches as well, so `term` lists Terminal before
  the apps with the keyword "terminal". Catalog entries and the rows of
  a gadget's own search are now ranked by the same matcher.
- For gadget authors: `ui::Matcher::score` scores every text after the
  first one point below the same match on the first text, so an item
  whose name holds the query ranks before one that holds it in another
  text.
- For gadget authors: `subscriptions` of a gadget and of a view returns
  `Vec<Sub<Msg>>`, one `Sub` per subscription. `Sub::batch` and
  `Sub::none` are gone: several subscriptions are several entries of the
  list, and an empty list listens to nothing. `Sub::every`, `.exactly()`,
  `.soon_after_start()`, `Sub::selection` and `Sub::setting` build one
  `Sub` as before.
- The install review says that a gadget with the clipboard permission can
  "put text, files or images on the clipboard".
- The clipboard history starts empty once after the update, as it is
  stored in a new form. The old entries are deleted.
- When an entry of the clipboard history cannot be put on the clipboard,
  the view says so and the entry keeps its place. Before, only the log
  said it.

### Fixed

- In the launcher, a name that writes an accent as a separate mark, such
  as `Café` with the accent after the `e`, lights up the letters the
  search matched. It used to light up too few of them, or letters
  further on.
- The app icon no longer shows thin dark lines where two colours of the
  owl meet, on macOS and Linux and in the gadget document icon.
- For gadget authors: behind a search prefix, the launcher lists rows of
  equal score in the order the gadget answered with, also after a
  refresh. It sorted them by entry id. A selection the user moved stays
  on its row when a refresh puts rows above it.
- On Linux, copying from a gadget works, such as an emoji or a result of
  the calculator. It failed with an error before.
- Turning off the Control API disconnects the clients that are connected.
  A connected client could go on sending commands before.
- The clipboard history no longer mixes the formats of two copies made
  right after each other into one entry.

## [0.18.0-beta.2] - 2026-12-11

### Added

- For gadget authors: the manifest key `[gadget] platforms`, a list of
  `"macos"` and `"linux"`, names the systems a gadget runs on. Without it
  the gadget runs everywhere. On another system the gadget does not load,
  Settings do not list it and the install review refuses it with "This
  gadget runs on macOS only.". An empty list or an unknown value fails the
  manifest load.
- `--show-launcher` on the command line shows the launcher, whether
  Torchsnap is already running or starts with it. When the welcome is
  due at that start, the welcome opens instead.
- The launcher has a "Check for Updates" command that starts the same check
  as the menu item and shows the update window.
- For gadget authors: command rules work on Linux. The program gets the
  variables of the desktop session (`DISPLAY`, `WAYLAND_DISPLAY`,
  `XAUTHORITY`, `DBUS_SESSION_BUS_ADDRESS`, `XDG_RUNTIME_DIR`) next to the
  locale, so `notify-send` can show a notification. A bare `binary` is
  looked up on `/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/snap/bin:/var/lib/flatpak/exports/bin:/home/linuxbrew/.linuxbrew/bin`,
  then `.local/bin` and `.local/share/flatpak/exports/bin` in the home
  folder. The folders of a call lie in Torchsnap's run directory
  instead of `/tmp`.
- Torchsnap for Linux is released as an AppImage and a tarball for x86_64.
  The tarball has `install.sh` and `uninstall.sh`, which install into
  `~/.local` without root, with a launcher entry, the app icon and the
  `.torchsnap` file type. The AppImage registers nothing on the system.
  Neither bundles system libraries.
- The update feed has a `linux-x86_64` entry, so Linux apps are told of a
  new version with a link to its release page.

### Changed

- For gadget authors: the gadget API is at 0.16. A gadget built for 0.15
  does not load: set `api = "0.16"` and build it again with
  `cargo torchsnap build`.
- For gadget authors: folders, paths and fixed values in a command rule
  cannot point into Torchsnap's cache folder
  (`~/Library/Caches/app.torchsnap`) or log folder
  (`~/Library/Logs/Torchsnap`) either, as before into its data folder,
  and a program cannot run in or be handed a folder that lies in or
  contains one of them. The install review refuses a gadget whose rules
  do, and such a gadget that is already installed no longer loads. The
  error names the folder.
- For gadget authors: on macOS and Linux a command rule cannot name
  `kde-open`, `kde-open5`, `gnome-open`, `exo-open`, `gtk-launch`,
  `mimeopen` or `handlr` as its `binary`, as it cannot name `open`,
  `xdg-open` or `start`. It cannot declare `GTK_MODULES`, `GTK3_MODULES`,
  `GTK_PATH`, `GIO_EXTRA_MODULES`, `GIO_MODULE_DIR`, `QT_PLUGIN_PATH`,
  `QT_QPA_PLATFORM_PLUGIN_PATH`, `GST_PLUGIN_PATH`,
  `GST_PLUGIN_SYSTEM_PATH`, `GCONV_PATH`, `OPENSSL_CONF`,
  `OPENSSL_ENGINES`, `OPENSSL_MODULES`, `DISPLAY`, `WAYLAND_DISPLAY`,
  `XAUTHORITY`, `DBUS_SESSION_BUS_ADDRESS` or `XDG_RUNTIME_DIR` either.
  The manifest of a gadget that does fails to load.
- For gadget authors: a `path-under` argument of a command reaches the
  program as its canonical path, as a `path-under` environment value
  already did.
- The Developer Tools and Software Update windows have the title bar of
  Settings and Welcome: the window's content runs up to the top edge, and
  the title sits in the middle of a bar that Torchsnap draws.
- A scrolled Settings page no longer shows under the title bar.
- Running the `torchsnap` binary again while Torchsnap runs toggles the
  launcher as the global shortcut does, where it used to only show it. A
  first start without arguments still shows nothing.
- The control socket moved to
  `~/Library/Application Support/app.torchsnap/run/control.sock`, next to
  the socket that hands a second start to the running Torchsnap. A test
  profile keeps both in `<profile>/run/`. When a path there is too long
  for a socket, as for a user name of more than 36 bytes, Torchsnap does
  not start and says why on stderr, where it used to move the sockets to
  a temporary directory.
- A second start no longer replaces a running Torchsnap that does not
  answer within five seconds. It says on stderr that it cannot reach the
  running one and exits, so two instances never share a profile.
- A crash writes `crash.log` into `~/Library/Logs/Torchsnap/`, next to
  the log file. A `crash.log` and a `crash.seen` that an earlier version
  left in `~/Library/Application Support/app.torchsnap/` are no longer
  read, and you can delete them.
- The compiled code of gadgets lives in
  `~/Library/Caches/app.torchsnap/compile-cache/`, so after the update
  Torchsnap compiles each gadget once more. The `compile-cache` folders
  an earlier version left in
  `~/Library/Application Support/app.torchsnap/gadget-home/<gadget>/` are
  no longer used, and you can delete them.
- The System Settings gadget is described in Settings as "Search and
  open the system's settings pages", and its results show "Settings"
  under the pane's name, where they showed "System Settings".

## [0.18.0-beta.1] - 2026-12-10

### Added

- In the developer console, a row with details (the stack of an error or
  warning, a request) expands to show them. Click a chip at the end of the
  row, or press Enter on the selected row, to see each detail's name and
  text under the row, and again to hide them.
- The Calendar gadget shows a month with its ISO week numbers. Type `cal`
  and a space for this month with today marked; `cal 3`, `cal 2027-02`,
  `cal +1` or `cal -12` show other months. Its settings switch the names
  between English and German.
- For gadget authors: `time::local_now()` (`local-now` in the WIT's
  `platform`) gives the host's time with the offset of the user's time
  zone from UTC, so a gadget can tell the local date. It needs no
  permission, so every gadget can learn the UTC offset. Tests set it with
  `Fakes::set_local_now`.
- For gadget authors: `ui::Column` has the option `fill`. A column with
  `fill: true` takes the free height of its parent and may get shorter
  than its content, so a list or grid in it gets the room the other
  children leave. As a view's root it takes the view's height. A
  `Column` written out field by field now needs `fill` too.

### Changed

- For gadget authors: the gadget API is at 0.15. A gadget built for 0.14
  does not load: set `api = "0.15"` and build it again with
  `cargo torchsnap build`.
- A gadget view in the launcher is as tall as what it shows, up to the
  height of a full page of results, and the launcher shrinks with it: the
  Calculator with one answer or the Emoji Picker with a few matches no
  longer leaves an empty area below. While a view opens, the launcher
  shows one placeholder row instead of a full page. Clipboard History
  keeps the full height, as does the Dictionary while it shows hits and
  a view while a dialog is open over it.
  A gadget's view asks for the full height by setting its root's least
  height to 100 %.
- When an update fails, the update window shows the reason in a red error
  banner instead of a grey box. "Copy details" still copies the full
  detail.
- A copy button with a label, such as "Copy details" in the update
  window or "Copy release notes", shows a clipboard icon before the label.
  The icon turns into a check mark while the button says the text was
  copied.
- For the control channel: `window.open` answers once the window is
  shown, also for the launcher. A window closed before it existed answers
  `-1`, a launcher whose show was refused `-3`.
- GPUI comes as release 0.3.0 from crates.io instead of Zed's main branch
  of 2026-12-04.
- Gadgets compile in a process of their own, `torchsnap-helper-compile`,
  which ends when the compile is done, so the compiler's memory goes with
  it. At most four gadgets compile at once. A compile that crashes or
  takes longer than 120 seconds fails that gadget's start and names the
  reason. Without its compiler process, Torchsnap shows each gadget that
  needs a compile as one that could not be compiled and asks for a
  reinstall.
- Gadgets are compiled with Cranelift instead of Winch. Their code
  answers a view call 1.3 to 2.4 times faster in our measurements, and
  the compiler's higher peak memory stays in the compile process. The
  first start after the update compiles every gadget once more.

### Fixed

- A notice with no results under it, such as "2 gadgets failed to start",
  no longer draws a straight line along the card's bottom edge that
  sticks out past its rounded corners.
- A gadget that is turned off and on again compiles again when its
  compiled file went missing in between, instead of failing to start until
  Torchsnap restarts. A gadget under development whose WASM was rebuilt in
  between starts with the new build.
- The list behind the footer's "… N more" shows all its hints when the
  launcher holds a single row. It was kept inside the launcher and
  scrolled in a box too short for its hints; it may now reach past the
  launcher's edge.
- A text limited to one line, such as a title before a spacer in a
  gadget's view, shows whole when its row has room for it. It ended in an
  ellipsis a few characters early when the row gave it exactly its own
  width.
- The sandbox that runs gadgets is on wasmtime 51.0.1, which fixes
  security issues where a gadget could crash Torchsnap or corrupt its
  memory. Each gadget compiles once more after the update.

## [0.17.0] - 2026-12-09

Torchsnap 0.17 brings a new engine. The launcher and every other window
are now native, drawn with GPUI instead of a web view, and gadgets show
their views through Torchsnap instead of their own web pages. Torchsnap
needs about a quarter of the memory 0.16 did. Your settings, gadgets and
their data come along.

Before you update:

- Torchsnap now needs macOS 12.0 or newer, on Apple silicon as before. A
  Mac with an older macOS is not offered the update; the update window
  says which macOS it needs.
- Gadgets made for Torchsnap 0.16 do not load. The bundled gadgets are
  updated with the app. A gadget from elsewhere needs a new version built
  for the gadget API 0.14; Settings names each gadget it could not load.
- Settings carry over, but some of their names change in the file. Once
  0.17 has saved its settings, 0.16 no longer finds those settings in the
  file.
- There is no theme choice any more. The windows follow the system's light
  or dark appearance.

If something goes wrong, please open an issue at
<https://github.com/jakobwesthoff/torchsnap/issues> and attach the log
file, `~/Library/Logs/Torchsnap/torchsnap.log`, and, if Torchsnap
crashed, `crash.log` from
`~/Library/Application Support/app.torchsnap/`. Both stay on your Mac
until you send them.

This list covers what changed since 0.16.0. Every step in between is in
the sections of the 0.17.0 betas in
[CHANGELOG.md](https://github.com/jakobwesthoff/torchsnap/blob/main/CHANGELOG.md).

### Added

- The Dictionary gadget looks up German and English words in the Ding word
  list of TU Chemnitz. Type `dict` and a word, and Enter copies a
  translation. Download the word list or import your own in the gadget's
  settings.
- Settings, General, "Show in Dock" makes Torchsnap a regular app with a
  Dock icon, a Cmd+Tab entry and a menu bar. It is off by default.
- Settings, General, "Confirm destructive actions" makes the launcher ask
  before Restart, Shut Down, Log Out, Empty Trash and what a gadget marks
  as destructive. It is off by default.
- Settings, General, "Escape key" picks what Escape does in the search
  field: clear it (the default), step back through what you typed, or
  close the launcher.
- Settings, General has an About section with the acknowledgements of
  the fonts, icons and libraries Torchsnap ships.
- The App Launcher and System Settings gadgets have a "Rescan now" button,
  so an app installed a minute ago shows up at once.
- A gadget whose code crashes is turned off, and the launcher and Settings
  say so. Gadgets that fail to start are named in a notice under the
  search field.
- A gadget's page in Settings lists the prefixes it answers to.
- Release builds write warnings and errors to
  `~/Library/Logs/Torchsnap/torchsnap.log`, also while the developer
  console is off. Settings has a Developer page that sets how much goes
  into the file and holds the Control API and developer console switches.
- A crash writes `crash.log` into the app data folder. The file never
  leaves the Mac.
- Every window can be used with the keyboard. Tab moves between the
  launcher's search field and the buttons of a notice, and the arrow keys
  move through the settings sidebar.
- Screen readers get names, roles and states for the controls and text of
  every window. Nobody has walked the windows with VoiceOver yet, so this
  is best effort.

### Changed

- The Calculator shows the answer to math typed without a prefix in a
  frame above the results, and `=` opens it with the history of your
  calculations, which narrows as you type.
- Clipboard History opens in the launcher with Cmd+Shift+V: the history
  beside a preview of the selected entry. Enter copies an entry back,
  Cmd+Backspace removes it, and typing narrows the list.
- The Emoji Picker shows the emoji behind `:` as a grid, with the ones you
  use most first.
- Open URL shows the row of a new domain as soon as its lookup answers,
  and ranks each domain by how often and how recently you opened it.
- Settings, Appearance has one choice, Show Snappy: Off, Full or Sidekick.
  The launcher picks its mascot when it opens, so a seasonal costume
  matches the time you open it.
- The launcher's footer keeps its hints on one line; hints that do not fit
  open from "… N more". The launcher keeps one size while it is open, so
  it does not jump while you type.
- The shortcut recorder takes a combination when you press it, as the
  shortcut fields of System Settings do.
- Every window uses the Inter font, which Torchsnap ships.
- Torchsnap updates itself with its own updater. It reads the same feed
  and checks the same signature. An update replaces the app in one step
  and no longer asks for an administrator password; where it cannot, the
  update window offers the download. The release notes stay visible while
  the update downloads and installs.
- In the launcher, scrollbars show only while the pointer is over them.
- `settings.json` uses snake_case keys and is readable by its owner only.
  A file from 0.16 is converted when it is read.

### Removed

- The Theme choice; the windows follow the system's appearance.
- The Undo button on the Gadgets page. An install, update or uninstall
  takes effect after a restart; installing the old archive again reverts
  an update or an uninstall.
- The developer console's tree view; it lists one row per record.

### Security

- Gadgets run on wasmtime 51, with the fixes for the wasmtime advisories
  published after 49.0.5.
- A gadget's HTTP requests can no longer reach this Mac or the local
  network, unless its manifest names that address or lists the name under
  `local-network`. A redirect to an origin the manifest does not list
  fails.
- A gadget can no longer make Torchsnap read files from the disk through an
  icon or picture, and a gadget icon can no longer tie up the app.

### For gadget authors and scripts

- The gadget API is 0.14 (`torchsnap:gadget@0.14.0`); 0.16 shipped 0.2.0.
  A manifest must name it with `api = "0.14"`, and a gadget is built again
  with the 0.14 SDK.
- A gadget draws its views as a tree of layout primitives that Torchsnap
  renders: lists, grids, list with detail, groups, code, markdown,
  pictures and inline views above the search results. The TypeScript SDK
  and the `frontend/` folders are gone; `[frontend]` tables in a manifest
  are ignored.
- A gadget declares its settings page in the manifest, and Torchsnap draws
  it.
- New services: a file picker (`filesystem::pick_file`), reading a file in
  parts (`open_read`), batched SQL statements and transactions, and a job
  helper for long work in the SDK.
- Calls, commands, HTTP requests and SQL run under limits of time and
  memory, and a call that runs past its limit stops the gadget.
- A gadget's `println!` and `eprintln!` lines appear in the developer
  console as its records.
- A copy of the template gadget builds outside the Torchsnap repository,
  with the SDK taken by git at the release tag.
- The Control API answers with snake_case keys, and its socket takes
  connections from the same user only.
- `docs.torchsnap.app` describes the API, the manifest and the SDK.

## [0.17.0-beta.5] - 2026-12-08

### Added

- The control API has a `view.trace` method that returns the steps a
  gadget view's round trip took after a cursor: the text change, the
  query sent to the gadget, its reply, the tree the launcher took and the
  frame that laid it out, each stamped on the app's monotonic clock. The
  app records them only while the control channel is on. `tools/bench-view`
  types a query in a test instance and prints the time of each interval.

### Changed

- While a gadget view works on what you typed, the launcher shows a thin
  bar below the search field with a short segment running across it,
  instead of a thick pulsing bar. With Reduce Motion on, the bar is full
  and still.
- The Emoji Picker lights the typed letters in an emoji's name, in the line
  under the grid, whenever the name holds them, also when a shortcode found
  the emoji. An emoji whose tag holds the typed word ranks as high as one
  whose name holds it.
- For gadget authors: a gadget searches its own items with
  `ui::Matcher::new(query)`. `matcher.rank(items, |item|
  matcher.score(&texts))` returns the kept items best first as
  `ui::Hit { index, score }`, `score` matches each text on its own and
  then all of them joined, and `matcher.highlights(shown)` lights the
  exact string a row draws. Rows are built and lit only for the hits that
  show.

### Removed

- For gadget authors: `ui::rank`, `ui::filter_list`, `ui::filter_items`,
  `Filtered`, `FilteredSection`, `FilteredItem`, `ui::MatchFields` and
  `ui::Fields`. `ui::Matcher` replaces them; a list with sections ranks
  each section's range on its own.

### Fixed

- The scroll bar of the Settings page, shown always on a Mac set to show
  scroll bars, starts below the title bar and ends above the window's
  rounded bottom corners instead of running into both.
- Gadget lists and views answer much faster again while typing, for
  example the Emoji Picker, which had become sluggish in the 0.17 betas.

## [0.17.0-beta.4] - 2026-12-07

### Added

- The Dictionary gadget looks up German and English words in the Ding
  word list of TU Chemnitz. Type `dict` and a word to see the matching
  entries with their forms, phrases and examples, and copy a translation
  with Enter. The word list is not part of the app: download it or import
  a file you have in the gadget's settings. The import runs in the
  background, and a newer list replaces the old one only when it is ready.
- A gadget can ask the user for a file (`filesystem::pick_file`, with
  `[permissions.filesystem] pick = true`). The host opens the system's file
  panel, checks the extension of the pick and gives the gadget a reader for
  exactly that file, without copying it. The gadget keeps running while the
  panel is open.
- A gadget that answers only through its prefixes and views can leave the
  search without a prefix with `[query] root = false` in its manifest, so
  the launcher does not ask it on every keystroke.
- Gadgets can run one INSERT, UPDATE, DELETE or REPLACE statement for many
  rows in one call (`execute_batch`), and hold a transaction that the host
  rolls back when the gadget drops it, also when the task that held it is
  cancelled or replaced.
- Gadgets can read a file in parts, at any offset, which also takes files
  larger than the 16 MiB a whole read allows (`open_read`).
- The gadget SDK has a job helper for long work (`jobs`). A job runs in
  chunks of a time slice with a pause between them, commits a checkpoint
  with each chunk, can be cancelled with a clean-up, continues after the
  gadget was turned off and shows its progress in the gadget's own views.

### Changed

- The gadget API is 0.13. Gadgets built for 0.12 do not load until they
  are built again with `api = "0.13"` and the 0.13 SDK.
- The link of a note on a gadget's settings page is drawn as a link, in the
  accent colour, underlined and with an icon that leaves the window.

### Fixed

- The launcher footer names the actions of a gadget's empty state when
  that is all its view shows.
- The first start no longer holds on to the memory of every app icon it
  draws. Ten seconds after the first start Torchsnap uses about 30 MB
  less than before.

## [0.17.0-beta.3] - 2026-12-05

### Added

- Settings, General has a "Show in Dock" switch, off by default. On,
  Torchsnap is a regular app with a Dock icon, a Cmd+Tab entry and a menu
  bar (Torchsnap, Launcher, Edit and Window menus, with About, Settings,
  Check for Updates, Hide and Quit). It applies at once, without a
  restart. The Dock icon's menu offers Open Launcher, Settings and, while
  the developer console is on, Developer Tools. While no Torchsnap window
  is visible, a click on the Dock icon shows the launcher. The launcher
  also shows while Torchsnap is hidden (Cmd+H, or another app's Hide
  Others).
- Settings, General, "Confirm destructive actions" makes the launcher ask
  before it runs an action that cannot be undone: Restart, Shut Down, Log
  Out and Empty Trash, and what a gadget marks so in its view or its
  result rows. It is off by default, and then such an action runs at once.
  The question, such as "Empty Trash?" or "Delete: Trip ideas?", opens
  over the whole launcher beside a warning icon, with focus on the
  action's button, which the focus ring surrounds: Return or
  Space presses the focused button, Tab and the arrows move between it
  and Cancel, and Escape cancels. Holding down the key that asked does
  not answer.
- Settings, General, "Escape key" picks what Escape does in the
  launcher's search field. "Clear", the default, empties the field, a
  prefix such as `:` or `=` included, and the next Escape closes the
  launcher. "Step back" removes what was typed after a prefix, then the
  prefix, then closes. "Close" closes the launcher at once. The text under
  the choice explains it with an example. In a view opened from a result
  or from another view, Escape on an empty field goes back one level,
  except under "Close".
- Settings, General has an About section with an "Acknowledgements" row
  and an "Open" button. It opens `ACKNOWLEDGEMENTS.txt` in the default
  text viewer, one file in `Contents/Resources` that joins the
  third-party notices, the Inter, Geist Mono and Heroicons licences and the licence
  texts of the Rust crates. A debug build outside a bundle opens the
  checkout's `THIRD-PARTY-NOTICES`, and a release binary outside a bundle
  leaves the section out.
- Settings, General shows the Snappy emblem at the build line. The
  emblem is the link to torchsnap.app: on hover and on keyboard focus the
  owl rises and the address shows beside it. With Reduce motion on, the
  owl stays still.
- The app bundle ships the licence texts of the Rust crates linked into
  the app and compiled into the bundled gadgets as
  `Contents/Resources/licenses/Rust-crates.txt`. `just bundle` collects
  them with cargo-about (`just install-cargo-about`) and fails on a
  licence outside the allow-list in `packaging/licences/about.toml`. The
  bundle also carries `THIRD-PARTY-NOTICES` in `Contents/Resources`, with
  the notices for the text field, the emoji data and the other code and
  data the app ships.
- The settings pages of the App Launcher and System Settings gadgets have
  a "Rescan now" button. It looks for new and removed applications or
  settings panes at once and says how many it found, so an app installed
  a minute ago shows up in the search without waiting for the next
  background refresh or a restart.
- A gadget whose code crashes is turned off: its switch in Settings goes
  off and stays off after a restart, and the launcher shows
  "<gadget> crashed and was turned off" until it is dismissed. Settings
  show "<gadget> crashed and was turned off. Details in the log file."
  under the off switch and on the gadget's page until the gadget is turned
  on again, which starts it with a fresh instance, or Torchsnap restarts.
  The crash is written to the developer console with its backtrace.
- A gadget can report a problem. Settings show it under the gadget's
  switch until the gadget clears it, is turned off, crashes or starts
  again.
- A gadget's page in Settings lists the search prefixes the gadget answers
  to, and under "View prefixes" the prefixes that open one of its views,
  each with the view it opens. A prefix that another gadget owns is listed
  with that gadget's name: a gadget that ships with Torchsnap owns it, else
  the one that started first, and the other gadget keeps its other
  prefixes.
- The launcher shows a notice under the search row when gadgets that are
  turned on failed to start, with buttons to open the Gadgets settings page
  or dismiss it until another gadget fails. Gadgets the loader skips (an
  archive or folder that cannot be opened, a component that cannot be
  compiled, or a gadget the host cannot register) are named in the notice
  and on the Gadgets settings page as "<name> could not be loaded:
  <reason>".
- A gadget whose name has control or invisible characters, is longer than
  40 characters, or looks like "Torchsnap", a native gadget or a bundled
  gadget (also with look-alike letters from other scripts) is not loaded,
  and Settings names the reason. An install whose name looks like the name
  of a gadget that is already installed is refused in the review.
- The install review and the gadget cards show how long a program a
  gadget may run, how much output it may keep and how much input it may
  be given, when the gadget's rule limits them. A card lists a program's
  folder and variables as the review does. An update that raises one of
  these limits lists the program as new.
- A gadget can list origins under `[permissions.http] local-network`, such
  as `http://nas.lan:8123`; their names may then resolve to addresses on
  the local network (a NAS, a `.local` name, a tailnet name). Each entry
  must also be in `origins`. The install review and the gadget's card
  show each as "on your local network", marked as a warning. They mark
  an HTTP origin that names `localhost` or a private IP address as a
  warning too and say where it points: "on this Mac" for `localhost` and
  loopback addresses, "on your local network" for other private addresses.
- Gadgets can ask for the `inline-view` permission, which lets a gadget
  answer a search with a view above the results without being named. The
  install review and the gadget's card list it under "Shows content in
  the launcher".
- A gadget's manifest can name the size its database may grow to,
  `[storage.sql] max-size = "512 MiB"`, up to 4 GiB; without it the bound
  stays 256 MiB. The install review shows a larger bound, and an update
  that raises it asks again. A value past 4 GiB is held to 4 GiB with a
  warning in the gadget's console. When an update lowers the bound below
  the database's size, the gadget keeps its data and its console says why
  writes fail.
- A gadget's SQL statement that ran past its time limit and still runs
  shows on the gadget's card in Settings until it ends, also while the
  gadget is off. The gadget's console says when it was given up and when
  it ended.
- Release builds write warnings and errors to
  `~/Library/Logs/Torchsnap/torchsnap.log`, also while the developer
  console is off. The file is created at the first record, is rotated at
  5 MiB, and Console.app lists it. Ten files stay: `torchsnap.log`, the
  newest finished file `torchsnap.log.1` as plain text, and
  `torchsnap.log.2.gz` to `torchsnap.log.9.gz`, gzip-compressed. A debug
  build writes no log file; it writes gadget log records of level info and
  above to stderr as `torchsnap WARN gadget:<id>: <message>`, also while the
  developer console is off.
- Settings has a Developer page, last in the sidebar's fixed pages. It sets
  the most verbose level `torchsnap.log` records (off, error, warn, info,
  debug or trace, warn by default), shows the log file's path with a
  "Show in Finder" button, and holds the Control API and Developer console
  switches. "Off" writes nothing to the file and does not create it; a file
  that exists stays. A change of the level takes effect at once, and a
  dependency's records go into the file at warn or the chosen level,
  whichever is stricter. A debug build's page says it writes no log file
  and the button is off. These switches were in the Advanced section of
  General, which is gone.
- Every line of `torchsnap.log` is one line: a message, a field and a `log`
  record are cut to 4 KiB (1 KiB for a gadget's own lines and for the
  host's records of its capability calls), and control characters are
  escaped. A line carries what the developer console shows for the
  record: its fields as ` key=value`, its duration as ` duration=12.4ms`,
  then its stack. The line of an error or a warning of Torchsnap's own code
  ends with the stack of the code that logged it (`stack=` with the frames
  joined by ` | `, at most 40 frames and 8 KiB); the file takes at most
  960 KiB of error stacks and 320 KiB of warning stacks per 60 s, and the
  line of a panic carries its stack the same way. Gadgets' warnings and
  errors go into the file as `gadget:<id>` lines, and a gadget can write 600
  lines and 320 KiB per minute to it, for its own lines and again for the
  host's records of its capability calls; the file says when it dropped
  more. A gadget call that never returns leaves a "still running" line
  after 5 s, also with the developer console off. The warnings and errors
  the app records about gadgets (a trap with its backtrace, a failed
  capability call, a compile or enable failure) are in the file too. The
  URL userinfo, query and fragment are not removed, and neither are the
  values of `query`, `command` and `argv`.
- A crash writes `crash.log` into the app data directory: the version,
  the time, the thread, the source location, the panic message and a
  backtrace. It is written whether or not the developer console is on,
  only the last crash is kept, and the file never leaves the Mac. With
  the console on, its next window shows a note with the time of the crash
  and the path of the file. A panic that Torchsnap recovers from (a gadget
  that panics in its settings handler, a task on the runtime) is not a
  crash: it writes no `crash.log`, and it is an error record with its
  stack. A crash report lists the panics that came before it.
- The developer console shows a warning for every capability call that
  fails for a gadget (clipboard, command, filesystem, assets, http,
  opener, path resolver, SQL and website metadata), written as the gadget
  with the cause chain below the message the gadget receives. The
  texts the gadget receives do not change. The records exist only while
  the console is on. It also records the steps of an update and of a
  gadget install that went well, at the Info level: an update writes that the
  check found a version, that the archive was downloaded, that the new app
  was put in place and that Torchsnap restarts, and an install writes that
  the file was queued, staged, reviewed without objection and installed. A
  warning in the same thread says when staging or the final install failed,
  with the cause.
- The developer console can group records by thread. A record can be in
  any number of threads, each a kind and an id such as `request:12`. The row
  shows its threads after the fields, each with a link icon, a click on
  one shows only the records of that thread, a chip next to the operation
  chip names the filter, and the key `T` filters by the selected record's
  first thread and then by each next one. The line of a copied record and a
  line of `torchsnap.log` carry `thread=request:12,session:3`. Code that
  uses the `log` crate sets threads with
  `log::warn!(thread = "install:abc"; "...")`. The threads are
  `request:<n>` for a gadget's request (the call that started it, the
  finished command's `gadget.cap.command` record and the update that took
  its completion), `session:<n>` for a view (its open, each update, its
  close, the warnings about its tree and images and the lane's warnings
  about the view, such as the timer cap and the held footer lines),
  `install:<id>` for one gadget install, `update:<version>` for one update
  of Torchsnap and `timer:<key>` for a call that takes a timer tick. The
  records after a gadget crash (the failed call, `gadget.crash` and the
  warning about an unsaved switch) share the operation of the call that
  trapped, as do the records a call writes about what it caused (the
  warning about an event the gadget could not take, the dropped effects and
  the record of a late answer), so the operation chip shows them together.
  The opening of a gadget's database is an operation of its own, and the
  notes about its migrations share it.
- The developer console list is one tab stop with a keyboard selection. Up,
  Down, Page Up, Page Down, Home and End move it, `s` shows only the
  selected record's source, `o` only its operation and `c` copies its line
  with a "Copied" confirmation. The selected row is marked and shows a copy
  icon at the end of its first line, which copies the line and turns into a
  check mark for a moment. After the list was scrolled so that the
  selection is out of view, the first Up, Down, PgUp or PgDn only scrolls it
  back and the next press moves it. PgUp and PgDn move by the rows in view.
  A strip under the list shows its keys as key caps with a label each; the
  strip and the key bindings come from one table, and screen readers read
  each hint as "Command K, Clear". A hint that does not fit the window's
  width wraps whole onto a second line. Escape in the list clears an active
  source or operation filter, the ones `s` and `o` set, and brings back
  sources hidden in the Sources menu; the text filter and the level pills
  stay, and while such a filter is active the strip adds a "Show all" hint.
- The developer console's rows and columns. The time, level, source and host
  columns are as wide as what they hold, so a time such as `23:59:59.999`
  stays on one line. A header names the columns (Time, Level, Source,
  Message). Dragging the right edge of Source changes its width for every
  record, up to 40 % of the window, and a double click on that edge, or `w`
  while the list has focus, fits it to the longest source name again. A
  record wraps inside its message column: a long message breaks at spaces,
  and every field (`key=value`) is an item of its own that wraps in turn and
  breaks a long value, such as a path, inside the word. Fields are dimmer
  than the message, and the operation number (`#5`) sits on the first line
  next to the duration. The level pills carry their level's colour, and
  the source filter reads "All sources", the source's name or "N sources". A
  colour dot before a source name tells the gadgets apart; it comes from a
  hash of the gadget's id over 16 colours, and Torchsnap's own records get a
  grey dot. A divider line reads "Date changed: 2026-11-18" between two
  records on different days.
- Error and warning rows of the developer console can carry a stack: a
  chip named `stack` after the row's fields marks it. The row's copy
  button and the `c` key copy the line followed by the stack, and "Copy
  all" stays one line per record. Records can carry other named text the
  same way. In a release build the stack has function names and no source
  positions. The `gadget.update` record lists the events the gadget took,
  for example `action open:42, setting manual_token=abc, tick refresh,
  completed`, and the `gadget.ui.update` record of a view does the same.
  Commands and setting values appear as written.
- Screen readers read the GPUI windows' static text: statistics rows (label
  and value), notes, descriptions and permission lines in settings, the
  welcome pages, the update hint, the paragraphs, lists and code of the
  update notes, the gadget install review, badges, tags, the launcher
  mascot's info overlay, the console's rows, source and operation cells,
  counter, empty note and "new" button, and the update window's download
  figure ("Downloaded 42%"). Page titles, section titles and the release
  titles of the update notes are headings. A disabled button, switch,
  checkbox, filter pill, segmented control, select, slider, text field and
  settings row label is read as disabled, and the chosen segment of a
  segmented control as on and the others as off. The shortcut shown on the
  last welcome page and while one is recorded is read as words ("Command
  Space"). The launcher's footer hints are named, such as "Command C, Copy",
  and the footer is a status area. The launcher's query field names the
  selected result with its position, such as "Safari, 1 of 12", while focus
  stays in the field, and a status says "No results" for a query without a
  match. While the install review is open in the settings window, assistive
  technology reads it as a modal dialog and cannot reach the sidebar and
  page behind it.
- Text fields (the launcher query, the console filter, the text and number
  fields in Settings) tell assistive technology their text, the caret or
  selection, the placeholder and where their text is on screen: the bounds
  of the line and the position, width and word starts of each character. The
  VoiceOver cursor and the macOS magnifier follow the caret, and VoiceOver's
  highlight covers the selected text. A password field exposes none of this.
- Keyboard use of the GPUI windows. A choice with a few options (a
  segmented control) is one Tab stop on the shown option, and the arrow
  keys, Home and End move to another option and choose it. The settings
  sidebar is one Tab stop on the shown page; Up and Down, Home and End move
  focus between the entries, and Enter or Space opens the focused one. An
  action with a confirmation question moves focus to the confirm button
  when the question appears and back to the first button when it ends, and
  assistive technology reads the two buttons as a group named by the
  question. The tooltip of a gadget row's Uninstall button shows while the
  button has keyboard focus. The links in the update notes are Tab stops in
  reading order that Enter or Space opens, the notes scroll to the focused
  link, and the VoiceOver cursor sits on a link's text. The slider takes
  PageUp and PageDown, which move a tenth of the range in whole steps.
- Tab and Shift+Tab move between the launcher's search field and the
  buttons of a notice, and back to the field. While such a button has focus,
  Return presses it and the arrows leave the selection alone; Escape takes
  focus back to the search field first, and the Escape hints say "Back to
  search" until it has.
- The GPUI windows follow the system's light or dark appearance and switch
  when it changes. The launcher fades in over about 80 ms and out over about
  100 ms, and nothing fades when macOS Reduce motion is on; the app follows
  that setting while it runs.
- Control API: `window.open`, `window.close`, `window.snapshot` and
  `window.screenshot` open, close, read and write a PNG of a window by its
  label (`main`, `settings`, `devtools`, `update`, `welcome`) or its
  lower-case name. `window.open` takes a `section` for the settings window.
  `window.screenshot` works only in a build made with the
  `window-screenshot` feature, so a release answers it with an error.
  `status` reports `shown_count`, how often the launcher was shown since the
  app started. `snapshot` lists each result's `icon` and filled `actions`,
  reports the gadget view above the results as `inline_view` with its gadget,
  key and title, and says with `inline_view_selected` whether it holds the
  selection.
- For gadget authors: a gadget can wait for a web request, a command, a
  website lookup or a timer without holding up its own searches. A gadget
  starts a task, and its message reaches the gadget when the request ends.
  In a view, `Cmd::task` and `Cmd::run` in `open` and `update` await
  requests such as `http::fetch` while the view keeps answering, and closing
  the view cancels them. A native view's tasks need `Send` futures and are
  aborted at their next await. When a request that a key press started ends
  within 30 minutes of the press, and nothing else happened in the launcher
  since, the gadget can close the launcher or show a line in its footer,
  headed by the gadget's name.
- For gadget authors: a gadget can ask the launcher to search again for its
  part of the results (`Cmd::rerun_query`), so a row appears when a lookup
  ends without another key press. A gadget does this at most once per
  250 ms. When that changes the selected row, an Enter within 400 ms is
  ignored and the footer says "Changed, press again" behind an amber warning
  sign; failures stay red.
- For gadget authors: the SDK runs views. A view implements the `View`
  trait (a model, `update` per event, `view` for the tree) and the gadget
  lists it in `define_gadget!(MyGadget, views: [MyView])`. `to_gadget`, in a
  view also `Self::to_gadget(message)`, hands a message to the gadget's
  `update` in the same call, and `.then(reply)` after it hands the view
  `reply` once the gadget's `update` ran, so the tree of that call already
  shows the change. `notify` reaches every open session of a view. A view's
  own call that reads a file still in iCloud and not downloaded gets an
  error at once instead of holding the launcher; the gadget reads such a
  file in a task of its own, which the view starts through `to_gadget`. A
  gadget view that Torchsnap refuses because it nests too deep, holds too
  many nodes or needs a required node it cannot draw gets the place in the
  tree and the reason in the gadget's console.
- For gadget authors: a gadget's timers and the host's recurring cleanups
  run on one service that spreads them over the wall clock (ADR 138). A
  gadget subscribes to timers in `Gadget::subscriptions` (at most 16, at
  least 50 ms apart), for example
  `Sub::every("retention-cleanup", Duration::from_secs(30 * 60), Msg::CleanUp)`,
  handled in `update`. A timer fires while the gadget is on, with no view
  open and the launcher hidden. `Sub::every` ticks on fixed points,
  `k * interval + offset`, where the offset is a hash of the gadget id and
  the timer key, so timers with the same interval do not tick together and
  the same timer ticks at the same place after every restart. A Mac that
  slept runs the work at the next slot after it woke instead of counting the
  awake time. `Sub::every(...).soon_after_start()` adds a first tick 1 to 10
  minutes after the timer started, and `Sub::every(...).exactly()` ticks one
  interval after the start with no offset, for a clock that must tick on the
  second or a short poll in an open view. A time of day is an interval the
  gadget computes to the next occurrence. The WIT record `timer` has the
  field `placement`. The calculator's history cleanup also runs soon after
  the start and rebuilds the database file after it deleted 500 rows or
  more, and the template trims its `enable_log` to the newest 100 rows every
  30 minutes, as an example for gadget authors.
- The clipboard history's retention cleanup, the website metadata cache's
  eviction and frecency's age sweep run every 30 minutes on the same
  recurring service, each on its own slot. The clipboard and the website
  metadata cleanups also run once soon after the start. Frecency deleted
  events older than 90 days only once, when Torchsnap started, so an app
  that ran for weeks kept them; now it repeats the sweep. Changing the
  clipboard's retention still deletes the expired entries at once.
- For gadget authors: `Cmd::report_problem` shows a problem under the
  gadget's switch in Settings, and `Cmd::clear_problem()` (the
  `clear-problem` effect) removes it.
- For gadget authors: a gadget's settings page can show one of its views.
  A `type = "view"` item names the view (`view = "tools"`, with an optional
  `label`), and the page draws the view's tree of primitives at that place,
  with buttons that reach the view as its own messages. The view opens with
  `OpenRequest::surface` set to `Surface::Settings` and runs beside the view
  the launcher shows. Its tree holds no list, grid, scrolling area or
  overlay, and of its effects the page honours `show_message`. The template
  gadget has an example (`ToolsView`), and the SDK's test harness checks a
  view item against the gadget's views. Inputs inside such a view are not
  supported.
- For gadget authors: `action` items of a settings page take an optional
  `button`, the caption of the button (default "Run"), and name their `id`.
  The Rust SDK has `StatsReply`, the rows a settings page `stats` item
  shows, which a gadget returns from `Gadget::stats`. The calculator, the
  bangs and the template gadget use both.
- For gadget authors: an `actionable` can carry a `query_preview` (one line
  of text, `ListEntry` has the same field). While the user has the entry
  selected, the launcher's search field shows that text in place of the
  query without a new search, and editing it continues from there. A Tab,
  Shift+Tab or click that focuses another list, grid or tabgroup of a view
  counts as the user moving the selection, as an arrow does. The calculator's
  history rows carry their expression and the emoji picker's cells their
  shortcode.
- For gadget authors: `ui::tokens::Radius` has a step `TwoXl` (`"2xl"` on
  the wire), 16 points, above `xl`. `MIN_KEYWORD_BYTES` (also in the
  prelude) is the fewest bytes of a keyword prefix that address a gadget by
  name, 3. `time::now_unix_ms()` and `time::now_unix_seconds()` return the
  current time as an `i64` count since the Unix epoch.
- For gadget authors: a view's list is
  `ui::list(ui::List::new(key, label, rows))`, with `size`, `sections` and
  `active` as fields, and its grid
  `ui::grid(ui::Grid::new(key, label, min_cell_width, aspect, cells))`; the
  key keeps the scroll offset. Rows and cells can come from a source,
  `ui::RowSource::new(total, |range| rows)`, which builds only the rows of
  the range it is asked for. `ui::filter_list(items, query)` and, for a list
  with sections, `ui::filter_items(sections, items, query)` filter by the
  query with the launcher's matcher, `ui::rank(query, rows)` ranks rows with
  it for a gadget that filters itself, and `ui::empty_state` is a list's
  empty state, with actions that run on Return. A gadget whose rows run
  nothing names `Never` as its message type. In a test,
  `TestSession::scroll_to` asks for an excerpt. A list or grid marked
  `active` takes the search field's keys, as a tabgroup marked `active`
  does, so a view with two lists can give the field to the second; a list
  marked `reading` cannot be marked `active`. The clipboard history, the
  calculator's history and the emoji picker build their rows from a source.
- For gadget authors: the kit's components follow one convention. A
  component with more than two inputs takes a struct with a `new` of what it
  needs and fields for the rest: `ui::List`, `ui::Grid`,
  `ui::Code::new(key, text)` (with `wrap`), `ui::Column::new(children)`
  (with `gap` and `padding` in points, `ui::Edges<f32>`) and
  `ui::ListWithDetail::new(list, detail)`, which holds a `ui::List`;
  `ui::EmptyState::new(title)` and `ui::Dialog::new(key, tone, title,
  confirm)` start the other two structs. An empty state's key comes with its
  actions (`actions: Some((key, actions))`), so one without actions has none.
  A text input takes anything that converts into a `ui::Line` or `ui::Block`
  (`ui::status_line(text)`, `ui::badge(label, scale)`), an optional one an
  `Option<ui::Line>` (`ui::group`, `ui::progress`). `ui::horizontal_divider()`
  and `ui::vertical_divider()` name the line they draw. Code has no label.
- Gadget views draw a titled group (`ui::group`) as a bordered section in
  the launcher, code (`ui::code`), which lays out only the lines in view
  unless it wraps, and scroll areas (`ui::scroll_area`), which take the free
  height of what holds them and scroll the rest. Each keeps its scroll
  position from tree to tree as long as its key stays. A screen reader says
  the label of an icon that has one, also as a row's accessory.
- For gadget authors: `ui::long_text(ui::LongText::new(key, text))` shows a
  text of many lines in the normal font, or in the monospaced one with
  `family: ui::tokens::Family::Mono`, as the same virtual list of lines that
  `ui::code` uses. `ui::LongText::from_lines` takes a `Vec<String>` or a
  `ui::RowSource` that builds only the lines asked for, so a log or a file of
  any length has no bound on its whole text: the 512 KiB of text per tree
  apply to the excerpt in view. It does not wrap.
- Gadget views draw markdown (the `markdown` primitive). A click on one of
  its links opens it when the gadget's permissions allow the link's scheme;
  a click right after the view changed on its own is held back like Enter,
  and the footer says "Changed, press again". A view opens the first 200
  links of its tree; later links show as text. A link whose host is a number
  other than a plain dotted quad, such as `127.1`, `0x7f.1` or `2130706433`,
  or a host with a label such as `xn--apple-.com`, keeps its text without a
  target, since a URL parser reads these as other hosts than the footer's
  "Opens <host>" would show.
- Gadget views draw pictures (the `image` primitive) the gadget sent or
  ships in its package, whole (`contain`) or filling their box (`cover`).
  The decoded pictures of one gadget take at most 64 MiB, and its decodes at
  most 32 million pixels a second. A picture in a view that is not 4:3 stands
  whole and centred in its box, with the box's tint in the margins. An image
  in a row, and a stack or group with an image in it, takes at most a third
  of the row and at most 240 points, stays at the top, and the text beside it
  wraps in the rest. A picture on its way pulses as a placeholder; one that
  does not come keeps the placeholder, still, with a picture glyph in its
  middle when the box is at least 48 points wide and high. When a view sends
  other bytes under an image key the host holds, the new bytes replace the
  old picture, and the host writes one `gadget.ui` warning naming the key,
  once per key and session. An image that does not fit the 32 MiB of image
  bytes the host holds for a view writes a warning in the gadget's console
  when it starts to wait.
- Gadget views show a list beside the detail of its selected row
  (`ui::list_with_detail`), the list at a third, two fifths or half of the
  width. The detail's pane takes the rest of the width and the whole height,
  and shows a placeholder while the detail is on its way or nothing is
  selected. For gadget authors: the pane does not size the detail. It
  stretches the detail across its width and keeps the detail root's own
  `grow` and `min.height`, so a detail that fills the pane's height sets
  `grow` 1 and `min.height` 0 itself, as the clipboard history's does, and
  it does not mark the detail for the search field. Facts can be drawn as
  small labels over their values, side by side, wrapping into more rows when
  they do not fit the width (`FactsLayout::Cells`), as the footer of a
  detail pane.
- An inline view, of a search or of a view, can show code, markdown and
  pictures. A search's inline view shows only pictures of the gadget's
  package; the SDK warns about others, which stay a tinted box, and its
  links show as text. A link in a view's inline view opens like the view's
  other links, and a click beside it runs the inline's action. An inline
  view is at most 140 points tall and cuts off what does not fit. When
  Torchsnap refuses a gadget's inline view, because it breaks a rule such as
  a blank title, the launcher's footer says so under the gadget's name for
  four seconds or until the next key, at most once every two seconds per
  gadget. The rows the gadget sent still show.
- For gadget authors: a gadget view's long list scrolls through all of its
  items, also those the gadget has not sent yet. Every list and grid goes to
  the launcher as an excerpt of at most 512 items that the launcher asks for,
  and a tree states the `total` of each, which is required on
  `virtual_list` and `virtual_grid` (the kit's `list`, `grid`, `code` and
  `long_text` set it to the rows given). A collection short enough is one
  excerpt from offset 0 that holds all its items, and a collection the
  launcher has not asked about starts with the items from the top that the
  1 000-node budget holds. The SDK builds only the rows an excerpt sends and
  the one that did not fit the budget: a `RowSource` builder is called for a
  row at a time at first, then for as many rows as the rest of the budget
  holds, so it has to answer ranges of any length. It is also asked for the
  rows before the key a `select` effect or an opening view centres on. The
  selected item stays selected when the part the launcher asks for moves
  away from it. A list with more than 4 096 sections is refused by the host,
  naming the list's path.
- The SDK's `testing` feature answers every host service from a fake on the
  host target. `testing::start` starts a gadget on fresh fakes with the
  manifest's settings, shortcut defaults, permissions and SQL migrations, and
  `testing::query` and `update` drive it; `testing::open` drives a view,
  and `testing::stats` calls `Gadget::stats` directly. The harness answers
  requests (`answer_http`, `answer_command`, `answer_metadata`), lets time
  pass (`elapse`) and fires timers (`tick`); a view's `session.pending()`
  lists what waits. A test fails where Torchsnap would refuse the gadget
  or drop its answer: `testing::query` names the rule when Torchsnap would
  refuse the rows or an inline view, or when the answer has an inline view
  the manifest does not grant with `inline-view = true`, and `testing::open`
  fails when Torchsnap would refuse the tree or drop an effect, when the view
  is not in the gadget's list, or when the gadget or a view asks to open a
  view that is not. A test also fails when an action returns a message next
  to another effect, when a message of the gadget does not survive its JSON,
  and, for `testing::start` and `Fakes::load_manifest`, where Torchsnap would
  refuse the manifest ("the host refuses <dir>/manifest.toml: " with the
  line the Gadgets page shows). `testing::validate` returns the rows and the
  inline view as Torchsnap takes them, `testing::dump` writes the inline view
  as the JSON Torchsnap receives, for snapshot tests, and `testing::texts`
  lists the texts and markdown of a tree. The fakes keep to the manifest's
  permissions and the host's size and SQL limits (the limits are in
  `torchsnap_gadget_ui::limits`, the SQL rules in the crate
  `torchsnap-gadget-sql`, which the host uses as well), hold an HTTP origin in
  the form Torchsnap compares, so `HTTPS://Example.com/` grants
  `https://example.com`, and keep their state per test thread.
  `Fakes::fail_next_sql` and `Fakes::fail_connection` make a statement or the
  connection fail with a case a test cannot make SQLite give.
- For gadget authors: `cargo torchsnap build [<dir>]` builds a gadget for
  `wasm32-wasip2`, copies the component to the path `gadget.wasm` names,
  writes the gadget API of the SDK the gadget resolves into `manifest.toml`,
  refuses a manifest Torchsnap would refuse and packs `<dir>.torchsnap`.
  `cargo torchsnap pack [<dir>]` packs a gadget that is built already after
  the same manifest check. Install the tool with `cargo install --git
  https://github.com/jakobwesthoff/torchsnap torchsnap-gadget-tool`. `just
  build-gadget` and `just package-gadget` run it, so a repository gadget is
  judged by the same rules, and `just test-gadget <name>` runs the tests of
  one gadget. A plain `cargo test` in `gadgets/` builds them for WebAssembly
  and runs none.
- A gadget can shrink its database with `db.vacuum()`, which the host runs as
  SQLite's `VACUUM` under the call's time limit. A gadget's own `VACUUM`
  stays refused.
- A gadget's WebAssembly memories and tables are limited to 256 MiB
  together, and the host copies at most 48 MiB out of a gadget at once (the
  arguments of one call to the host, or the result of one call to the
  gadget). A gadget that goes past either limit is turned off like one that
  crashed.
- A gadget call that runs longer than its time limit is stopped, and the
  gadget is turned off like one that crashed. The limit is wall time from the
  call's start: 60 seconds for a call a person waits for (a search or a view
  call) and 120 seconds for the others (start, query description, update and
  stats). Past 2 seconds for the first and 10 seconds for the others, the
  gadget's card in Settings shows a note while the call runs and its console
  gets a warning; the call goes on. A sleep, a wait for the system's opener
  and a SQL statement count against the limit like any other time, and a call
  stopped at it says "ran longer than its time limit of ...". Time a gadget
  spends waiting for a web request, a command or a website lookup does not
  count, since these run outside the call. A gadget has 10 seconds to save
  and clean up when it is turned off, uninstalled, updated or the app quits.
  A turn-off waits up to 10 seconds for a call that is running and has run
  less than 2 seconds, and the quit gives every gadget the same 10 seconds
  side by side, so it lasts as long as the slowest gadget. A call that has run
  for more than 2 seconds is cut at once. The launcher skips a gadget's
  search while one of its calls has run for more than 500 ms, a search of its
  own included, and while the gadget starts, and searches it again for the
  query on screen once that call or the start ended. An action's caller
  gives up after about 12 seconds.
- A gadget's command may run for up to 30 minutes, with 10 seconds when it
  names no timeout, and a gadget's HTTP request may ask for a timeout of up
  to 5 minutes, with 10 seconds without one. A command's input, its wait and
  its output share the command's timeout, and the processes a command started
  end with its call. An HTTP response to a gadget is capped at 16 MiB; a
  request's `max-body-bytes` can lower the cap, never raise it. A command
  rule's `timeout-ms-max`, `max-output-bytes` and `max-stdin-bytes` cut a
  gadget's timeout and output cap, and a call with more stdin is refused.
- A gadget's SQL runs under bounds. A statement counts as the gadget's own
  time and is interrupted when that is used up; one that still runs a quarter
  second after that, or after the gadget was turned off, is given up: the
  call ends at once, the gadget is turned off, and its database does not open
  again until that statement has ended. A query returns at most 16 MiB of
  rows, a statement has at most 2 000 columns, and a gadget cannot write or
  read a single value over 16 MiB. The database may hold at most 128 MiB of
  SQLite's memory; a statement that needs more fails, and the gadget is
  turned off. Torchsnap's own databases are not counted against it. A
  gadget's SQL may use only the pragmas that keep to these bounds: it may set
  `user_version`, `application_id`, `foreign_keys`, `defer_foreign_keys`,
  `query_only` and `recursive_triggers`, set `journal_mode` to `wal`, run
  `quick_check` and `integrity_check`, and read the schema and the settings
  Torchsnap chose; every other pragma fails with "not authorized". Of
  SQLite's functions, `rtreedepth` and `rtreenode` fail with "not
  authorized" too, as does reading `dbstat`; `rtreecheck` works and stops at
  the time limit, and `json_patch`, `jsonb_patch`, `json_pretty` and `unhex`
  work. Called from a column's default, or from a constraint of a database
  written before, such a function fails with "<name>() is not allowed in a
  gadget's SQL". `ALTER TABLE` can add and drop a constraint, set and drop
  NOT NULL, and add a column with a CHECK constraint, a generated NOT NULL
  column or a column of a STRICT table. A statement or migration that names
  one of SQLite's internal functions for `ALTER TABLE` (`sqlite_fail`,
  `sqlite_drop_column` and the like) fails with "a gadget's SQL may not name
  SQLite's internal function <name>", since an added CHECK would run it with
  the gadget's arguments; a gadget whose database an earlier version let it
  write with such a name in its schema does not start, and its card and
  console name the function. Triggers may fire each other at most 16 levels
  deep, a trigger that fires itself included. A function takes at most 127
  arguments, and a statement at most 1 MiB of SQL that compiles to at most
  16 384 instructions; a statement past that fails with "the statement
  compiles to more than 16 384 instructions or needs more memory than SQLite
  could get". A statement that waits for a lock on the gadget's database
  stops at the call's time limit. SQLite's functions are its own, so a LIKE
  or GLOB of a prefix uses an index; one call of `like`, `glob`, `instr`,
  `replace`, `trim`, `unhex` or `json_patch` over long values runs on after
  the time limit, for minutes to days, and a statement of many such calls
  longer, while the gadget is turned off and its database does not open until
  the statement ends.
- A gadget's database migrations may run for 5 minutes, and the gadget's
  console says when they run for more than 2 seconds and how they ended.
  Turning the gadget off or quitting while they run stops them. The 16 MiB
  and 2 000-column limits apply to migrations too, and a statement of a
  migration may compile to at most 32 768 instructions and be 32 MiB long;
  past the instruction limit the start fails with "the migration statement
  compiles to more than 32 768 instructions or needs more memory than SQLite
  could get". The migrations a start runs share one transaction, so one that
  fails leaves the database as it was, and a migration that begins, commits,
  ends or rolls back a transaction fails with "not authorized". A migration
  file or a statement that holds a NUL byte is refused. A gadget's database is
  opened, and its migrations run, when the gadget is turned on, not while
  Torchsnap starts, and it is closed while the gadget is off. A migration
  that runs into its limit fails the gadget's start, with the reason under
  its switch in Settings.
- A gadget's database may grow to 256 MiB, or the size its manifest names,
  and its temporary tables as much more. A write past that fails with
  "database or disk is full" and can end the gadget's open transaction; the
  gadget stays on. A database already larger keeps its data and takes no new
  pages; the gadget's VACUUM can shrink it. Migrations may grow it 16 MiB
  past the bound, or past its size if that is larger, so a full database
  still takes an update that adds a table.
- For maintainers: every change of the gadget API (the WIT and the manifest
  schema) is checked against a copy of the last release,
  `gadgets/released-api/`, which `just test` reads. A break is accepted on
  purpose in `accepted-breaks.toml`, `just api-snapshot` makes the live
  contract the new copy, and `release-build` refuses a copy that differs from
  it. Before 1.0 a new minor is a hard cut: the check asks for no entries
  across it, only within a minor and from 1.0 on.
- `just lint`, and so `just fullcycle`, runs rustdoc over the root and the
  gadget workspaces, private items included, with warnings denied (`just
  lint-workspace-docs`, `just lint-gadgets-docs`), so a broken doc link fails
  the gate.
- For gadget authors: a gadget marks the one area Ctrl+D and Ctrl+U scroll
  from the search field with the `div` prop `scrolled_by_search_field`, set
  with the builder method `.scrolled_by_search_field()`. No component marks
  itself: not `ui::scroll_area`, and not a scrolling detail of
  `ui::list_with_detail`. The host refuses a second marked `div` in one
  layer, and a view may mark one in its base layer and one inside an
  overlay; while the overlay shows, its mark counts. A view with no marked
  `div` scrolls its first list marked `reading` from the field, and nothing
  when it has none. A list a gadget marks `reading`, such as the lines of
  `code` and `long_text`, scrolls by pixels with the wheel, the trackpad and
  the scrollbar, and Ctrl+D and Ctrl+U move it by half its height. Ctrl+D and
  Ctrl+U move a gadget's code that does not wrap by half the lines in view, at
  least one, and rest as scrolled that way: after Ctrl+D the bottom line is
  whole, after Ctrl+U the top line. While the marked pane holds more than it
  shows, the footer shows "⌃D ⌃U Scroll"; otherwise Ctrl+U deletes to the
  start of the field. A view's code that does not wrap never takes the search
  field's arrows and Return, and it scrolls sideways to the end of a line
  wider than the pane.
- For gadget authors: Torchsnap checks a view's tree before it draws it and
  refuses a tree that breaks a rule, naming the path and the reason in the
  gadget's console. A tree holds at most 2 000 nodes and 512 KiB of text in all
  its strings together, which is also the most text a frame lays out in about
  8 ms, and the same text limit holds for an inline view and the rows of a
  search answer or a catalog. The SDK builds a view's tree once: a tree over
  the node limit goes as it is and the host refuses it, and the SDK, and the
  host for its own views, write a warn record with its node count. An excerpt
  whose first wanted row alone is over the 1 000-node budget sends no row,
  and the warn record names the row's node count and the budget. The host
  refuses a list or grid taller than 2^24 (16 777 216) points: a list's rows
  times its row height plus its section headers, a grid's cells at
  `2 × min_cell_width / aspect` points each. It refuses two scrolling `div`s,
  tabgroups, lists or grids under one key path anywhere in a view's tree, the
  dialog included, since a tabgroup's selection, a scroll offset and a focus
  handle live under the key path; two lone actionables may still share one,
  such as a button keyed `open` in each of two cards. It refuses a tree whose
  keys it could not serve, checked by the walk the launcher's keyboard uses: a
  list, a grid, an overlay or a tabgroup inside a tabgroup, a scrolling `div`
  as a tabgroup's child, and a tabgroup, a scrolling `div`, a list, a grid or
  an overlay inside an actionable or in a row or cell of a list or grid. A
  row or cell of a list or grid has one action: a row the user can select is
  an `actionable` at the row's root, as a `ui::list_entry` is, and the row's
  further actions go into its slots; an actionable anywhere else in a row or
  cell is refused. A `div` with a `pressed` look outside every actionable is
  refused, since only an actionable is pressed; a `hover` look stays allowed
  on any `div`. A `text`'s `highlights` must be strictly ascending
  (`ui::list_entry` sorts them and drops repeats). An `icon` whose emoji is
  blank, holds control, bidi or invisible characters or is more than one
  grapheme cluster is refused, as is a Heroicons name that is not 1 to 64
  characters of `a-z`, `0-9` and `-`; a well-formed name the host does not
  know draws the fallback glyph. A `div` look has one border colour and a
  set of sides, `ui::tokens::Style { border: Option<Color>, border_sides:
  Option<BorderSides>, .. }`, and a tree with a colour per side is refused.
  `ui::progress` with a fraction that is no number, such as 0/0, or infinite
  shows an empty track.
- For gadget authors: layout and drawing follow rules a view can rely on. A
  `text` that wraps shrinks in a row to the room the other children leave
  and wraps there; a short label beside it breaks mid-word unless it is in a
  `div` with `shrink: 0`. A grid child's `span` and `start` count along the
  grid's columns or rows only. Under an `actionable` or a pulsing `animate`,
  a `div`'s `grow`, `span`, `start`, shares of the parent and minimum sizes
  take effect, and a sliding `animate`'s child takes its share of the track
  it slides along, so an indeterminate `ui::progress` shows its bar. A
  `div`'s `pressed` look inside an actionable shows while the actionable is
  pressed also when the `div` has no `hover` look, and a `div` inside a
  disabled actionable takes no `hover` or `pressed` look. The `hover` and
  `pressed` colours of a `text`'s, `time`'s or `icon`'s `color_in` take
  effect under the pointer. The host rounds the first and last child of any
  `div` with a radius at the corners they fill, with the radius less the
  border. A child takes a corner when the `div` is a flex line that does not
  wrap, stretches its children and has no padding at that corner, and the
  child fills the `div` across the axis; a `div` that scrolls, a grid and a
  hover or pressed look with a radius of its own are left out. A `ui::badge`
  in a selected row is filled with step 4 of its scale instead of step 3,
  and the label of a badge on the danger or accent scale is on step 11 of
  that scale. `ui::status_line` has no padding of its own, like `ui::facts`,
  whose `ui::Facts` carries the base text size in `size`.
  `ui::STATS_TEXT_SIZE` is the size of the statistics of a
  settings page, and the SDK's `StatsReply` uses it. `ui::ButtonKind` has
  the variants `Quiet`, `Outline` and `Filled(Scale)`. An unkeyed node that
  appears above a scrolling `div`, a list, a grid or a tabgroup, such as a
  banner, does not reset its scroll offset or take its focus away.
- Keyboard use of gadget views. Tab also reaches a view's links, in the
  order the view shows them, and its detail pane. Return opens the focused
  link, and the footer says where it goes: "Opens example.com". A focused link
  that the view takes away hands focus back to the search field. A view's
  code, its scroll areas and the detail pane are stops of Tab; focused, Up and
  Down scroll them by a line and Page Up and Page Down by a page. While a
  confirmation or a gadget's dialog shows, Tab and Shift+Tab walk only its
  buttons, nothing below it takes a click, Escape closes a gadget's dialog
  wherever the focus is, VoiceOver reads only the dialog, and Ctrl+D and
  Ctrl+U no longer scroll the detail behind it. A letter typed while Tab has
  put the focus on a stop of a view goes to the search field; the first
  letter cannot start a dead-key or IME composition, the next key can. In a
  view with two lists, or a list and a grid, the one Tab put the focus on is
  the one everything goes by: the gadget hears its selection, its row's slot
  keys run, a grid takes Left and Right, and the way back returns to its row.
  A list or grid follows its selection only when the selection moves by key:
  resting the pointer on a row the edge cuts selects it without scrolling the
  list, and a new query that leaves the selection on the first row brings the
  list back to the top. A dialog over a list keeps the list's selection:
  after Cancel the row it was asked about is selected again. A disabled
  button or row runs nothing: Return, the slot keys and the footer leave it
  alone; Tab and the arrows pass a disabled button, a group of disabled
  buttons is no tab stop, and a disabled row can still be selected. A key
  held down in the launcher runs its action once: a held Return whose press
  opened a gadget's dialog does not confirm the dialog, and with "Confirm
  destructive actions" off a held Cmd+Backspace does not delete again on
  every key repeat. Under a dialog a held Return or Space presses no button,
  and the slot keys (Return, Cmd+Return, Cmd+C, Cmd+Shift+R, Cmd+Backspace,
  Cmd+,) run once per press; letters and Backspace in the search field still
  repeat. Cmd+Backspace in the launcher runs the Delete action of the selected
  entry instead of deleting the query text, and Cmd+, runs the selected
  entry's "Open settings" action when it has one, once per press, and opens
  Torchsnap's settings otherwise.
- Scrolling in the launcher. Gadget lists and grids and the launcher's result
  list scroll by whole rows: a wheel moves a row per line and a trackpad's
  motion adds up to whole rows. Scrolled down, a list or grid rests with its
  bottom row whole and flush with the bottom edge, scrolled up with its top
  row whole at the top; a section title counts as a row, and a dragged
  scrollbar or a list of another height takes it to the nearest row top. A
  view that is taller than the launcher shows a scrollbar beside it, which can
  be dragged or clicked, and one step of the mouse wheel scrolls it by one row
  of its list or grid. In the launcher a scrollbar shows only while the pointer is at
  the edge of its area, not while it scrolls, in the results, a view's scroll
  areas and its detail pane. In the settings pages and their sidebar, select
  menus and the update notes it does so too, unless the system is set to show
  scrollbars always: then they always show and get a strip of their own for
  each bar, so the bars lie beside the content, on an axis whose content is
  larger than the area. A
  gadget view shows pulsing placeholder rows until its first tree arrives,
  and a row its list has not been sent yet shows the selection while the
  selection rests on it. In a view's list, scrolling with the arrow keys does
  not hand the selection back to the row under the mouse pointer: the pointer
  selects a row only when it moves onto it, as in the result list.
- A focused button of a gadget view has the focus ring round it, outside its
  edge, as the buttons of the settings window have. The ring stands 2 px
  outside the control with the control's corners grown by that distance, so
  the surface shows between control and ring, and the ring round a text field
  follows the field's frame.
- Gadget icons draw everything the icon protocol allows. A manifest `icon` of
  `emoji:<character>` shows the character, and a `data:image/...;base64,`
  icon, also of a result entry, shows the image; a `data:` icon may be base64
  or percent-encoded. A result entry's relative `AssetIcon` path shows the
  file from the gadget's archive; a path that is absolute or leaves the
  gadget shows the default icon. A manifest icon that names an image file
  shows it in the settings sidebar and on the Gadgets page; a file over
  1 MiB or 1024 pixels, or one that is no PNG, WebP or ICO image, keeps the
  default icon there. Icons, also website favicons, can be PNG, WebP, ICO,
  JPEG, GIF (first frame) or SVG, at most 1 MiB, and for the pixel formats at
  most 1024 pixels a side. The icons of applications that gadgets show are
  sharp and in the colours Finder shows them.
- A settings change that cannot be written to `settings.json` is shown for
  every setting. The Settings window shows a banner with the cause and a Retry
  button, and the launcher shows a notice with Retry and Dismiss. While a
  Retry runs, both say "Retrying to save the settings..." and Retry cannot be
  pressed again. VoiceOver announces the failure again when a Retry fails
  again, and, at most every 30 seconds, when another change cannot be saved
  either. Torchsnap tries again with the next change, on Retry and when it
  quits; changes that still cannot be saved are lost at quit.
- For gadget authors: an action that runs longer than the launcher waits for
  it does not lose its answer: the launcher says "the gadget is still working
  on it", and when the action answers, its footer line or dismiss still
  reaches the launcher if it is shown and nothing was done in it since. The
  gadget's console names what was applied and what was dropped. A view's
  footer line that the launcher held back, since a view gets one line per 2
  seconds, gets a warning with its text in the gadget's console, at most one
  per 2 seconds.

### Changed

- The install review takes the height the Settings window leaves it, so a
  gadget with many permissions shows more of them before the body scrolls.
  The title and the buttons stay in view. Every modal is at most as tall as
  its window.
- For gadget authors: `ui::facts` takes a `ui::Facts` struct, like the
  other components with more than two inputs. `ui::Facts::new(facts)` is
  rows in the base text size, and a struct update sets `layout` or `size`:
  `ui::facts(ui::Facts { layout: ui::FactsLayout::Cells, ..ui::Facts::new(facts) })`.
- For gadget authors: `ui::facts` with `FactsLayout::Rows` lines the values
  up in one column, next to the widest label, instead of each value
  following its own label. The gadgets' views and the statistics of the
  settings pages show it. A screen reader reads all labels, then all
  values.
- In the launcher, scrollbars show on hover only: in the results, in the
  lists, grids and scrolling areas of a view, and in an inline view. This no
  longer depends on the system's "Show scroll bars" setting, so a mouse
  attached to a Mac set to "Automatically based on mouse or trackpad" does
  not make them stay and narrow the rows. A scrolling area whose author set
  `overflow: scroll` keeps its bar always. Every scrollbar leaves a gap of 2
  points at each end of its track, so the thumb does not touch the edge of
  the area at the start and the end.
- Torchsnap is a GPUI app and `just start` runs it. It needs macOS 12.0 or
  newer: the bundle's `LSMinimumSystemVersion` says so, where the Tauri build
  said 10.13. The update feed carries the minimum of the newest release as
  `min_macos`, and a Mac below it gets no download. The update window says
  which macOS the update needs. The windows follow the system's light or dark
  appearance and switch when it changes.
- The keys of `settings.json` are snake_case where they were camelCase,
  for example `global_shortcut`, `mascot_mode`, `updates.automatic_checks`
  and `website_metadata.cache_ttl_days`, and the bundled gadgets' keys
  below `gadgets.<id>.`: `retention_days`, `heuristic_enabled`,
  `history_enabled`, `bring_to_front_on_paste` and `manual_token`. A file
  that 0.16 wrote is renamed while it is read, with every value kept.
  After the first save by this version, 0.16 no longer finds these
  settings in the file. The file is readable by its owner only.
- Control API: the keys of every answer are snake_case where they were
  camelCase: `shown_count`, `target_monitor` (with `scale_factor`),
  `git_hash`, `data_dir`, `socket_path`, `tray_id`, and in `snapshot`
  `selected_index`, `inline_view`, `inline_view_selected`, `gadget_view`,
  `content_visible`, `input_focused` and `gadget_id`. The `welcome`
  window answers `forward_label`, `can_go_back`, `automatic_checks` and
  `launch_at_login`. `update.status` and the `update` window answer
  `pending_gadget_changes`, `can_install`, `location_problem` and
  `needs_macos`. The state `upToDate` is `up_to_date`, and the location
  problems are `not_in_bundle`, `disk_image`, `read_only_volume`,
  `not_writable` and `no_atomic_swap`. `windows` lists all five window kinds
  (`devtools`, `main`, `settings`, `update`, `welcome`) at all times, each
  with `open`, `focused` and `title`. `open` replaces the `visible` field of
  0.16.0, which is gone; `status.visible` still says whether the launcher
  shows. `title` is the title the app gives the window, also while it is
  closed. `show` before the launcher is ready is queued and runs once the
  launcher registers, as the keyboard shortcut does, instead of answering
  error `-1`.
- The control socket server binds its socket directly at its path and
  sets mode 0600. It no longer binds again when the file is deleted
  while the app runs: the Control API then stays unreachable until the
  app restarts or the control channel setting is switched off and on.
  Connections from other users are refused by the kernel-reported
  user of the peer, which is checked before anything is read from the
  connection; the refusal is logged. The fallback directory of the
  control socket (for a user name of more than 17 bytes, and for a test
  profile) and of the single-instance endpoint (more than 33 bytes, and a
  test profile) is `ts-<hash>/` below the user's temporary directory instead
  of a guessable name in the shared `/tmp`. A directory that is a link, not a
  directory, belongs to another user or lets others in is refused, and a
  second start sends its arguments only to a primary of its own user. `/tmp`
  stays as the last resort, with a warning in the log, when the system names
  no usable temporary directory. An instance of an older build and one of
  this build do not see each other's endpoint.
- On quit the app closes its windows and stops answering its tray icon
  before it waits for the gadgets, so the app is gone from the screen at
  once. The icon stays until the process ends, with an empty menu. Quitting
  no longer calls `disable()` of a gadget that is not running, and does not
  wait for gadgets that have nothing to disable. A gadget whose `enable()`
  is still running is waited for before its `disable()` runs.
- Torchsnap fetches and installs updates with its own client instead of the
  Tauri updater. It reads the same feed at
  `https://torchsnap.app/updates/latest.json`, checks the signature of the
  archive and the version it names, and then replaces the app. An update
  installs only by one atomic swap of the app. When your account may not
  change the folder the app is in, or the disk cannot replace an app in one
  step, the update window offers the download of the new version. Torchsnap
  no longer asks for an administrator password to install an update, and no
  longer moves the old app aside in two steps on a disk without the swap. A
  copy on an external or second internal drive (a folder under `/Volumes`)
  updates itself; only a copy that runs from a read-only volume is told to
  move to the Applications folder, the mounted disk image with its own
  sentence.
- The update window keeps the release notes while the update downloads,
  installs or has failed. The progress or the error message stands at the
  top and the notes below it, as in the offer. A failed check has no offer
  and shows no notes. The window names the step that failed (check,
  download, verify, unpack, install or restart), "Copy details" copies the
  full error including its technical cause, and "Try Again" after a failed
  download or install runs the install again for the same update instead of
  checking again. The control API's `update.status` answers a failure with
  `step` and `detail`. "Check for Updates" while another check runs shows
  that check's result in the update window, also when it is a failure, and
  "Check for Updates" or "Update to X..." while an update waits brings that
  update up and keeps it.
- Settings, Appearance has one choice, Show Snappy, with Off, Full and
  Sidekick, in place of the switches "Show Snappy mascot" and "Snappy is
  only a Sidekick". The stored `mascot_mode` keeps its values: `off`,
  `center` for Full and `sidekick`. The launcher chooses its mascot when it
  opens, not after the previous dismiss, so a seasonal or full-moon costume
  matches the time of opening; opening takes a few milliseconds more for
  decoding the image. The bundle ships the mascots as one file,
  `mascots.pack`, instead of 1878 WebP files and three data files. The pack
  is a zip with uncompressed entries, built from `assets/mascot/` by `just
  stage-mascot-pack` and read through a memory map, so only the images on
  screen are loaded. `tools/verify-bundle` checks that the pack matches
  `mascots.json`. Debug builds outside a bundle read `assets/mascot/`
  directly. The mascot data names its fields `ground_anchor` and `box_left`,
  and `occasions.json` its conditions `full_moon_night` and `new_year`. The
  dev builds' mascot debug panel is gone; each mascot draw writes one debug
  record to the developer console instead, with the time, the chosen pool and
  its share, the character, the variant, the conditions that held and the
  recent list.
- Torchsnap embeds Inter, in upright and italic faces, and Geist Mono. Every
  window uses Inter; key caps, code in the update notes and the Developer
  Tools console use Geist Mono instead of the system font Menlo, and key
  caps with a symbol (`⌘`, `⌥`, `⌃`, `⇧`, `↵`, `⌫`, `⇥`, the arrows) use
  Inter, so they look the same on every platform. The Geist Mono licence
  ships as `licenses/GeistMono-OFL.txt`.
- The launcher's footer keeps its hints on one line. Hints that do not fit
  are replaced by "… N more", and hovering or clicking it opens a list of
  the hidden hints, each of which runs its action when clicked. The keys
  work as before, hidden or not. On a small work area the launcher keeps
  the card 16 points above the bottom of the work area. It shows fewer than
  8 result rows when they do not fit, scrolls the rest, and PageUp and
  PageDown move by the visible rows. The launcher's window keeps one size
  while it shows, with room for a full page of results, so it does not jump
  while you type; a click in the empty area below a short card dismisses the
  launcher, as one beside the card does, and a click on the transparent part
  of the mascot picture does too. A double click on the figure opens its info,
  which covers the whole card.
- The shortcut recorder takes a combination at the press of its key, as the
  shortcut fields of System Settings do, instead of waiting for the key to be
  released, and shows punctuation keys as their character (`,` instead of
  `Comma`), as the launcher's key hints do. A screen reader says `Escape`,
  `Page Up`, `Page Down` and `Comma` for those keys. A shortcut that macOS
  refuses when a recording ends no longer disables the shortcuts after it,
  and Settings shows the reason next to the refused shortcut. Each shortcut
  registers on its own, in the order of the list.
- The Calculator, Clipboard History and Emoji Picker are views the launcher
  draws from the gadget's tree. The calculator answers math typed without a
  prefix: `2+2` shows `4` over the expression in a frame of its own above the
  results, the first thing selected. Enter or Cmd+C copies the value and
  records it in the history, `true` and `false` of a comparison stand out in
  the accent colour, and Down moves on to the results and Up back. A key
  pressed within 400 ms after a refresh changed the frame or put it in place
  of the selected row is ignored with "Changed, press again". The setting
  "Detect math expressions without prefix" turns it off. Typing `=` opens the
  calculator: the result of what follows `=` is the first row of the history,
  every calculation newest first, which narrows as you type, by expression and
  by result, with the matches marked and the best match first. An expression
  without a value says why above the history, and the selection starts on the
  first matching row. Enter or Cmd+C copies a result, Cmd+Return on a history
  row opens it with its details and "Remove from History", and Escape goes
  back. "Open in Calculator" (Cmd+Return) on the answer above the results
  continues there. With the history switched off, the empty list says "History
  is off" and where to turn it on, and a query that matches no calculation
  says "No matches found". The calculator's error, such as for `=s`, reads as
  a sentence in normal text behind a red error icon. The Calculator reads its
  history 2,000 entries at a time, so a history of more than about 85,000
  entries no longer goes past the 16 MiB the host allows one database result.
  The calculator uses evalexpr 11.3.1, the last MIT-licensed release, because
  evalexpr 12.0.0 and later are AGPL-3.0-only. Binary (`0b101`) and octal
  (`0o17`) literals, which evalexpr 13 added, are not supported. Hexadecimal
  literals (`0xff`) work as before.
- Clipboard History opens in the launcher, from its entry and with
  Cmd+Shift+V: the history, newest first, beside a preview of the selected
  entry with its type and when it was copied. Enter copies an entry back,
  Cmd+Backspace removes it, and typing narrows the history. An image shows a
  preview of at most 2048 pixels on its long side and its size in pixels. A
  row shows its text on one line, and an entry of only spaces, tabs or line
  breaks is listed by what it holds, such as "2 line breaks". A wrapped text
  in the detail pane fills the pane down to the facts and scrolls inside it
  when it is taller than that.
- The emoji picker shows emoji as a grid behind `:` instead of result rows,
  in rows of as many columns as fit, with the emoji at 36 points and the line
  under the grid that names the selected emoji in 14 point text. The
  selected emoji's shortcode and name show on that line, with the letters the
  query matched marked, and Enter, a click or Cmd+C copy it. Up and Down keep
  the column, and Left and Right move from cell to cell while the grid has more
  than one column; with one column they move the cursor in the search field.
  A screen reader says a cell's title with its row and column. With nothing
  typed, the grid starts with the emoji used most once two are recorded; an
  emoji used often also ranks higher for a typed query. The grid shows as many
  whole rows as fit and spreads the spare height between them, while each cell
  keeps its square.
- Open URL shows a row for a bare domain whose site the host does not know
  yet once the lookup has answered, without another key press. A URL typed
  with a scheme shows its row at once with the domain as title, and the page
  title follows. Its row ranks by how often and how recently each domain was
  opened; every opened URL used to count toward one shared row, so opening
  github.com raised whatever domain was typed next. Bangs answers from the
  bundled list at the first start and replaces it with the DuckDuckGo list when
  the download succeeds. A failed download at the first start is a warn record
  named `refresh` in the log file and the developer console. A failed "Refresh
  bang database" shows under the bangs switch in Settings until a later
  refresh succeeds, and is a warn record as well. Awake and ZeroTier no
  longer wait for the host inside a search; they answer from their last status
  or network list and refresh it in the background. A failing Awake start or
  stop and a failing ZeroTier join, leave or forget no longer show the error
  text on the action: the launcher closes first and the failure goes to the
  developer console and the log file. Without an auth client, ZeroTier still
  shows "ZeroTier auth not configured".
- The statistics on settings pages (Website Metadata, Frecency and the
  statistics of gadgets such as bangs, Calculator and Clipboard) are set in
  the size of a settings row's secondary line, 12 points. The text of a
  settings action that fails shows as a red error under the item and stays
  until the next run.
- The install review and the gadget cards in Settings no longer list
  reading a gadget's own settings or usage history, which every gadget may
  do. Uninstalling a gadget also deletes the usage history Torchsnap kept for
  it, so a gadget installed later under the same id starts without it.
- The developer console holds its records in one ring for every level, up
  to 50,000 records or 64 MiB, and drops the oldest record first. Before,
  warnings and errors had a ring of their own (2,000 records, 4 MiB) and
  the other levels one of 8,000 records and 12 MiB, so an error stayed
  after the records around it were gone. Now a flood of Debug records
  pushes an old warning out of the console as well; the log file still
  holds it. The console collects records only while it is turned on, and then
  from the start of the process. Host records about a gadget carry the
  gadget's id, and records written while one call into a gadget ran share an
  operation id.
- A console record and a line of the log file keep every field they are
  given. A record larger than the byte budget of the console's buffer loses
  its last fields and ends with the field `fields_left_out=<count>`. The caps
  on a key (64 bytes), a text value (512 bytes) and a message (4 KiB) stay.
  Control characters are escaped and long texts cut. The console's text
  filter searches the message, target, gadget id, field keys and field values
  one by one, so text that ran across two of them (`failed gadget.update`)
  does not match; `key=value` does. Text values are searched as written,
  without the quotes the row puts around values with spaces.
- Errors keep their causes. The log lines, the copied details of failed
  installs and updates, and the load failure of a gadget name each step
  with the underlying reason, and errors the app used to drop (a login
  item that cannot be read, an unreadable crash report, an icon that does
  not decode, a failed cleanup of a leftover file) leave a warning or
  debug record. The sentences the windows show are unchanged.
- A refused command call tells a gadget which argument (by number) or that
  its working directory is refused, without quoting the value, and the
  record of a command that ran no longer names the command. The values reach
  neither the developer console message nor `torchsnap.log`. The same holds
  for a refused file path of a gadget (the text says "must be absolute" or
  "outside the paths the gadget may use", without the path), an unparsable
  URL of the opener, an install input that is no `.torchsnap` file and a
  URL that is not a file when macOS opens one with the app (the scheme only).
  The failure texts of a gadget's search and command carry neither the query
  nor the command line in the log.
- A gadget's `open_path` and `reveal_path` refuse a path that is not
  absolute with the error `invalid-path("relative path")` and open nothing.
  A relative path used to resolve against the working directory of
  Torchsnap, and a string shaped like a URL (`https://...`, `file://...`,
  `zoommtg:...`) was opened as a URL past the gadget's `schemes` list. They
  run `/usr/bin/open` instead of the first `open` on the `PATH`, put `--`
  before the value and give it no standard input, so a URL or path that
  starts with `-` is not read as an option. Opening a link or a file from a
  Torchsnap window gives up after 30 seconds when macOS does not finish it,
  and logs a warning; opening or revealing an app and opening a System
  Settings pane from the launcher give up after 30 seconds too, and the
  launcher shows the action as failed.
- A gadget request with `origins = ["*"]` and a URL Torchsnap cannot parse
  fails at start with `invalid-argument`, and one with a scheme other than
  `http` or `https` fails at start with `denied`. Gadget HTTP requests ignore
  the proxy environment variables (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`,
  their lowercase forms, and `NO_PROXY`). A gadget's website lookup of a
  domain that is not cached answers `pending` and starts no fetch; `lookup`
  fetches. Decoding a website's favicon waits at most ten seconds. A favicon
  that takes longer is left out of a gadget's website lookup, which no longer
  waits for it; one that hung the decoder is never decoded again until
  Torchsnap restarts, and its site has no favicon, and one that only waited
  for a busy decoder is fetched again by a later lookup. A favicon wider or
  taller than 1024 pixels is stored as downloaded and not converted, and the
  launcher shows the fallback icon for it. An SVG favicon is stored while the
  decoder is busy. A result icon that the launcher could not load because
  the decoder was busy shows the fallback icon and is requested again.
- A gadget's `filesystem` read returns a regular file of at most 16 MiB. A
  directory, a FIFO, a device or a longer file is refused with an I/O error,
  and a FIFO no longer blocks the gadget's thread. A file read refuses a path
  with a symlink in any directory, such as one swapped in after the path was
  checked. A gadget's asset path with a backslash, or with a colon before its
  first `/`, is refused like an absolute path. A gadget icon whose path has a
  `..` segment is dropped with a warning.
- Installing a gadget refuses an archive that holds a file declaring more
  than 32 MiB uncompressed (64 MiB for the gadget's component), naming the
  file; `manifest.toml` may be 1 MiB and an icon is held to its 1 MiB limit
  while it is read, and the archive's own size claim no longer sizes a
  buffer. An archive whose WebAssembly component is over its limit or missing
  fails at once instead of when the gadget first runs. A gadget in directory
  form has the same limits, and a pipe in its folder is refused instead of
  blocking the read. Installing a gadget from something that is not a regular
  file, such as a named pipe or a folder, fails with "the gadget archive is
  not a regular file".
- A gadget's `version` must be a semantic version such as `1.2.0`. An
  installed gadget with another version no longer loads and the Gadgets page
  says why in a banner with an Uninstall button. The install review's
  "Replaces version X with Y" for versions it could not order is gone. A
  gadget manifest with a key that `[permissions]`, one of its tables or a
  `[[permissions.command]]` rule does not know is refused, naming the key.
  A key at the top of a manifest or in its `[gadget]` table that Torchsnap
  does not read puts a warning in the gadget's console, and the SDK's tests
  print the same line; the gadget loads. A refused gadget id names the id to
  use: `app.calc` reads "use `app-calc`", `plügin` "use `plugin`". A
  reverse-domain id is written with hyphens, such as
  `app-torchsnap-calculator`. A `glob` constraint of a
  `[[permissions.command]]` rule matches like the globs of
  `[permissions.filesystem]`: `*` and `?` stay within one path segment and
  `**` crosses segments, where `*` used to match `/` as well, so a rule that
  relied on `*` spanning directories needs `**`.
- The user gadget directory cannot take the id or the display name of a
  bundled gadget. The ids of `gadgets/bundled.toml` are reserved: a copy with
  such an id does not load and shows as failed, an install of it is refused,
  and a leftover archive with that id cannot be uninstalled from the Gadgets
  page. A user gadget with the display name of a bundled gadget that failed
  to load fails to load with the name in its reason, and the install review
  refuses the name too.
- Gadgets run on wasmtime 51 and may still use the wide-arithmetic
  proposal's 128-bit integer instructions. Installed gadgets are compiled
  again once on the first start.
- A gadget that is turned off or quit while a call blocks, in a loop, a wait
  for the system or an SQL statement, is cut. A command that exits with its
  output still unread no longer reports `output-incomplete` with a short or
  empty output when the machine stalls for about the half second the app
  waits for the pipes to close: the readers get another tenth of a second,
  and a background process that holds a pipe still ends the wait, after 0.6
  seconds. A command that exited is not reported to the gadget as timed out
  when a process it started still held its output pipes; the gadget gets the
  exit status and the output read so far, and the log records a warning on
  `gadget.cap.command`. A command that runs past its own timeout still ends
  with `timed-out`.
- For gadget authors: the gadget API is 0.12, a hard cut from every older
  one (0.16 shipped 0.2). A gadget built for an older API is refused at load
  and must be rebuilt against the 0.12 SDK, and Torchsnap tells the user so.
  Gadget manifests must declare the API the component was built for as
  `api = "0.12"` in `[gadget]`, which `cargo torchsnap build` writes. A
  gadget built for another API fails to start in Settings with "<Gadget> was
  made for an older version of Torchsnap. Install an updated version of the
  gadget." (or "needs a newer version of Torchsnap. Update Torchsnap."), and
  the install review refuses it with the same sentence; a manifest without
  `api` fails to load with a message that names the key. The newer-version
  message also holds when the manifest uses something this version does not
  know, such as a new kind of argument rule; of such a manifest Torchsnap
  reads only the `[gadget]` table. Torchsnap no longer guesses the API of a
  gadget from the names of its imports. A gadget that declares the right `api`
  but imports another version of an interface fails with wasmtime's own link
  error, which names the import, and a gadget import that Torchsnap does not
  know is refused when the gadget loads. The WIT is two packages, `torchsnap:host`
  (the services a gadget calls) and `torchsnap:gadget` (what it exports). A
  gadget needs only the `lifecycle` export; `gadget-events`, `query` and `ui`
  are optional.
- For gadget authors: a gadget keeps its state in one value. It implements
  the SDK's `Gadget` trait on the type that holds the state: `start` builds
  the value and the SDK hands it to every later call, `stop` takes it back,
  `update` receives an action on a result, a setting change, a shortcut press,
  a settings action, a finished request or a timer tick as a `GadgetEvent`,
  `query` answers a search, and `stats` answers the settings page's `stats`
  items. `define_gadget!` wires the type, so no `thread_local!` is needed and
  nothing needs a stub for what the gadget does not use. A failed action
  returns `Cmd::show_message`: the launcher shows it as the action's error,
  and the settings page as the item's. The exports that carried these
  events, `types`, `setting-events`, `shortcuts`, `messaging` and `tasks`,
  are gone with the SDK's `Lifecycle`, `Search` and `Messaging` traits.
- For gadget authors: a gadget's search prefixes come from its code
  (`Gadget::PREFIXES`, reported by `query.describe`); a manifest with
  `[gadget] prefixes` is refused. The prefixes of the bundled gadgets are
  listed in `gadgets/bundled.toml`, so they are reserved before those gadgets
  run and while they are off. A gadget that claims a prefix under a bundled
  one runs its start and is then refused, and a component without `query`
  claims no prefix. A prefix must be 1 to 8 characters long with a first or
  last character that is neither a letter nor a digit (`=`, `:`, `gh `), and a
  gadget that is not bundled may not take a prefix that starts with a bundled
  gadget's prefix; a gadget that breaks a rule fails to enable and Settings
  show the reason. In the SDK, `Gadget::query` and `Gadget::stats` take
  request structs (`QueryRequest`, `StatsRequest`), `testing::query` replaces
  `testing::search`, `Cmd::close_view` and `Cmd::rerun_query` replace
  `Cmd::close` and `Cmd::refresh_search`, `QueryResponse` replaces
  `SearchResponse`, and the async helpers are `http::fetch`,
  `website_metadata::lookup` and `command::run(..).output()`.
- For gadget authors: a search answers with a record of two trees, one for
  the rows and one for an inline view. A gadget with no rows tree takes no
  part in the list and keeps the rows it sent before when a refresh answers
  with none. Torchsnap refuses a search answer or a published catalog whole
  when one of its rows breaks a rule, as it refuses a view's tree, and names
  the row in the console; it cleans, cuts or drops nothing of a row. The texts
  of a row (title, subtitle, keywords) are lines, so a text that is no line
  fails the decode; the builders (`ui::item`, `subtitle`, `keywords` and the
  action labels) clean and cut what they are given, and the SDK leaves out
  highlight offsets outside their text and sends the first 512 rows or
  catalog entries, with a warn record for the rest. A row with a key that is
  blank, over 128 bytes, holds control characters or repeats another's, a
  title that shows nothing, an action over 4 096 bytes or a blank label
  refuses the answer. A gadget's always-on entries go through
  `catalog.publish`: `Gadget::catalog` returns `ui::Item`s and the SDK
  publishes the list after `start` and after every call that changed it, so
  Torchsnap matches them without asking the gadget on each keystroke. The
  score and highlights of an entry are ignored. `catalog.publish` answers
  what the host did with the list: taken or refused and why. The SDK sends a
  refused list again after the next call that may have changed it and tells
  the gadget through `Gadget::catalog_published`. `testing::catalog` fails a
  test whose catalog changed without being published or would be refused, and
  `testing::published` counts the publishes.
- For gadget authors: the effects of a call come as one flat list
  (`effects: list<effect>` in `view-update` and `gadget-update`). Torchsnap
  drops an effect that asks for an extension it does not know and keeps the
  other effects of the call, so an action that returns `copy` and `dismiss`
  beside a future `notify` still copies and dismisses. One warning per call
  gives the count of dropped extensions and the first kind. In the Rust SDK
  `Cmd::into_effects` and `Cmd::into_parts` return a flat `Vec<Effect>`. The
  test harness drops an extension the same way and writes a warning. The
  `Action` and `Actions` types can grow: build an action with `Action::new`
  or `Action::labeled`. A result action that answers with more than one
  `show-message`, or with a message beside a dismiss or a view request,
  writes one warning with the count to the gadget's console.
- For gadget authors: requests start per capability. `http.start`,
  `command.start` and `website-metadata.start-fetch` start an HTTP request, a
  command and a fetch, and `http.take`, `command.take` and
  `website-metadata.take-fetch` read the outcome. A gadget that imports `http`
  or `command` without `[permissions.http]` origins or a
  `[[permissions.command]]` rule is refused at load, and a start the host
  refuses says why with a `start-error` (`denied`, `invalid-argument`,
  `busy`, `not-in-call`, `other`). `requests.start-sleep` takes `duration-ms`,
  and `http-request` names `max-body-bytes`. In the Rust SDK `http::fetch`
  takes a `http::Request` built with `Request::get` or `Request::post` and its
  builder methods, `RequestError` is non-exhaustive and holds a `StartError`
  when the host did not start the request (`Lost` when it kept no outcome),
  and `command::CommandOptions::timeout` is an `Option<Duration>`, as
  `Request::timeout` is.
- For gadget authors: the error cases of the WIT follow one vocabulary.
  `denied` is the case for a grant the manifest does not give in `fs-error`,
  `clipboard-error`, `opener-error`, `http-error` and `start-error`, and
  `timed-out` the case for a request or command that ran past its timeout in
  `http-error` and `command-error`. Every error type of the host services
  ends in `other`. `opener-error` has `invalid-path` for a relative path,
  `assets-error` has `io`, and file reads say when a file is not downloaded,
  too large or not a file. A command result says when its output may be
  incomplete. The records of HTTP, commands, files, website metadata and
  frecency carry no property list; `file-metadata` has `size-bytes` and
  `modified-unix-ms` (`s64`, an `i64` in the SDK's `FileMetadata`), the log
  duration is `duration-us`, `frecency-item` has `key`, `frecency.top-items`
  reads the result list or one view, and the filesystem calls are `read` and
  `exists`. A key of a result row that starts with `view:` is not recorded for
  frecency, since that prefix belongs to the items of views.
- For gadget authors: a failed SQL call says why. `sql-handle.execute`,
  `query` and `vacuum` fail with a `sql-error` (`full`, `too-large`, `busy`,
  `constraint`, `invalid-statement`, `other`) instead of text, and
  `connection` returns an error when the gadget has no open database. In the
  Rust SDK `sql_storage` has its own `SqlHandle`, `SqlValue` (SQLite's five
  storage classes) and `SqlError`: `execute`, `query`, `vacuum`, `query_all`
  and `query_one` return `SqlError`, and `connection()` still hands out a
  handle, whose calls fail with the error the host gave. SQLite's limits on
  the shape of a statement (columns, function arguments, depth) are an
  `invalid-statement`, and a text of an error is cut to 4 KiB.
- For gadget authors: every capability of the Rust SDK is a module with its
  own types: `assets`, `clipboard`, `command`, `filesystem`, `frecency`,
  `http`, `logging`, `opener`, `path_resolver`, `platform` and
  `website_metadata` name their errors, results and records themselves
  (`FsError`, `HttpResponse`, `CommandResult`, `CacheEntry`, `FrecencyItem`,
  `Os`, `Level`, and so on). The error types, `Os`, `Arch`, `Level`, `Value`,
  `HttpMethod` and `Metadata` and the records of responses and results are
  `#[non_exhaustive]` (`SqlValue` and `Field` are not), and a test builds a
  record with `new`. No public item of the SDK is a generated type. The
  logging macros are `trace!`, `debug!`, `info!`, `warn!` and `error!` with
  `key = value; "format {}"` syntax, and `logging::op` wraps something that
  takes time; `logging.enabled` takes the level of the record, and a release
  build answers yes only for warn and error, so gadgets format no `trace!`,
  `debug!` or `info!` record there. The SDK's `ui` module holds what a gadget
  builds with: the shared components, the primitives and the rows. The
  encoders and the wire text are in `model`, which promises nothing and is
  meant for the host and for tests.
- For gadget authors: a gadget's JSON is snake_case throughout, in a view's
  tree as in rows: the slot `open_settings`, the icon kinds `hero_icon`,
  `data_url`, `asset_icon` and `app_icon`, and a row's `title_highlights`
  and `subtitle_highlights`. A gadget built with the SDK writes them;
  hand-written JSON with other names is refused, and so is an action or a set
  of actions with a field it does not know, such as a misspelt slot or
  `destructive`. No WIT record ends in `props: list<prop>`: a new datum takes
  a typed field before 1.0. `collection-state` has `visible:
  option<item-range>`, `host-state` has `images-missing: list<string>`, and
  `ui.close` takes the session id alone. The arguments of an `extension` are
  `extension-arg` with an `extension-value`. `Event::Selected { stop_key_path,
  key }` carries the key path of the tabgroup, list or grid the selection
  rests in beside the key; `Cmd::select_in(stop_key_path, key)` selects in a
  named stop, for a key that two stops hold, and `Cmd::select(key)` selects in
  the first stop that holds the key. In the WIT, `selection-changed` carries a
  `selection` record and `select` a `select-target`. The test session's
  `select(key)` names the stop that holds the key, and `select_in` names one.
  `ui::Icon`, `ui::Slot`, `Event`, `Surface`, `Effect`, `SubEntry`, `TaskWork`
  and `TaskKind` are not `#[non_exhaustive]`, so a `match` on them needs no
  `_` arm, and a case added to one of them in a later API is a hard cut like
  every other change before 1.0.
- For gadget authors: the manifest of a gadget has changed in these ways.
  Periodic work is a timer in `subscriptions` (`Sub::every`) instead of
  `[[tasks]]` and `[schedules.<id>]`, which are refused. Settings page `stats`
  and `action` items name their `id`. Shortcut and settings item ids and view
  names use lowercase letters, digits and inner hyphens. `[storage.sql]` grants
  the database by itself, and the `icon-cache` permission is now `app-icons`.
  - Development builds and gates. `cargo test` builds the test executables of
  the workspace crates, except `torchsnap-app`'s, with `split-debuginfo =
  "off"`, so the rustc wrapper kache runs no `dsymutil` on them; their
  backtraces show no file and line for the tested crate's own code, and
  `CARGO_PROFILE_TEST_SPLIT_DEBUGINFO=unpacked` brings split debug info back
  for a build. `just test`, and so `just fullcycle`, builds every gadget and
  stages the bundled ones before the root workspace's tests, and those tests
  fail instead of skipping when a gadget has no build
  (`TORCHSNAP_REQUIRE_GADGET_BUILDS=1`); `just coverage` does the same. `just
  doctor` lists ripgrep and git as required tools, which `just lint` needs,
  and a test in `tools/tests/` fails when a tool that `just fullcycle` calls is
  missing from the doctor list.
- `rust-toolchain.toml` pins Rust 1.100.0. The workspaces build without new
  warnings: the code uses `Atomic::try_update`, and a
  dependency only macOS code uses sits in the macOS target tables.
- GPUI is updated to Zed's main branch of 2026-12-04 (revision 2ef6b6b4).
  Text breaks lines after a hyphen. Glyph edges shift by sub-pixel amounts
  and shadows differ by a few brightness levels, so the reference pictures
  are recorded again.

### Removed

- The Tauri build and its React windows. Building Torchsnap or a gadget needs
  no bun.
- The Theme choice of Settings, Appearance; the windows follow the system's
  appearance.
- The Undo button on the Gadgets page. An install, update or uninstall
  takes effect after a restart, and a change that waits can no longer be
  taken back. Installing the old archive again reverts an update or an
  uninstall. A gadget with a waiting change shows Uninstall like any other,
  and one removed on restart shows no button. Replacing or uninstalling a
  gadget no longer leaves a `.<id>.torchsnap.prev` file in the gadgets
  folder.
- The Advanced section of Settings, General; its Control API and Developer
  console switches are on the Developer page.
- The developer console's tree view and span rows. It lists one flat row per
  record.
- For gadget authors: the `[schedules.<id>]` table and the `[[tasks]]` array
  of the manifest, the `scheduled` event of `gadget-events`
  (`GadgetEvent::Scheduled` in the SDK) and the console thread `task:<name>`.
  A manifest that still has the table is refused, and the message points to
  `Sub::every`.
- For gadget authors: the `sql-storage`, `settings` and `frecency`
  permission keys. Every gadget may read its own settings and usage history.
- For gadget authors: the gadget interfaces `types`, `setting-events`,
  `shortcuts`, `messaging` and `tasks` and the `execute` function of
  `search`. Actions, settings actions, setting changes, shortcuts and timers
  reach a gadget through `gadget-events.update`, and an icon is the SDK's
  `Icon`. The SDK's `Lifecycle`, `Search` and `Messaging` traits, the guest
  traits of the removed interfaces, `EntryIcon`, `ScoredEntry`, `PostAction`,
  the `Gadget::handle_message` hook, `testing::message`, the macros
  `define_legacy_gadget!`, `impl_noop_messaging!` and `impl_noop_tasks!` and
  `CatalogEntry` are gone too, as are the WIT types `post-action`,
  `custom-ui` and `inline-ui`.
- For gadget authors: the blocking `http::fetch`,
  `command::run(..).invoke()` and `website_metadata::lookup_blocking`, with
  the `lookup-mode` argument of `website-metadata.lookup` and the SDK's
  `command::run_async` with raw options, which the command builder replaces.
  A gadget starts a task and awaits `http::fetch`, `command::run(..).output()`
  or `website_metadata::lookup`. A gadget that imports one of the removed
  interfaces does not load.
- For gadget authors: the `nodes` case of the WIT's property `value`, the
  `root` field of a tree (its first node is the root), `gadget-events.describe`
  and `gadget-info` (the prefixes come from `query.describe`),
  `command-error.permission-denied` and `http-error.invalid-url` (a refused
  start is a `start-error`), `command-result.timed-out`, which was never set
  (a command that runs too long ends with `command-error.timed-out`), and
  `website-metadata-error.permission-denied` (a gadget without the grant is
  refused at load). The same goes for the fields `sections` and
  `section_height` of `VirtualGridProps`: a grid has no sections, and a tree
  that sets either field on a `virtual_grid` is refused as an unknown field.
- For gadget authors: the TypeScript SDK `@torchsnap/gadget-sdk` and the
  `frontend/` folders. `[frontend]` tables in a manifest are ignored. The
  messages `stats`, `clear_history` and `refresh` are gone; a settings page
  names each `stats` and `action` item by an `id` and the gadget answers by
  that id. The host draws the settings pages of gadgets, so ZeroTier's own
  settings panel is gone, and so is its `forget` message; the Forget row
  action covers it.

### Fixed

- Blobs of the clipboard history, the icon cache and the favicon store are
  written to a temporary file and moved into place, so a crash or power
  loss while saving no longer leaves a truncated file that later loads as
  valid.
- In the launcher, the highlighted letters of an app or settings pane
  whose name holds an invisible or bidi control character are the
  matched ones, not their neighbours. A bang whose query names its own
  service, such as `!g Google`, highlights the service name at the end of
  its row instead of the query, and a ZeroTier network whose name holds an
  emoji or another character outside the Basic Multilingual Plane highlights
  the letters the query matched, instead of letters before them.
- A gadget's SQL cannot index an internal table of a full-text table, such
  as `notes_data` of the FTS5 table `notes`. An FTS5 rebuild over an
  expression index there recursed without end and aborted the app. A
  database that already holds such an index does not open, and the gadget's
  console says why. A statement that makes a table such an internal table,
  as a rename of a full-text table can, fails the same way and ends the
  database's use until the gadget starts again.
- A gadget's SQL call with many statements in its text, such as 100 000
  times `SELECT(1);`, no longer crashes Torchsnap; it fails with "Multiple
  statements provided" like a call with two, and the gadget's database
  goes on. A gadget that opens SQL storage handles without end no longer
  crashes Torchsnap either: its call fails with "too many open SQL handles"
  and only that gadget is affected.
- A gadget that crashes, is stopped at its time limit, fails to start or is
  turned off between its own `BEGIN` and `COMMIT` no longer leaves its
  database inside that transaction. Torchsnap rolls the transaction back
  and writes a warning to the console. Before, the gadget's next start
  found the half-done writes, could not begin a transaction of its own,
  and lost every later write when Torchsnap quit.
- A gadget action that panics no longer closes Torchsnap. The launcher
  footer shows "<title> failed: a background task failed". The same holds
  for an icon whose reading or decoding panics: the row shows the fallback
  icon. A gadget whose shutdown panics while the app quits no longer keeps
  the gadgets after it from being turned off; the panic is written as an
  error with the console target `gadget.disable`. A gadget that panics while
  handling a setting change no longer stops every other settings reaction
  until the next restart; the panic is logged with the gadget's id. When more
  than 256 changes pile up unread, every setting is applied again with its
  current value instead of dropping the missed ones.
- Switching a gadget off while it starts no longer runs its `disable()`
  during its `enable()`. Quitting while a gadget starts no longer leaves it
  enabled without its `disable()` having run.
- On macOS, an interrupted wait in wasmtime's handler for gadget crashes
  could abort Torchsnap. Gadgets run on wasmtime 51, which resumes the wait
  instead.
- A gadget or website icon whose file declares a huge picture is no longer
  decoded: a raster picture wider or taller than 4096 pixels (1024 for a
  website icon), or one whose decoding would take more than 64 MiB, is
  refused from its header before memory is allocated for it, and the icon
  falls back as for any picture that does not decode. Before, a file of a few
  KB could make the app allocate hundreds of MiB.
- A gadget or website whose icon or picture makes the image decoder hang no
  longer stops the icons of every other gadget and website. Each gadget
  decodes two pictures at a time and each website one, and a decode that has
  itself run for 15 seconds makes way for the next picture of someone else. A
  gadget with one such decode goes on with the other; with two, it gets no
  pictures until one of them ends or it is turned off and on, and its card in
  Settings and its console say which of the two it is. Time a picture spends
  waiting for its turn does not count toward the 15 seconds. All icons of one
  website share its turn, however many icon files the site serves.
- A gadget's `[shortcuts]` manifest section registers its global shortcuts.
  The manifest was parsed but the host never registered it. A press reaches
  the gadget as the `shortcut` event with the shortcut's id.
- The install review lists every file read a gadget can use on this Mac. A
  pattern such as `${home}/.ss\h/**` could reach `~/.ssh` while the review set
  it aside under "+N for other systems", and so could reads below `/etc`,
  `/var/lib` and `/usr/share`. A backslash in a filesystem pattern now matches
  a backslash and escapes nothing, and only Windows drive paths and the
  Linux-only `/proc`, `/sys` and `/run` are set aside.
- The website metadata cache no longer deletes its favicon files when its
  database cannot be queried for the keys still in use. The cleanup waits for
  the next round. A stray file in a cache folder no longer crashes the cache
  cleanup.
- A system clock set before 1970 no longer crashes Torchsnap. The frecency
  ranking reads it as time 0. A gadget request that accepts invalid TLS
  certificates fails with a transport error, instead of crashing Torchsnap,
  when the HTTP client cannot be built.
- A Torchsnap that stopped answering and was taken over by a newer start
  no longer removes the newer one's single-instance socket when it quits
  at last. Before, the next launch started a third instance instead of
  reaching the running one. Quitting right after the start no longer leaves
  the control server or its socket file behind, and a quit does not remove the
  control socket of a successor that took the path over.
- Quitting after a failed settings write no longer writes the older value
  of a setting over one that another part of Torchsnap stored just before
  (the updater, a gadget turned off after a crash). Quit used to skip the save
  when nothing was queued, so settings from an earlier failed save were lost
  even when the disk had recovered.
- Torchsnap starts on default settings when `settings.json` cannot be
  parsed as a flat JSON object, instead of quitting at every launch. The
  damaged file is kept as `settings.json.broken-<date>-<time>` next to
  the new one, the launcher shows "Settings were damaged and reset" with
  a "Show file" button until it is dismissed, and the welcome window does
  not open again. A start that fails writes the reason to the log file and
  shows an alert, "Torchsnap could not start", instead of quitting without a
  trace.
- A link in release notes is opened only when its target has no user-info
  part (`https://apple.com@evil.example/`), a plain ASCII host name or
  IPv6 address and a valid port. Before, only the scheme was checked.

### Security

- wasmtime 51.0.0 brings the fixes for the wasmtime advisories published
  after 49.0.5: GHSA-2674-w29h-wqvj, GHSA-43j2-gcp4-m22g,
  GHSA-5m8g-xhq4-4h93, GHSA-f8mm-ggr3-89wh, GHSA-hj27-mpw9-ff4c,
  GHSA-rc4p-x33f-vpr2, GHSA-wvgq-g5hf-6gm6, GHSA-xrvr-8678-5wp8 (fixed in
  49.0.6) and GHSA-f2pq-268w-886c (fixed in 49.0.7).
- A gadget's HTTP request that is redirected to an origin its manifest
  does not list fails with `denied` naming that origin. Before,
  Torchsnap followed the redirect.
- Gadget HTTP requests no longer reach loopback, private, link-local or
  shared (CGNAT) addresses, whether named in the URL, reached by a
  redirect or returned by DNS for a name. An origin that names
  `localhost` or an IP address in the manifest, such as
  `http://localhost:9993`, still reaches exactly that address and port,
  but not through a redirect from a public address. A name whose DNS
  answer is such an address (a Tailscale MagicDNS name, a name on a
  company's internal DNS, `nas.local`) is refused unless the manifest
  lists its origin under `local-network`. A refusal reaches the gadget as
  `denied`.
  On an IPv6 network, a device's global address counts as public: another
  device on the network, the router or a service on the Mac that listens
  on all addresses stays reachable that way. VPN tools that answer names
  with addresses from `198.18.0.0/15` (fake-IP mode) resolve names
  themselves, so the check does not hold under them.
- A gadget manifest whose `[[permissions.command]]` rule names an opener
  (`open`, `xdg-open` or `start`, bare or as a path in any directory, in any
  case) is refused. Such a rule let the gadget start any application with
  any file or URL; a gadget that opens files uses
  `[permissions.opener] open-path = true`. A command whose program is a
  symbolic link to an opener under another name is refused when the gadget
  runs it, and a command runs the file that was checked, so a link changed
  between the check and the start cannot swap in another program.
- A gadget can no longer stop Torchsnap or show images from your disk
  through an icon URL. An icon of the form `torchsnap-favicon://...` that
  the website metadata service did not issue is dropped with a warning in
  the log. Before, a short key crashed the app each time the row showed, and
  a key with `..` made the launcher draw any image file.
- A gadget's SVG icon can no longer make Torchsnap read and draw a file
  from the disk or tie up the app. An SVG icon (and the SVG favicon of a
  website) is rebuilt from a subset before it is drawn: `svg`, `g`, `defs`,
  `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`,
  gradients and `stop`, with presentation attributes, a `style` attribute of
  presentation properties, and `url(#id)` only to a gradient. An icon that
  uses anything else (`style` elements and classes, `use`, `symbol`, masks,
  clip paths, patterns, filters, markers, images, text, an entity, or a
  compressed file) shows the default icon, and so does one over the size
  limits or with numbers out of range (an arc with a radius of 1e70, a
  circle that reaches past what 500000 pixels cover), or without a
  `viewBox` of four plain numbers or a plain `width` and `height`. An SVG
  icon is drawn at most 512 pixels square.

## [0.16.0] - 2026-11-06

### Added

- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.

- `just coverage`, `just coverage-crates` and `just coverage-frontend`
  write test coverage reports for the Rust crate and the frontend to
  `target/coverage/`.
- Control API: `status` reports `focused`, whether the launcher window
  has keyboard focus; `ready`, true once the launcher has sent its
  layout and its frontend is connected, so `show`, `query` and `dismiss`
  work; and `targetMonitor`, the monitor Torchsnap last placed the
  launcher on.
- Control API: `windows` lists Torchsnap's open windows with their
  label, title, visibility and focus.
- Control API: `info` reports the process id, version, git hash, data
  folder, socket path, the tray icon's id and, on Linux, the display
  Torchsnap is connected to and its backend (Wayland or X11).
- Control API: `snapshot` reports what the launcher shows: the query,
  whether its search is still running, the results, the selected
  result, the active gadget view, whether the content is visible and
  whether the search input is the active element. It answers with error
  `-4` when the launcher does not reply within two seconds or reloads
  before replying.
- `just lint-shell` runs shellcheck on every shell script in the
  repository, found by file extension and shebang. `just lint`, and so
  `just fullcycle`, runs it. Shell recipes inside the justfiles are not
  checked.

### Changed

- `just doctor` lists shellcheck as a required tool.
- The emoji picker uses `emojibase-data` 18 (Emoji 18). It lists nine more
  emoji: 🫫 🫹 🫺 🫌 🫝 🛙 🪋 🪌 🪍.
- Tauri is updated to 2.12.5, scraper to 0.29, zip to 9 and wit-bindgen
  to 0.63; the Tauri plugins and the `@tauri-apps` packages move to their
  matching 2.x releases.
- Control API: `query` and `dismiss` answer with error `-1` when the
  launcher's frontend is not connected, instead of reporting success
  for a command it never received. `dismiss` then leaves the launcher
  as it is; `hide` still hides it.
- On macOS, `just build` without `--release` and `--sign` makes only
  `Torchsnap.app`, no DMG. No recipe reads the DMG of such a build.
  Making it took about half a minute, and its Finder step could hang.
  A `just build` with nothing changed went from about 50 s to 15 s.
  Release builds and `--sign` builds still make the DMG.
- The host library is built only as an `rlib`, no longer also as a
  static and a dynamic library. On an Apple silicon Mac, `cargo build`
  after a one-line change went from about 2.95 s to 2.31 s and
  `cargo test --no-run` from about 3.04 s to 2.54 s.
- The launcher window is 64 logical pixels shorter. The card's shadow
  above the card fits in the space kept for the mascot, so no separate
  pad sits above it. Where the window manager places the window
  itself, as GNOME does, the card sits up to 64 px higher.
- The launcher window is placed in the monitor's work area, the part
  that the menu bar, Dock, task bar and panels leave free. The card
  sits a quarter of the way down that area, and the window's top stays
  inside it. Wayland desktops place the window themselves and are not
  affected.

### Removed

- The devcontainer for running Claude Code in isolation, with
  `just devcontainer` and `just devcontainer-reset-caches`. The Docker
  volumes it created (`torchsnap-*`: shell history, Claude login, cargo
  and bun caches) stay on a machine until removed by hand.

### Fixed

- The `template` gadget declares the `opener` permission its code needs.
  Before, the host refused to enable it with "imports interfaces without
  matching permissions: [opener]", and so refused every gadget copied
  from it.
- `tools/memsnap sample` without `-d` runs under the macOS system bash
  (3.2) instead of stopping with "duration_args[@]: unbound variable".
- Switching between `just build` and plain `cargo` or `just start` no
  longer recompiles the 64 crates that build C code. `.cargo/config.toml`
  now gives cargo the same `MACOSX_DEPLOYMENT_TARGET` as `tauri build`.
  On an Apple silicon Mac, `cargo build` after `just build` went from
  about 25 s to 3 s, and the Tauri build after `cargo build` from about
  29 s to 9 s.
- A `just build` in which neither the frontend nor a bundled gadget
  changed no longer recompiles the app to embed them again; on an Apple
  silicon Mac a debug build went from about 15 s to 9 s. `vite build`
  keeps the timestamps of files in `dist/` whose content did not change,
  and staging keeps gadget archives whose content did not change.
- Control API: the socket file has mode `0600` from the moment it
  appears. Its mode came from the umask, so on a Linux system with a
  permissive umask and a home folder other users can enter, they could
  connect to it.
- Replacing a query that has a gadget prefix with text that does not
  start with that prefix, by typing over the input or with the control
  API's `query`, no longer puts the old prefix back in the input. After
  `=2+3`, a `query` with `!b2` showed `=b2`, typing `a` over the input
  showed `=`, and deleting the leading `=` showed `=+3`.
- App launcher: after a failed refresh, a search within 30 seconds starts
  no new one. Before, a failing Spotlight cost an `mdfind` run on every
  keystroke.
- App launcher on macOS: when Spotlight returns no application, or none
  the launcher lists, the launcher keeps its app list and its icon cache.
  Before, it replaced the list with an empty one and deleted every cached
  icon, so no application could be launched until a later refresh found
  applications again.
- App launcher on macOS: an `mdfind` run that takes longer than 30 seconds
  is stopped with SIGKILL and counts as a failed discovery, so the app list
  stays and the refresh is tried again. Before, a hung `mdfind` stopped all
  app refreshes until Torchsnap restarted.
- macOS 27: a left-click on the menu bar icon toggles the launcher again,
  and a right-click opens the menu. Before, every click opened the menu.

## [0.15.0] - 2026-10-21

### Changed

- Command grants now bound what a gadget can do to what the install
  review shows. A rule names its program by absolute path or by a bare
  name; a relative path such as `bin/tool` is rejected. A gadget can
  pass a working directory only inside the `cwd` its rule declares;
  without one, the program runs in an empty folder that exists only for
  that run. Programs get locale settings, `TZ`, a fixed `PATH`
  (`/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin`) and
  `HOME` and `TMPDIR` pointing at empty folders of their own, instead of
  Torchsnap's environment; a program outside that `PATH` needs an
  absolute path in the rule. A gadget can set only the environment
  variables its rule declares in `[permissions.command.env]`, never
  `PATH`, `HOME`, `TMPDIR`, `LD_*`, `DYLD_*` or the interpreter and tool
  variables that make a program run other code. Folders, paths and fixed
  values in a rule cannot point into Torchsnap's data folder, which holds
  every gadget's data, and a program cannot run in or be handed a folder
  that lies in or contains it; the install review refuses a gadget whose
  rules do. The install review shows each rule's folder and variables,
  says that programs run outside the gadget's sandbox with your rights,
  and marks rules that accept any argument or any variable value.

### Fixed

- A gadget's SQL can no longer attach other SQLite databases or write
  copies of its database to other places with `VACUUM INTO`, nor change
  SQLite settings that apply to the whole app (`temp_store_directory`,
  `data_store_directory`, `soft_heap_limit`, `hard_heap_limit`), nor
  write SQLite's internal schema or index tables directly; it reaches
  only the gadget's own database. Plain `VACUUM` is no longer available
  to gadgets.
- When "Install and Restart" fails while downloading the update, the
  update window says that Torchsnap could not download the update from
  github.com. Before, it said Torchsnap could not get update information
  from torchsnap.app.
- A clipboard history entry no longer shows, or is found in search by,
  text from a copy it does not contain. Copying twice in quick
  succession could cause this.
- Clipboard history no longer keeps entries it cannot paste or entries
  without content. Pasting an entry while old entries were being
  removed, a failed write while storing a copy, or a failure while
  deleting or clearing could leave such entries, or leave stored copies
  on disk that nothing removed. Leftover files are removed when the
  clipboard gadget starts.
- When a gadget fails to start, Settings say so under its switch, with
  the reason, and the switch stays on. A Retry button starts the gadget
  again. Before, the gadget looked enabled but did nothing, and a gadget
  that failed while Torchsnap started kept its global shortcut.
- Gadget settings pages get the styles their gadget ships for them.
  Before, those styles applied to the gadget's row under Installed
  Gadgets instead.

## [0.14.1] - 2026-10-20

### Fixed

- On Macs with displays of different scale factors, such as a Retina
  MacBook next to a non-Retina display, the launcher and the settings,
  developer tools, update and welcome windows open on the screen with
  the mouse pointer, and those windows open centered on it. On setups
  with displays of different heights, the launcher opens a quarter of
  the way down the screen with the mouse pointer, whichever screen holds
  the window with keyboard focus.

## [0.14.0] - 2026-10-03

### Added

- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.

- Torchsnap installs with Homebrew:
  `brew install --cask jakobwesthoff/tap/torchsnap`.
- When an action in the launcher fails, the launcher stays open and its
  footer shows what failed and why, for example `Eject Disc failed: …`,
  until the next key press or action. Before, nothing showed. This also
  covers:
  - Lock Screen, Start Screen Saver and Eject Disc when the tool behind
    them exits with an error. Before, the launcher closed as if the
    command had worked.
  - Copying a calculator result, and copying or removing a clipboard
    history entry. Before, the calculator only logged the failure and
    the clipboard showed nothing.
- Gadget views can report and react to failed actions:
  - `useLauncher().showError(message)` shows a failure of the view's own
    action, such as a `sendMessage` call, in the launcher footer.
  - `useLauncher().onExecute()` returns a promise that rejects with the
    error message when the action fails. The launcher already shows the
    error, so a view may ignore the promise. In tests,
    `MockGadgetContextProvider` still accepts an `onExecute` override
    that returns nothing.

### Changed

- New artwork:
  - The app icon shows Snappy's face rising under a night sky with an
    aurora. On macOS 26 it follows the dark, clear and tinted icon
    styles.
  - The DMG window shows a winter night with an aurora over a snowfield,
    with Torchsnap and the Applications folder on the snow and a
    campfire between them. The window is a little larger.
  - The General page of the settings shows Snappy's emblem above the
    build version. Snappy peeks up a little on hover, and clicking opens
    torchsnap.app in the browser.
- Snappy's costumes:
  - Snappy comes in 626 costumes instead of 189. A newer image model
    redrew most of the earlier ones close to their old look. Every
    mascot has a reviewed alt text, and the owls inside the costumes are
    drawn at about the same size.
  - The costumes are sorted into new themed groups. Mascots that only
    relate to a holiday, such as the cartoon rabbits at Easter, now show
    all year and also turn up more often on the holiday. The mascots
    that are the holiday itself, such as pumpkins, Santa and Easter
    bunnies, still show only then.
  - The costume is picked per character: a character with several
    versions, such as an SFW and an NSFW one, shows as often as one with
    a single version. The launcher holds back the characters it showed
    recently, so a costume seldom comes twice in a row. While a holiday
    or a full-moon night lasts, its costumes take a fixed share of the
    launches: 40% at Christmas, Halloween and Easter, 90% on New Year's
    Eve and on full-moon nights.
  - Each mascot stands on the launcher card at a point chosen for it,
    centred on the card in centre mode. As sidekick it keeps a fixed
    distance from the card's right edge without reaching past it, and
    the Escape hint sits centred below it.

### Fixed

- A search match on an emoji, a flag or an accented letter built from a
  combining mark highlights the whole character. Before, the launcher
  showed `�` in its place.
- Typing or pasting an email address such as `jane.doe@gmail.com` no
  longer offers "Open https://jane.doe@gmail.com" as a result.
- Opening an entry's settings, or an action that runs nothing because
  its entry or slot is gone, no longer counts as using the entry, so it
  no longer raises the entry's ranking.
- The "Launch at login" switch in Settings moves back when turning
  launching at login on or off fails, and stays usable when its state
  cannot be read. Before, it showed the requested state anyway, or
  stayed disabled for good.
- When the Settings, DevTools or Welcome window fails to load its
  settings or gadget list, it opens and shows the error with a button to
  reload. Before, the window stayed invisible, and opening it again
  showed it blank.
- The green window button of Torchsnap's own windows goes fullscreen
  again after the window lost focus while Option was held. Before, it
  kept zooming until Option was pressed in the window again.
- In the devtools console:
  - Ctrl+K clears and Ctrl+F focuses the filter on Linux and Windows,
    where they needed the Super key before. On every platform the two
    shortcuts do nothing while Shift or Alt is also held, and they work
    with Caps Lock on.
  - The tree view shows the end of a span whose start has left the log
    buffer, with its duration, as a top-level row. Before, it hid that
    row while the flat view showed it.
- The Control API reads at most 1 MiB per request line. A longer line
  gets a `-32600` error and the connection closes. Before, a client that
  never sent a newline made Torchsnap buffer without limit.
- A gadget manifest fails to load, with an error naming the offending
  entry, when:
  - a `[permissions.filesystem]` `read` pattern is a relative path.
    Patterns start with `/`, a substitution variable or a Windows drive
    letter. Before, the pattern never matched.
  - a `[[permissions.command]]` rule has a `glob` pattern that does not
    compile, or `timeout-ms-max`, `max-output-bytes` or
    `max-stdin-bytes` set to 0. Before, a bad glob failed only when the
    gadget was enabled.
  - a `[permissions.opener]` scheme is no URL scheme, such as `""` or
    `"https://"`. Before, it never matched a URL.
  - a `[permissions.http]` origin has no host, such as `file:///etc`, or
    has a path, query or fragment, such as `https://api.example.com/v1`.
    Before, the first became the meaningless origin `null` and the
    second granted the whole host.
  - `permissions.sql-storage = true` and the `[storage.sql]` table do
    not appear together. Before, such a gadget loaded without a
    database.
  - `manifest.toml` in a gadget directory is a symlink to a file outside
    the directory. Before, the host read the outside file as the
    manifest.
- Gadget frontend files whose names contain spaces, `%` or non-ASCII
  characters load. Before, the request failed with "file not found".
  A request that hits an internal error answers with status 500 instead
  of never finishing.
- Running an entry or sending a message to a gadget that was turned off
  in the meantime fails with "gadget is disabled". Before, the call
  reached the turned-off gadget and failed with whatever error its
  torn-down state produced.

## [0.13.0] - 2026-09-25

### Added

- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.

- Rust gadgets can implement `Messaging` from the gadget SDK instead of
  `MessagingGuest`: one enum lists every method the frontend calls,
  and the SDK decodes each call into it and rejects unknown methods
  and mismatched payloads before gadget code runs. The JSON helpers
  `parse_payload` and `to_response` are no longer in the prelude.
  Import them from `torchsnap_gadget_sdk::messaging`.
- Gadget views get `openSettings()` from `useLauncher()`. It opens the
  Settings window on the gadget's own section and closes the launcher,
  as returning `open-settings` from `execute()` does.
- Settings explains a global shortcut that does not work below its
  row: no shortcut set, not a valid shortcut, already used by another
  Torchsnap shortcut, or refused by the system because another app
  may hold it.

### Fixed

- Enter on a calculator result, inline or after `=`, and a click on a
  calculator history row copy the result and close the launcher.
  Before, nothing was copied and the launcher stayed open.
- The gadget SDK's test helpers `setupSdkGlobalsForTesting` and
  `MockGadgetContextProvider` load. They imported the host sources from
  a wrong path. `MockGadgetContextProvider` also provides the
  keybinding context, so components that register key bindings render
  in tests.
- While typing fast, a slow gadget's results for an earlier keystroke
  no longer replace the results of the current one in the host. Before,
  an action could run with the older entry, or do nothing because the
  entry was gone.
- The gadget interface docs name the filesystem permission section
  `[permissions.filesystem]`, the name the manifest parser accepts.
  They said `[permissions.fs]`, which grants nothing.
- Gadget views opened in the launcher see whether their gadget is
  enabled. Before, they got the flag of whatever the launcher showed
  earlier, usually no value at all, which reads as disabled.
- One global shortcut that cannot be registered no longer takes the
  others with it. Before, an invalid launcher shortcut, two shortcuts
  on the same keys, or a combination another app holds left no
  shortcut working at all, and a missing launcher shortcut stopped
  shortcut updates until restart. Each shortcut now registers on its
  own; on a collision the launcher shortcut wins, then the gadget
  registered first.
- A gadget command permission with a `path-under` constraint no longer
  accepts a path that goes through a symlink whose target does not
  exist. Writing to such a path would have created the target outside
  the allowed folder.
- A Clipboard Manager retention of 0 days, or a value too large to
  store, no longer deletes the whole clipboard history. Retention is
  at least one day.
- A gadget whose `manifest.toml` names a view or settings component
  that its bundle does not export shows an error card naming the
  missing export instead of "Loading…" forever.
- Recording a shortcut no longer accepts a single key or Shift plus a
  key, which took that key away from every other app. A shortcut needs
  Cmd, Ctrl or Alt, or is an F-key on its own. While recording, a hint
  says so, and a combination that does not qualify keeps the recorder
  listening instead of ending it.
- Letter shortcuts inside the launcher, such as Ctrl+D and Ctrl+U for
  scrolling, keep working while CapsLock is on. Shortcuts with Shift
  and a letter work at all now, including the Cmd+Shift+R (Reveal) and
  Cmd+Shift+O (Open With) hints shown in the launcher footer.
- On macOS, a recorded shortcut keeps Ctrl and Cmd apart. Before,
  pressing Ctrl+Space saved Cmd+Space, and Cmd+Ctrl+K saved Cmd+K.
- The emoji picker finds ©, ® and the keycap emoji (#, * and 0 to 9),
  which never showed up before.
- "Open settings" on a gadget's result, such as ZeroTier's "token not
  configured" entry, opens the Settings window on that gadget's page.
  Before, it only closed the launcher.
- A gadget whose launcher view, inline result or settings panel fails
  to render shows an error card naming the gadget instead of blanking
  the whole window. The launcher card offers "Go back". Any other
  render error in a window shows the error and a "Reload window"
  button.
- A gadget whose WASM binary does not compile no longer stops
  Torchsnap from starting. It is skipped, the error is logged, and the
  other gadgets load.
- The Clipboard Manager no longer panics when its database cannot be
  opened. The gadget is disabled instead. Turning the gadget off closes
  its database. A clipboard history opened before the gadget has
  finished starting gets an error instead of a panic.

### Changed

- Shortcuts show their modifiers in one order on every platform: Ctrl,
  Alt, Shift, then Cmd (⌃⌥⇧⌘ on macOS). On Windows and Linux the
  recorder also accepts the Windows or Super key, shown as "Win" or
  "Super".
- The Clipboard Manager's settings show statistics and offer "Clear
  All" only while the gadget is on, and "Clear All" stays unavailable
  while the history is empty.
- Gadget API 0.2.0: the WIT package `torchsnap:gadget`, the Rust SDK
  and the TypeScript SDK move to version 0.2.0 together. An entry's
  actions sit in fixed slots, and the slot decides the key: `primary`
  (Enter or a click), `secondary` (Cmd+Enter), `copy` (Cmd+C),
  `reveal` (Cmd+Shift+R), `delete` (Cmd+Backspace) and `open-settings`
  (Cmd+,). Each action carries a command that the host hands back
  unchanged to `execute(command)`. Rust gadgets implement `Search`
  with their own `Command` type, and gadget views run an entry's
  action with `onExecute(entryId, slot)`. Gadgets built against 0.1.0
  need changes and a rebuild.
- Gadget API: to open its settings, a gadget returns the new
  `open-settings` post-action from `execute()`
  (`PostAction::OpenSettings` in the Rust SDK).
- Settings → General lists Updates before Advanced, and every settings
  row keeps a gap between its text and its switch.

### Removed

- Gadget API: the `custom` and `open-with` action ids, and the entry
  `data` field. A command on each action replaces `data`, and the
  Rust SDK's `data` module is no longer public.

## [0.12.0] - 2026-09-24

### Added

- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.

- Torchsnap updates itself. "Check for Updates..." in the menu-bar
  menu, or the button in Settings → General, opens a window with the
  notes of every version since yours. "Install and Restart" downloads
  the update, checks that it is signed by the Torchsnap project,
  replaces the app and restarts it, showing the launcher once it is
  back. "Later" keeps the update in the menu-bar menu, "Skip This
  Version" stops automatic checks from offering it again. Coming from
  0.11.1 or earlier, install this version by hand once; later versions
  arrive through the update window.
- Automatic update checks: once a day, Torchsnap asks torchsnap.app
  for the newest version. They run only after you agreed in the
  welcome window or turned them on in Settings → General. The request
  carries your IP address and nothing else about you.
- A welcome window introduces Torchsnap on the first start after
  installing or updating to this version and sets up the shortcut,
  launch at login and whether to check for updates automatically. It
  finishes when you press the shortcut, and opens again from Settings →
  General → "Show Welcome".

### Fixed

- Opening Torchsnap again while it was still starting showed the
  launcher and hid it again at once. The launcher now stays open.

## [0.11.1] - 2026-09-24

### Fixed

- One non-family-friendly Snappy costume was shown stretched wide and
  misplaced above the launcher, because its image was not square. The
  asset build now rejects mascot images that are not 1024×1024.
- Snappy appeared larger in most costumes added in 0.11.0 than in the
  others. Those costumes are scaled down to the usual size.

## [0.11.0] - 2026-09-24

### Added

- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.

- `.torchsnap` gadget files open in Torchsnap from Finder (double-click
  or "Open With"), and Finder shows them with their own document icon.
  Paths passed on the command line open them too, also when Torchsnap
  is already running.
- Installing another version of an installed gadget updates it and
  keeps its data and settings. Installing an older version shows a
  warning first. A version that could not open the installed version's
  stored data (fewer storage migrations) is refused with instructions.
- Each gadget in Settings → Gadgets shows its version and a permission
  line naming what it touches (programs, network, files, links,
  clipboard, its own data), which expands into the details. Groups that
  reach beyond the gadget's own data are labelled "Broad access", and
  paths that only apply to another operating system are set aside.
- Settings → Gadgets lists installs, updates and uninstalls that wait
  for a restart, each with an Undo, and a bar with the number of
  pending changes and "Restart now". Uninstalls can be undone as well
  until Torchsnap restarts. The list keeps showing pending changes
  after Settings is closed and reopened, and after "Restart now"
  Torchsnap opens Settings → Gadgets again.
- Starting Torchsnap a second time shows the launcher of the running
  instance instead of starting another one.
- Nine new Snappy costumes in the regular rotation, and five
  Christmas-movie costumes that join Santa during the Christmas window.

### Changed

- Every gadget install shows a review first: the gadget, where the file
  came from, and every permission it asks for, grouped the same way as
  in the permission line. For an update, the review marks permissions
  that are new or removed. Nothing is installed until you confirm, and
  several files are reviewed one after another.
- Gadget archives larger than 16 MiB are rejected at install.
- Gadgets that ship with the app are labelled "Bundled" instead of
  "System" in Settings → Gadgets.

### Fixed

- Uninstalling a running gadget no longer leaves its data behind, lets
  the still-running gadget recreate it, or claims success while its
  settings reappear on the next start. Its data and settings are
  removed on the next start, before any gadget loads.
- A gadget can be uninstalled and installed again, or installed and
  removed again, without restarting Torchsnap in between.
- Dropping gadget files after switching settings sections no longer
  installs them twice, and a failed install among several dropped
  files is no longer hidden behind the next file.
- The ZeroTier gadget's warning results (token missing, token rejected,
  service not running) appeared under every search. They now appear
  only when the query starts with `zerotier` (or at least `zer`), is a
  network ID, or matches a remembered network.
- The ZeroTier gadget kept reporting the ZeroTier service as not running
  after it started, until the gadget was re-enabled. It now checks again
  on the next ZeroTier search, at most every 5 seconds.
- Pressing Enter on the ZeroTier "daemon not running" result showed an
  error. The result is now informational and has no action.

## [0.10.0] - 2026-09-23

### Added

- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.

- `just build --sign` code-signs the macOS bundle with the hardened
  runtime and the entitlements gadget code needs to run under it: ad-hoc
  by default, or with the identity in `APPLE_SIGNING_IDENTITY`. The README
  describes ad-hoc signing and the variables for Developer ID signing and
  notarization.
- With Developer ID signing and notarization credentials set,
  `just build --sign` also notarizes the DMG and staples its ticket, so
  Gatekeeper accepts the DMG as well as the app inside it.
- `just release-build <version>` and `just release-publish <version>`
  build, notarize and publish a release from a Mac; the README section
  "Releasing" describes the setup and the steps.
- A CI workflow runs `just fullcycle` on pushes to `main` and on pull
  requests.

### Changed

- The app and the DMG are signed with a Developer ID and notarized by
  Apple. After a download, macOS asks once whether to open the app;
  removing the quarantine flag by hand is no longer needed.
- The app bundle is named `Torchsnap.app` and the DMG
  `Torchsnap_<version>_<arch>.dmg`, following the product name. The
  bundle identifier `app.torchsnap` stays, so settings and installed
  gadgets carry over.

### Removed

- The ZeroTier gadget is no longer bundled with the app. Its source stays
  under `gadgets/zerotier/`, and `just build-gadgets` still builds it.

## [0.9.3] - 2026-09-21

### Fixed

- `just install` failed on a fresh checkout: it generated the app icons
  before installing the JS packages, so the icon step fetched Tauri's legacy
  pre-1.0 `tauri` package from npm instead of using the project's Tauri CLI.

## [0.9.2] - 2026-09-21

### Added

- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.

- The README describes how to set up a fresh checkout.
- `just audit` checks the host and gadget Cargo lockfiles with
  `cargo audit` and every bun project with `bun audit`. `just doctor`
  checks for `cargo-audit`.

### Changed

- `tauri-nspanel` comes from its crates.io release 2.1.0 instead of the
  `v2.1` git branch.
- React and React DOM are updated to 19.3. Gadget frontends render with
  the host's React, so installed gadgets run on 19.3 as well.
- Gadgets run on wasmtime 49, which accepts the wide-arithmetic
  proposal's 128-bit integer instructions in gadget code.
- The gadget SDK and the test fixtures generate their bindings with
  wit-bindgen 0.62. The rebuilt fixtures, compiled with Rust 1.98, import
  WASI 0.2.9.
- The gadget crates' dependencies are updated within their ranges,
  including a newer public suffix list for the Open URL gadget's domain
  detection.
- Frontend dependencies are updated within their ranges, among them
  Vite 8.3, ESLint 10.11, typescript-eslint 8.70 and tailwind-merge 3.7.
- The devcontainer uses the Rust 1.98.1 image to match the toolchain pin,
  git-delta 0.19.2 and zsh-in-docker 1.2.1.
- Development uses Bun 1.4; `@types/bun` is updated to 1.4.2 to match,
  and `just doctor` fails on an older Bun.
- `rust-toolchain.toml` pins Rust 1.98.1 with the `wasm32-wasip2` target,
  `clippy` and `rustfmt`. rustup installs it on the first `cargo` run in
  the repository.
- `just stage-bundled-gadgets` empties `target/bundled-gadgets/` before
  staging, and the app bundle includes every file in that directory.
- `just install` also runs `bun install` in every gadget frontend, which
  `just check-gadgets`, `lint-gadgets` and `test-gadgets` need on a fresh
  checkout.
- `just doctor` checks for `rustup`, `jq` and `curl`, which the toolchain
  pin and the asset pipeline need, and for `uv` (optional). It no longer
  checks for `oxipng`, which nothing uses.

### Security

- Tauri 2.11.6 scopes IPC channel data to the webview that created it
  (GHSA-w28w-mhc8-qvjv). The Tauri plugins move to their matching patch
  releases on both the Rust and the JavaScript side.
- The gadget runtime and the network stack no longer carry known
  vulnerabilities: wasmtime (RUSTSEC-2026-0268, RUSTSEC-2026-0269, fixed
  from 47.0.4, shipped as 49), rustls 0.23.45 (RUSTSEC-2026-0285) and h2
  0.4.19 (RUSTSEC-2026-0258).
- The development tooling no longer pulls vulnerable `@babel/core`,
  `@humanfs/node`, `baseline-browser-mapping` and `browserslist`
  releases.

### Fixed

- `cargo check`, clippy and the host tests no longer fail when no gadget
  has been staged into `target/bundled-gadgets/`. A release build with
  nothing staged prints a warning instead.
- The README documented `just build` as a release build. It builds debug;
  `just build --release` builds release.

## [0.9.1] - 2026-09-21

### Added

- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.

- The menu bar menu has an **Open Launcher** entry at the top.

### Changed

- Toggling **Random mascots** or **Show NSFW mascots** now takes effect
  immediately in both directions. Turning either setting back on
  previously left the current mascot in place until the launcher was
  next dismissed.
- Switching directly from one gadget view to another no longer shows the
  previous view's footer hints until the new view publishes its own.
- `just lint-crates` and `just lint-gadgets` now fail on any clippy
  warning.
- Clipboard history search results are now ordered most recently copied
  first. Typing a search term narrows the list without reordering it;
  previously a filtered list was ordered by relevance and an unfiltered
  one by capture time, so typing reshuffled the results.

### Fixed

- Clipboard history search no longer comes up empty for terms
  containing punctuation. Searching `claude --resume`, `example.com`, a
  path, or a UUID fragment reported no matches, because the search text
  was passed to the full-text index as query syntax rather than as
  words. Since the search runs as you type, a single `-` was enough to
  blank the results.
- A clipboard history search that fails now says so, instead of
  rendering an empty list that is indistinguishable from having no
  matches.

## [0.9.0] - 2026-08-10

First public release. Torchsnap is a keyboard-driven desktop launcher for
macOS, built on Tauri 2 with a Rust host and a React frontend. Its
functionality comes from **gadgets**: sandboxed WebAssembly components that
the host loads at runtime and reaches only through a manifest-declared
permission model. Gadgets ship as single-file `.torchsnap` archives that can
be handed around and installed without a store or an account.

This release is feature-complete for everyday use and stable enough for
daily driving. It is numbered 0.9.0 rather than 1.0.0 because the gadget
distribution story is not finished: archives are unsigned, installing one
requires an app restart, and the app itself is neither code-signed nor
self-updating. See [Known limitations](#known-limitations).

### Added

- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.

#### Launcher

- Summon the launcher with a user-configurable global shortcut, or by
  clicking the menu bar tray icon. The app runs as a macOS accessory with no
  Dock icon.
- The launcher is a non-activating panel: the app you were working in keeps
  focus while you type, and the panel floats above other windows and
  fullscreen apps across every Space.
- The launcher opens on the display under the mouse cursor, centered
  horizontally at roughly a quarter of the screen height.
- Results stream in as each source produces them, so fast gadgets render
  immediately instead of waiting for slow ones. The visible list is a
  deterministic merge ordered by score, then source, then id.
- Fuzzy-matched portions of a result's title and subtitle are highlighted.
- Keyboard navigation with arrow keys, `PageUp`/`PageDown`, `Enter` to run
  the primary action, and `Escape` to clear the query and then dismiss. The
  search field additionally accepts Emacs-style editing keys (`Ctrl+W`,
  `Ctrl+U`, `Ctrl+K`, `Ctrl+A`, `Ctrl+E`).
- Each result carries an ordered list of actions. The first is primary; the
  rest are reachable through their own key bindings, shown in a footer hint
  bar that follows the selection.
- Frecency ranking: entries you pick often and recently rise to the top.
  Tracking can be disabled, inspected, and cleared from Settings.
- Gadgets registering a query prefix take over the result area exclusively
  while that prefix is active, and receive the query with the prefix
  stripped.
- Gadgets can render their own UI in the result area, either as a full view
  replacing the list or as an inline view above it.
- Result entries display HeroIcons by name, embedded images, emoji, files on
  disk, or the real icon of an installed application.
- **Snappy**, an optional mascot beside or above the launcher, with a large
  set of themed variants and weighted random selection influenced by the
  date, holidays, and the lunar phase. Placement, re-rolling on each open,
  and inclusion of non-family-friendly variants are all configurable.

#### Bundled gadgets

- **Calculator** — evaluates expressions behind the `=` prefix, and also
  detects math-looking input without a prefix and shows the result inline.
  Results copy to the clipboard. Calculation history is stored locally, is
  searchable, and is pruned on a configurable retention schedule.
- **Emoji picker** — fuzzy emoji search behind the `:` prefix, matching
  shortcodes first and then labels and tags, presented as a grid. The chosen
  emoji is copied to the clipboard, and frequently used emoji surface first.
- **Bangs** — DuckDuckGo-style `!bang` shortcuts recognized anywhere in the
  query, resolving to the target site's search URL. Ships with a bundled
  snapshot of the bang database and can refresh it from DuckDuckGo on
  demand.
- **Open URL** — recognizes URLs and bare domains, validated against the
  Public Suffix List, and offers to open them in the browser or copy them.
  Bare domains that do not resolve are suppressed so ordinary words are not
  mistaken for hostnames.
- **ZeroTier** — search, join, connect, disconnect, and forget ZeroTier
  networks by name or network id, merging live state from the local
  ZeroTier daemon with locally remembered networks. Requires the ZeroTier
  One daemon to be installed and running.
- **Awake** — start and stop keep-awake sessions, optionally for a duration
  such as `awake 2h` and optionally keeping the display on. Requires
  Amphetamine to be installed in `/Applications`.

#### Built into the app

- **Application launcher** — finds and launches installed applications, with
  their real icons, and can reveal them in Finder with `Cmd+Enter`. The
  application list refreshes in the background.
- **Clipboard history** — captures what you copy across text, image, file,
  HTML, and RTF formats, and lets you search it and paste it back from a
  dedicated view, reachable with `Cmd+Shift+V`. History is retained for a
  configurable number of days.
- **System commands** — Lock Screen, Sleep, Restart, Shut Down, Log Out,
  Empty Trash, Start Screen Saver, Eject Disc, and Toggle Dark/Light Mode.
- **System preferences** — searches macOS settings panes and opens them
  directly.
- **App commands** — Quit Torchsnap, Settings, and Developer Tools.

#### Gadget platform

- Gadgets are WebAssembly components targeting `wasm32-wasip2`, executed by
  wasmtime. A gadget reaches the host only through the capabilities its
  manifest declares; everything is denied by default.
- Capabilities available to gadgets: structured logging, write-only
  clipboard, per-gadget SQLite storage, its own frecency scores, its own
  settings, URL and path opening, outbound HTTP restricted to allow-listed
  origins, read-only filesystem access restricted to allow-listed globs,
  reading files from its own archive, spawning subprocesses whose arguments
  are matched against declared patterns, OS and architecture detection, path
  template resolution, shared website metadata lookup, and application icon
  resolution.
- Permission grants are enforced before any guest code runs: the host
  inspects the compiled component's imports and refuses to instantiate a
  gadget that reaches for something its manifest did not declare.
- Gadgets implement lifecycle hooks, contribute catalog entries and query
  results, execute actions, answer request/response messages from their own
  frontend, and run scheduled tasks on a cron expression.
- Gadgets can ship a frontend bundle providing launcher views, inline views,
  and their own settings page. These bundles import host-provided React
  hooks and styled UI components at runtime rather than bundling their own
  copies, so they stay small and inherit host styling and fixes.
- Compiled components are cached to disk, keyed by a hash of the WebAssembly
  and the engine configuration, so cache invalidation is automatic. Cached
  code is memory-mapped, letting the OS page it out under pressure.
- The Winch baseline compiler is used to keep idle memory footprint low.
- Gadgets are discovered from three roots: those bundled with the app, those
  installed by the user, and — in debug builds only — the working tree, so a
  gadget under development is picked up without packaging.
- Manifest-referenced paths are validated at parse time and again at every
  read, rejecting absolute paths and directory traversal.
- **Rust gadget SDK** (`torchsnap-gadget-sdk`) — centralizes the WIT
  bindings, re-exports the generated types behind a prelude, and reduces
  registering a gadget to a single `define_gadget!` invocation, with no-op
  macros for the messaging and task hooks a gadget does not use.
- **Frontend gadget SDK** (`@torchsnap/gadget-sdk`) — hooks, themed
  components, keybinding helpers, a Vite plugin, and testing utilities for
  gadget frontends.

#### Settings and developer tools

- A separate settings window with a custom title bar, covering: launch at
  login, the global shortcut, appearance and mascot options, frecency
  tracking and statistics, website metadata cache retention and statistics,
  and gadget management.
- Gadget management lists every gadget with its origin, allows enabling and
  disabling each one, installs `.torchsnap` archives by file picker or drag
  and drop, and uninstalls user-installed gadgets along with their stored
  data and settings.
- Gadgets with their own settings page get a dedicated entry in the settings
  sidebar.
- Light, dark, and system themes, applied consistently across all windows
  and following the OS appearance when set to system.
- A developer tools window with a structured log console covering both host
  and gadget activity.

#### Building and packaging

- `just` drives the whole workflow: `just install` prepares the environment,
  `just doctor` checks the required toolchain, `just build` produces a
  release bundle, and `just fullcycle` runs formatting, linting, tests, and
  a frontend build.
- Release builds embed only the gadgets whitelisted in
  `gadgets/bundled.toml`; `just build-gadget <name>` builds and packages any
  single gadget into a `.torchsnap` archive.
- Asset generation for mascots, application and tray icons, timezone data,
  and the bundled bang database is reproducible from source through
  `just assets`.
- The Rust host carries an extensive unit and integration test suite,
  including WebAssembly fixture gadgets exercising the host capability
  surface end to end.

### Known limitations

- **macOS is the only supported platform.** The code compiles for Linux and
  Windows against a fallback layer, but application discovery and settings
  pane discovery return nothing there, opening and revealing paths is
  unimplemented, the launcher steals focus instead of floating without
  activation, and clipboard sensitivity detection is inert. On Linux
  specifically, the global shortcut does not reach the app under Wayland
  without a manual workaround, the tray icon does not respond to left-click
  on GNOME, and auxiliary windows are drawn with duplicate title bars.
- **The application is not code-signed or notarized**, so macOS Gatekeeper
  will warn on first launch.
- **There is no auto-updater.** New versions must be downloaded and
  installed manually.
- **`.torchsnap` archives are unsigned.** There is no cryptographic proof of
  authorship or integrity for a gadget you obtain from someone else;
  installing one is a matter of trusting its source, as with any unsigned
  application. The sandbox limits what an installed gadget can reach, but
  the argument matching on the subprocess capability is a guard against
  mistakes, not a boundary against a hostile gadget author.
- **Installing or uninstalling a gadget requires restarting the app**, and a
  gadget cannot be replaced in place — uninstalling and reinstalling within
  one session is rejected until after a restart. Enabling and disabling
  gadgets works without a restart.
- **Gadget execution is not resource-limited.** A gadget stuck in a loop or
  allocating without bound can occupy a host thread or grow the process.
- **Permissions are not surfaced in the UI.** There is no prompt at install
  time showing what a gadget is asking for, and no way to review the
  permissions of an installed gadget from Settings.
- **A gadget whose startup fails may still be shown as enabled** in the
  settings panel while being inert.
- Gadgets have SQLite storage only; there is no blob or key-value store, and
  a gadget cannot ship a helper binary reachable as a real file on disk.
- Gadget messaging is request/response only; a gadget frontend cannot
  subscribe to a stream of updates from its WebAssembly side.
- Output a gadget writes to stdout or stderr goes to the terminal rather
  than the developer tools log console.
- **There is no first-run experience.** Because the app has no Dock icon and
  lives only in the menu bar, nothing tells you the global shortcut on first
  launch.
- The interface is English-only, key bindings cannot be rebound, and no
  accessibility pass has been done.
- Settings, history, and gadgets cannot be exported or transferred between
  machines, and results cannot be pinned or favorited.

[0.19.0-beta.3]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.19.0-beta.3
[0.19.0-beta.2]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.19.0-beta.2
[0.19.0-beta.1]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.19.0-beta.1
[0.18.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.18.0
[0.18.0-beta.3]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.18.0-beta.3
[0.18.0-beta.2]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.18.0-beta.2
[0.18.0-beta.1]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.18.0-beta.1
[0.17.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.17.0
[0.17.0-beta.5]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.17.0-beta.5
[0.17.0-beta.4]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.17.0-beta.4
[0.17.0-beta.3]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.17.0-beta.3
[0.16.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.16.0
[0.15.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.15.0
[0.14.1]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.14.1
[0.14.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.14.0
[0.13.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.13.0
[0.12.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.12.0
[0.11.1]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.11.1
[0.11.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.11.0
[0.10.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.10.0
[0.9.3]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.9.3
[0.9.2]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.9.2
[0.9.1]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.9.1
[0.9.0]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.9.0
