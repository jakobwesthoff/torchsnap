# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- A gadget's timers and the host's recurring cleanups run on one service that
  spreads them over the wall clock. `Sub::every` now ticks on fixed points,
  `k * interval + offset`, where the offset is a hash of the gadget id and
  the timer key, so timers with the same interval no longer tick together
  and the same timer ticks at the same place after every restart. A Mac that
  slept runs the work at the next slot after it woke instead of counting the
  awake time. `Sub::every(...).soon_after_start()` adds a first tick 1 to 10
  minutes after the timer started, and `Sub::every(...).exactly()` keeps the
  old behaviour, one interval after the start with no offset, for a clock
  that must tick on the second or a short poll in an open view. The WIT
  record `timer` has a new field `placement`, so gadgets are built again for
  0.12. The calculator and the template use the new calls: the calculator's
  history cleanup also runs soon after the start and rebuilds the database
  file after it deleted 500 rows or more, and the template trims its
  `enable_log` to the newest 100 rows every 30 minutes, as an example for
  gadget authors.

- The developer console can group records by thread. A record can be in
  any number of threads, each a kind and an id such as `request:12`. The row
  shows its threads after the fields, each with a link icon, a click on
  one shows only the records of that thread, a chip next to the operation
  chip names the filter, and the key `T` filters by the selected record's first thread and
  then by each next one. The line of a copied record and a line of
  `torchsnap.log` carry `thread=request:12,session:3`. Code that uses the
  `log` crate sets threads with `log::warn!(thread = "install:abc"; "...")`.
  The records of a gadget's request are in the thread `request:<n>`:
  the call that started it, the finished command's `gadget.cap.command`
  record and the update that took its completion. The records of a view are in
  the thread `session:<n>`: its open, each update, its close and the warnings
  about its tree and images, so two sessions of one view are told apart. The
  records after a gadget crash (the failed call, `gadget.crash` and the
  warning about an unsaved switch) share the operation of the call that
  trapped, so the operation chip shows them together. The records of one
  gadget install are in the thread `install:<id>`, and those of one update of
  Torchsnap are in `update:<version>`. A call that takes a timer tick is in
  `timer:<key>`. The records written after a call about what it
  caused (the warning about an event the gadget could not
  take, the dropped effects and the record of a late answer) share the
  operation of that call. The opening of a gadget's database is an operation
  of its own, and the notes about its migrations share it. The warnings the
  lane writes about one view, such as the timer cap and the held footer lines,
  are in the thread `session:<n>`.

- The developer console now also records the steps of an update and of a
  gadget install that went well, at the Info level. An update writes that the
  check found a version, that the archive was downloaded, that the new app
  was put in place and that Torchsnap restarts. An install writes that the
  file was queued, staged, reviewed without objection and installed. A warning
  in the same thread says when staging or the final install failed, with the
  cause.

- Settings, Developer, has a log level "off". It writes nothing to the log
  file and does not create it; a file that exists stays. Switching the level
  takes effect at once. The crash report `crash.log` is written as before.

- For gadget authors: an `actionable` can carry a `query_preview` (one line
  of text, `ListEntry` has the same field). While the user has the entry
  selected, the launcher's search field shows that text in place of the
  query without a new search, and editing it continues from there. The
  calculator's history rows carry their expression and the emoji picker's
  cells their shortcode.

- For gadget authors: `ui::tokens::Radius` has a step `TwoXl` (`"2xl"` on
  the wire), 16 points, above `xl`. A gadget that uses it fails to load on
  a host from before this change, like every other API change before 1.0.

- For gadget authors: `MIN_KEYWORD_BYTES` (also in the prelude) is the
  fewest bytes of a keyword prefix that address a gadget by name, 3. The
  awake and zerotier gadgets used a copy each.

- For gadget authors: `time::now_unix_ms()` and `time::now_unix_seconds()`
  return the current time as an `i64` count since the Unix epoch.

- For gadget authors: a gadget's settings page can show one of its views.
  A `type = "view"` item names the view (`view = "tools"`, with an optional
  `label`), and the page draws the view's tree of primitives at that place,
  with buttons that reach the view as its own messages. The view opens with
  `OpenRequest::surface` set to `Surface::Settings` and runs beside the view
  the launcher shows. Its tree holds no list, grid, scrolling area or
  overlay, and of its effects the page honours `show_message`. The template
  gadget has an example (`ToolsView`), and the SDK's test harness checks a
  view item against the gadget's views. Inputs inside such a view are not part
  of this change.

- For gadget authors: `ui::long_text(ui::LongText::new(key, text))` shows
  a text of many lines in the normal font, or in the monospaced one with
  `family: ui::tokens::Family::Mono`, as the same virtual list of lines
  that `ui::code` uses. `ui::LongText::from_lines` takes a `Vec<String>`
  or a `ui::RowSource` that builds only the lines asked for, so a log or a
  file of any length has no bound on its whole text: the 512 KiB of text
  per tree apply to the excerpt in view. It does not wrap.

- The settings pages of the App Launcher and System Settings gadgets have
  a "Rescan now" button. It looks for new and removed applications or
  settings panes at once and says how many it found, so an app installed
  a minute ago shows up in the search without waiting for the next
  background refresh or a restart.

- For gadget authors: the kit's components follow one convention. A
  component with more than two inputs takes a struct with a `new` of
  what it needs and fields for the rest: `ui::List`, `ui::Grid`,
  `ui::Code::new(key, text)` (with `wrap`), `ui::Column::new(children)`
  (with `gap` and `padding` in points, `ui::Edges<f32>`) and
  `ui::ListWithDetail::new(list, detail)`, which holds a `ui::List`;
  `ui::EmptyState::new(title)` and
  `ui::Dialog::new(key, tone, title, confirm)` start the other two
  structs. An empty state's key comes with its actions
  (`actions: Some((key, actions))`), so one without actions has none. A text input takes anything that converts into a `ui::Line`
  or `ui::Block` (`ui::status_line(text)`, `ui::badge(label, scale)`), an
  optional one an `Option<ui::Line>` (`ui::group`, `ui::progress`).
  `ui::horizontal_divider()` and `ui::vertical_divider()` name the line
  they draw. Code has no label.

- For gadget authors: a `virtual_list` or `virtual_grid` marked `active`
  takes the search field's keys, as a tabgroup marked `active` does, so a
  view with two lists can give the field to the second. The `active`
  field of `ui::List`, `ui::Grid` and `TabgroupProps` marks one. A list
  marked `reading` cannot be marked `active`.

- For maintainers: every change of the gadget API (the WIT and the
  manifest schema) is checked against a copy of the last
  release, `gadgets/released-api/`, which `just test` reads. A break is
  accepted on purpose in `accepted-breaks.toml`, `just api-snapshot` makes
  the live contract the new copy, and `release-build` refuses a copy that
  differs from it. Before 1.0 a new minor is a hard cut: the check asks
  for no entries across it, only within a minor and from 1.0 on.

- For gadget authors: `cargo torchsnap build [<dir>]` builds a gadget for
  `wasm32-wasip2`, copies the component to the path `gadget.wasm` names,
  writes the gadget API of the SDK the gadget resolves into `manifest.toml`,
  refuses a manifest Torchsnap would refuse and packs `<dir>.torchsnap`.
  `cargo torchsnap pack [<dir>]` packs a gadget that is built already after
  the same manifest check. Install the tool with `cargo install --git https://github.com/jakobwesthoff/torchsnap torchsnap-gadget-tool`.
  `just build-gadget` and `just package-gadget` run it, so a repository
  gadget is judged by the same rules.

- The install review and the gadget cards show how long a program a
  gadget may run, how much output it may keep and how much input it may
  be given, when the gadget's rule limits them. A card lists a program's
  folder and variables as the review does. An update that raises one of
  these limits lists the program as new.

- For gadget authors: a view can run tasks. `Cmd::task` and `Cmd::run` in
  a view's `open` and `update` await requests such as `http::fetch`
  while the view keeps answering, and closing the view cancels them. The
  test harness answers them (`session.pending()`, `answer_http`,
  `answer_command`, `answer_metadata`, `elapse`). A native view's tasks
  need `Send` futures and are aborted at their next await.

- A gadget can shrink its database with `db.vacuum()`, which the host
  runs as SQLite's `VACUUM` under the call's time limit. A gadget's own
  `VACUUM` stays refused.
- Gadget views draw a titled group (`ui::group`) as a bordered section
  in the launcher, and a screen reader says the label of an icon that
  has one, also as a row's accessory.
- Gadget views draw code (`ui::code`), which lays out only the lines in
  view unless it wraps, and scroll areas (`ui::scroll_area`), which take
  the free height of what holds them and scroll the rest. Each keeps its
  scroll position from tree to tree as long as its key stays.
- Gadget views draw markdown (the `markdown` primitive). A
  click on one of its links opens it when the gadget's permissions allow
  the link's scheme; a click right after the view changed on its own is
  held back like Enter, and the footer says "Changed, press again". A
  view opens the first 200 links of its tree; later links show as text.
- Gadget views draw pictures (the `image` primitive) the gadget sent or
  ships in its package, whole (`contain`) or filling their box (`cover`).
  The decoded pictures of one gadget take at most 64 MiB, and its decodes
  at most 32 million pixels a second.
- Gadget views show a list beside the detail of its selected row
  (`ui::list_with_detail`), the list at a third, two fifths or half of the
  width. The detail's pane takes the rest of the width and the whole
  height, and shows a placeholder while the detail is on its way or
  nothing is selected. For gadget authors: the pane does not size the
  detail. It stretches the detail across its width and keeps the
  detail root's own `grow` and `min.height`, so a detail that fills the
  pane's height sets `grow` 1 and `min.height` 0 itself, as the clipboard
  history's does.
- An inline view, of a search or of a view, can show code, markdown and
  pictures. A search's inline view shows only pictures of the gadget's
  package; the SDK warns about others, which stay a tinted box, and its
  links show as text. A link in a view's inline view opens like the
  view's other links, and a click beside it runs the inline's action. An
  inline view is at most 140 points tall and cuts off what does not fit.
- Clipboard History opens in the launcher again, from its entry and with
  Cmd+Shift+V: the history, newest first, beside a preview of the
  selected entry with its type and when it was copied. Enter copies an
  entry back, Cmd+Backspace removes it, and typing narrows the history.
  An image shows a preview of at most 2048 pixels on its long side and
  its size in pixels.
  A row shows its text on one line, and an entry of only spaces, tabs or
  line breaks is listed by what it holds, such as "2 line breaks".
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
- For gadget authors: `just test-gadget <name>` runs the tests of one
  gadget. A plain `cargo test` in `gadgets/` builds them for WebAssembly
  and runs none.
- A gadget's settings page lists the prefixes that open one of its views
  under "View prefixes", each with the view it opens, apart from its
  search prefixes.
- For gadget authors: the SDK runs views. A view implements the `View`
  trait (a model, `update` per event, `view` for the tree) and the gadget
  lists it in `define_gadget!(MyGadget, views: [MyView])`. `to_gadget`,
  in a view also `Self::to_gadget(message)`, hands a message to the
  gadget's `update` in the same call, and `.then(reply)` after it hands
  the view `reply` once the gadget's `update` ran, so the tree of that
  call already shows the change. `notify` reaches every open session
  of a view, and `testing::open` drives a view in a test, failing it when
  Torchsnap would refuse the tree or drop an effect, when the
  view is not in the gadget's list, or when the gadget or a view asks to
  open a view that is not.
  A view's own call that reads a file still in iCloud and not downloaded
  gets an error at once instead of holding the launcher; the gadget reads
  such a file in a task of its own, which the view starts through
  `to_gadget`.
- For gadget authors: a view's list is
  `ui::list(ui::List::new(key, label, rows))`, with `size`, `sections`
  and `active` as fields, and its grid
  `ui::grid(ui::Grid::new(key, label, min_cell_width, aspect, cells))`;
  the key keeps the scroll offset. A list goes to the launcher as the
  excerpt of at most 512 items the launcher asks for. `ui::filter_list(items, query)` and,
  for a list with sections, `ui::filter_items(sections, items, query)`
  filter by the query with the launcher's matcher, `ui::rank(query, rows)`
  ranks rows with it for a gadget that filters itself, and
  `ui::empty_state(EmptyState { .. })` is a list's empty state, with
  actions that run on Return. A gadget whose rows run nothing names
  `Never` as its message type. In a test, `TestSession::scroll_to` asks
  for an excerpt.
- The calculator answers math typed without a prefix again: `2+2` shows
  `4` over the expression in a frame of its own above the results, the
  first thing selected. Enter or Cmd+C copies the value and records it in
  the history, `true` and `false` of a comparison stand out in the accent
  colour, and Down moves on to the results and Up back. The frame that
  answers what you typed takes Return at once, so typing `2+2` and Return
  runs it. A key pressed within 400 ms after a refresh changed the frame or
  put it in place of the selected row is ignored with "Changed, press
  again". The setting "Detect math expressions without prefix" turns it
  off.
- Typing `=` opens the calculator in the launcher: the result of what
  follows `=` is the first row of the history, every calculation newest
  first, which narrows as you type, by expression and by result,
  with the matches marked and the best match first. An expression without
  a value says why above the history, and the selection starts on the
  first matching row. Enter or Cmd+C copies a result, Cmd+Return on a
  history row opens it with its details and "Remove from History", and
  Escape goes back. "Open in Calculator" (Cmd+Return) on the answer above
  the results continues there. With the history switched off, the empty
  list says "History is off" and where to turn it on, and a query that
  matches no calculation says "No matches found".
- For gadget authors: a list's rows or a grid's cells can come from a
  source, `ui::RowSource::new(total, |range| rows)`, which builds the rows
  of the range it is asked for. The SDK asks it only for the rows of the
  excerpt it sends and, to find the key a `select` effect or an opening
  view centres on, for the rows before that key. `ui::List`, `ui::Grid`
  and the list of `ListWithDetail` take a source or a
  `Vec` of rows; a `collect()` straight into `ui::List::new` or
  `ui::Grid::new` names its type, `collect::<Vec<_>>()`. The clipboard history, the
  calculator's history and the emoji picker build their rows this way.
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
- A gadget whose name has control or invisible characters, is longer than
  40 characters, or looks like "Torchsnap", a native gadget or a bundled
  gadget (also with look-alike letters from other scripts) is not loaded,
  and Settings names the reason. An install whose name looks like the name
  of a gadget that is already installed is refused in the review.
- Gadgets can ask for the `inline-view` permission, which lets a gadget
  answer a search with a view above the results without being named. The
  install review and the gadget's card list it under "Shows content in
  the launcher".
- The SDK's `testing::query` fails a gadget's test when Torchsnap would
  refuse the answer, naming the rule, and when the answer has a view
  above the results that the manifest does not grant with
  `inline-view = true`. `testing::validate` returns the rows and the view
  above the results as Torchsnap takes them, `testing::dump` writes the
  view above the results as the JSON Torchsnap receives, for snapshot
  tests, and `testing::texts` lists the texts and markdown of a tree.
- The control channel's `snapshot` reports the gadget view above the
  results as `inlineView` with its gadget, key and title, and
  `inlineViewSelected` says whether it holds the selection.
- When Torchsnap refuses a gadget's view above the results, because it
  breaks a rule such as a blank title, the launcher's footer says so under
  the gadget's name for four seconds or until the next key, at most once
  every two seconds per gadget. The rows the gadget sent still show.
- A gadget's WebAssembly memories and tables are limited to 256 MiB
  together, and the host copies at most 48 MiB out of a gadget at once
  (the arguments of one call to the host, or the result of one call to
  the gadget). A gadget that goes past either limit is turned off like one
  that crashed.
- A gadget call that computes for longer than its limit is stopped, and
  the gadget is turned off like one that crashed. A search and turning a
  gadget off get about 2 seconds. Starting the gadget and everything that
  reaches it as an event (an action, a shortcut, a settings change or
  action, a timer tick, a finished request) get about 10 seconds, and
  so does a settings page statistics block. Time a gadget
  spends waiting for Torchsnap (a web request, a command, opening a link or
  file) does not count
  against that limit, but a call that has waited 30 seconds more than its
  limit is stopped too, and a request, a command or the opening of a link or
  file is cut short at that point. Turning a gadget off also cuts short the
  opening of a link or file it is waiting for.
  A command's input, its wait and its output share the command's timeout,
  and the processes a command started end with its call. A gadget's SQL
  statement counts as the gadget's own time and is interrupted when that is
  used up. A statement that still runs a quarter second after that, or
  after the gadget was turned off, is given up: the call ends at once, the
  gadget is turned off, and its database does not open again until that
  statement has ended. A query returns at most 16 MiB of rows, a statement
  has at most 2 000 columns, and a gadget cannot write or read a single value
  over 16 MiB.
  A gadget's database may hold at most 128 MiB of SQLite's memory; a
  statement that needs more fails, and the gadget is turned off. Torchsnap's
  own databases are not counted against it. A gadget's SQL may use only
  the pragmas that keep to these bounds: it may set `user_version`,
  `application_id`, `foreign_keys`, `defer_foreign_keys`, `query_only`
  and `recursive_triggers`, set `journal_mode` to `wal`, run `quick_check` and
  `integrity_check`, and read the schema and the
  settings Torchsnap chose; every other pragma fails with "not
  authorized". Of SQLite's functions, `rtreedepth` and `rtreenode` fail
  with "not authorized" too, as does
  reading `dbstat`; `rtreecheck` works and stops at the time limit, and
  `json_patch`, `jsonb_patch`, `json_pretty` and `unhex` work.
  Called from a column's default, or from a constraint of a database
  written before, such a function fails with "<name>() is not allowed in a
  gadget's SQL". `ALTER TABLE` can add and drop a constraint, set and
  drop NOT NULL, and add a column with a CHECK constraint, a generated NOT
  NULL column or a column of a STRICT table. A statement or migration
  that names one of SQLite's internal functions for `ALTER TABLE`
  (`sqlite_fail`, `sqlite_drop_column` and the like) fails with "a
  gadget's SQL may not name SQLite's internal function <name>", since an
  added CHECK would run it with the gadget's arguments. A gadget whose
  database an earlier version let it write with such a name in its schema
  does not start; its card and console name the function. Triggers may fire each other at
  most 16 levels deep, a trigger that fires itself included. A function takes
  at most 127 arguments, and a statement at most 1 MiB of SQL that
  compiles to at most 16 384 instructions; a statement past that fails
  with "the statement compiles to more than 16 384 instructions or needs
  more memory than SQLite could get". A statement that waits for a lock
  on the gadget's database stops at the call's time limit. SQLite's
  functions are its own, so a LIKE or GLOB of a prefix uses an index; one
  call of `like`, `glob`, `instr`, `replace`, `trim`, `unhex` or
  `json_patch` over long values runs on after the time limit, for minutes
  to days, and a statement of many such calls longer, while the gadget is
  turned off and its database does not open until the statement ends.
  A gadget's database migrations stop after 10 seconds, and the 16 MiB and
  2 000-column limits apply to them too. A statement of a migration may
  compile to at most 32 768 instructions; past that the start fails with
  "the migration statement compiles to more than 32 768 instructions or
  needs more memory than SQLite could get". The migrations a start runs share
  one transaction, so one that fails leaves the database as it was, and a
  migration that begins, commits, ends or rolls back a transaction fails
  with "not authorized". A migration file or a statement that holds a NUL
  byte is refused.
  A gadget's database may grow to 256 MiB, or the size its manifest
  names, and its temporary tables as much more. A write past that fails with "database or disk is full"
  and can end the gadget's open transaction; the gadget stays on. A
  database already larger keeps its data and takes no new pages; the
  gadget's VACUUM can shrink it. Migrations may grow it 16 MiB past the bound, or past its size
  if that is larger, so a full database still takes an update that adds a
  table.
- Settings > General has a "Show in Dock" switch, off by default. On,
  Torchsnap is a regular app with a Dock icon, a Cmd+Tab entry and a menu
  bar (Torchsnap, Launcher, Edit and Window menus, with About, Settings,
  Check for Updates, Hide and Quit). It applies at once, without a
  restart. The Dock icon's menu offers Open Launcher, Settings and, while
  the developer console is on, Developer Tools. While no Torchsnap window
  is visible, a click on the Dock icon shows the launcher. The launcher
  also shows while Torchsnap is hidden (Cmd+H, or another app's Hide
  Others).
- Text fields (the launcher query, the console filter, the text and number
  fields in Settings) tell assistive technology where their text is on
  screen: the bounds of the line and the position, width and word starts
  of each character. The VoiceOver cursor and the macOS magnifier follow
  the caret, and VoiceOver's highlight covers the selected text. A
  password field exposes none of this.
- Error and warning rows of the developer console can carry a stack: a
  chip named `stack` after the row's fields marks it. The row's copy
  button and the `c` key copy the line followed by the stack, and "Copy
  all" stays one line per record. Records can carry other named text the
  same way. In a release build the stack has function names and no source
  positions.
- Every error line and every warning line of Torchsnap's own code in
  `torchsnap.log` ends with the stack of the code that logged it (`stack=`
  with the frames joined by ` | `, at most 40 frames and 8 KiB). The file
  takes at most 960 KiB of error stacks and 320 KiB of warning stacks per
  60 s. The line of a panic carries its stack the same way.
- Settings has a Developer page, last in the sidebar's fixed pages. It sets
  the most verbose level `torchsnap.log` records (error, warn, info,
  debug or trace, warn by default), shows the log file's path with a
  "Show in Finder" button, and holds the Control API and Developer console
  switches. A dependency's records go into the file at warn or the chosen
  level, whichever is stricter. A debug build writes no log file; its page
  says so and the button is off.
- The lines of `torchsnap.log` carry what the developer console shows for
  the record: its fields as ` key=value` (at most 16), its duration as
  ` duration=12.4ms`, then its stack. The value of `query`, `command` and
  `argv` is written as `<hidden>`. A gadget's fields reach the file the same
  way, so a gadget that logs a value the user typed should use the key
  `query`.
- The developer console shows a warning for every capability call that
  fails for a gadget (clipboard, command, filesystem, assets, http,
  opener, path resolver, SQL and website metadata), written as the gadget
  with the cause chain below the message the gadget receives. The
  texts the gadget receives do not change. The records exist only while
  the console is on.
- Settings, General has an About section with an "Acknowledgements" row
  and an "Open" button. It opens `ACKNOWLEDGEMENTS.txt` in the default
  text viewer, one file in `Contents/Resources` that joins the
  third-party notices, the Inter, Geist Mono and Heroicons licences and the licence
  texts of the Rust crates. A debug build outside a bundle opens the
  checkout's `THIRD-PARTY-NOTICES`, and a release binary outside a bundle
  leaves the section out.
- Settings, General shows the Snappy emblem at the build line again. The
  emblem is the link to torchsnap.app: on hover and on keyboard focus the
  owl rises and the address shows beside it. With Reduce motion on, the
  owl stays still.
- The app bundle ships the licence texts of the Rust crates linked into
  the app and compiled into the bundled gadgets as
  `Contents/Resources/licenses/Rust-crates.txt`. `just bundle` collects
  them with cargo-about (`just install-cargo-about`) and fails on a
  licence outside the allow-list in `packaging/licences/about.toml`.
- Gadget manifests take an optional `api = "0.4"` in `[gadget]`, the
  gadget API the component was built for. A gadget built for another API
  fails to start in Settings with "<Gadget> was made for an older version
  of Torchsnap. Install an updated version of the gadget." (or "needs a
  newer version of Torchsnap. Update Torchsnap."), and the install review
  refuses it with the same sentence. The versions go to the log. A
  component without the field that fails to link because it imports an
  older `torchsnap:gadget` version gets the same message. `just
  build-gadget` writes the field, and the bundled gadgets carry it.
- `action` items of a gadget's settings page take an optional `button`,
  the caption of the button (default "Run"). The calculator's and the
  bangs' actions and the Clear actions of the host pages use it.
- The Rust SDK has `StatsReply`, the rows a settings page `stats` item
  shows. A gadget returns it from `Gadget::stats`. The calculator, the
  bangs and the template gadget use it.
- Release builds of the GPUI app write warnings and errors to
  `~/Library/Logs/Torchsnap/torchsnap.log`, also while the developer
  console is off. The file is created at the first record, is rotated at
  5 MiB, and Console.app lists it. Ten files stay: `torchsnap.log`, the
  newest finished file `torchsnap.log.1` as plain text, and
  `torchsnap.log.2.gz` to `torchsnap.log.9.gz`, gzip-compressed. Gadgets'
  warnings and errors go into it as `gadget:<id>` lines, at most 600 lines
  and 320 KiB per minute and class for each gadget.
- Screen readers read the static text of the GPUI build's windows:
  statistics rows (label and value), notes, descriptions and permission lines in settings,
  the welcome pages, the update hint, the paragraphs, lists and code of
  the update notes, the gadget install review, badges, tags and the
  launcher mascot's info overlay. Page titles, welcome page titles,
  section titles and the release titles of the update notes are
  headings, and the shortcut shown on the last welcome page and while one
  is recorded is read as words ("Command Space"). The sidebar's group
  titles, the hint line while a shortcut is recorded, the shortcut and
  launch at login error lines, the empty gadget list, the line beside
  the install file picker, the waiting line of the shortcut recorder, the
  titles of the console's columns, the log file path of the Developer page,
  the build line of General and the launcher's Escape key are read too.
- Screen readers read a disabled control of the GPUI build as disabled:
  button, switch, checkbox, filter pill, segmented control, select,
  slider, text field and the label of a settings row.
- Screen readers on macOS read the chosen segment of a segmented control
  of the GPUI build as on and the other segments as off. The state was
  not read before.
- The GPUI developer console list is one tab stop with a keyboard
  selection. Up, Down, Page Up, Page Down, Home and End move it, `s`
  shows only the selected record's source, `o` only its operation and
  `c` copies its line with a "Copied" confirmation. The selected row is
  marked and shows a copy icon at the end of its first line, which
  copies the line and turns into a check mark for a moment.
  After the list was scrolled so that the selection is out of view, the
  first Up, Down, PgUp or PgDn only scrolls it back and the next press
  moves it. PgUp and PgDn move by the rows in view.
- A strip under the GPUI developer console list shows its keys as key
  caps with a label each: Up and Down, PgUp and PgDn, Home and End,
  W to fit the Source column, Command K to clear and Command F to
  filter. While a record is
  selected it adds `s`, `o` and `c`. The strip and the key bindings come
  from one table, and screen readers read each hint as "Command K,
  Clear". A hint that does not fit the window's width wraps whole onto a
  second line, and the strip keeps its two-line height when the record
  hints come and go.
- In the GPUI developer console, Escape in the record list clears an
  active source or operation filter, the ones the `s` and `o` keys set.
  Escape also brings back sources hidden in the Sources menu. The text
  filter and the level pills stay. While such a filter is active the key
  strip adds a "Show all" hint for Escape.
- The level filter pills of the GPUI developer console carry their
  level's colour: a dot, the border and the fill are red for Error,
  amber for Warn, blue for Info and grey for Debug and Trace, the same
  colours the rows use. The label stays in the normal text colour so it
  reads in both appearances, and an off pill keeps a dimmed dot.
- The time, level, source and host columns of the GPUI developer
  console are as wide as what they hold, measured in the row's font, so
  a time such as `23:59:59.999` stays on one line and a long gadget name
  shows in full. The selected row keeps its height while it shows its Copy
  button.
- A record of the GPUI developer console wraps inside its message
  column: a long message breaks at spaces, and every field (`key=value`)
  is an item of its own that wraps in turn and breaks a long value, such
  as a path, inside the word. The fields are always shown. The operation
  number (`#5`) sits on the record's first line next to the duration.
- A header above the GPUI developer console's list names its columns
  (Time, Level, Source, Message). Dragging the right edge of Source
  changes its width for every record, up to 40 % of the window, and a
  double click on that edge, or `w` while the list has focus, fits it to
  the longest source name again. The width lasts while the window is
  open. Pressing the edge leaves the keyboard focus where it was, so the
  list keys keep working after a drag.
- The closed source filter of the GPUI developer console reads "All
  sources" while every source is shown, the source's name while one is,
  and "N sources" otherwise.
- A colour dot before the source name in the GPUI developer console's
  rows and in its source filter tells the gadgets apart. A gadget's
  colour comes from a hash of its id over 16 colours. Where two loaded
  gadgets hash to the same colour, the later one in sorted order takes the
  next free one, so a gadget keeps its colour across restarts and
  installs in almost all cases and no colour repeats up to 16 gadgets.
  Torchsnap's own records get a grey dot.
- Debug builds of the GPUI app write gadget log records of level info
  and above to stderr as `torchsnap WARN gadget:<id>: <message>`, also
  while the developer console is off. Nothing is collected for the
  console in that case.
- App discovery logs a scan-started and a scan-finished record with the
  app count and duration, and a panic in the background refresh thread
  logs its message as an error, in the GPUI build.
- The GPUI launcher shows a notice under the search row when gadgets
  that are turned on failed to start, with buttons to open the Gadgets
  settings page or dismiss it until another gadget fails.
- Gadgets the loader skips (an archive or folder that cannot be opened,
  or a gadget the host cannot register) are named in the launcher notice
  and on the Gadgets settings page with the reason, as "<name> could not
  be loaded: <reason>", in the GPUI build.
- The control API's `snapshot` lists each result's `icon` and filled
  `actions` in the GPUI build.
- The launcher footer hints are named for screen readers, such as
  "Command C, Copy", and the footer is a status area, in the GPUI build.
- The GPUI launcher's query field names the selected result with its
  position, such as "Safari, 1 of 12", to screen readers while focus
  stays in the field, and a status says "No results" for a query without
  a match.
- The GPUI developer console names each record row, its source and
  operation cells (which filter the list), the counter, the empty note
  and the "new" button for screen readers.
- The GPUI update window names the download figure ("Downloaded 42%")
  for screen readers.
- Text fields of the GPUI build (launcher search, console filter,
  settings fields) give screen readers their text, the caret or
  selection and the placeholder. A password field exposes none of it.
- Control API in the GPUI build: `window.open`, `window.close`,
  `window.snapshot` and `window.screenshot` open, close, read and
  write a PNG of a window by its label (`main`, `settings`, `devtools`,
  `update`, `welcome`) or its lower-case name. `window.open` takes a
  `section` for the settings window. `window.screenshot` works only in a
  build made with the `window-screenshot` feature, so a release answers
  it with an error.
- Control API in the GPUI build: `status` reports `shownCount`, how often
  the launcher was shown since the app started.
- A crash writes `crash.log` into the app data directory: the version,
  the time, the thread, the source location, the panic message and a
  backtrace. It is written whether or not the developer console is on,
  only the last crash is kept, and the file never leaves the Mac. With
  the console on, its next window shows a note with the time of the crash
  and the path of the file.
- The app bundle carries `THIRD-PARTY-NOTICES` in `Contents/Resources`,
  with the notices for the text field, the emoji data and the other
  code and data the app ships.
- The slider takes PageUp and PageDown. Each moves a tenth of the range
  in whole steps, at least one step and at most ten.
- A gadget whose code crashes is turned off: its switch in Settings goes
  off and stays off after a restart, and the launcher shows
  "<gadget> crashed and was turned off" until it is dismissed. Settings
  show "<gadget> crashed and was turned off. Details in the log file."
  under the off switch and on the gadget's page until the gadget is turned
  on again, which starts it with a fresh instance, or Torchsnap restarts.
  The crash is written to the developer console with its backtrace.
- The developer console shows the date on a divider line between two records
  that lie on different days, so a session across midnight no longer
  looks out of order. The line reads "Date changed: 2026-11-18" on a
  tinted band, and a screen reader reads it the same way. The Time column
  still shows the time only.
- Gadgets can wait for a web request, a command, a website lookup or a
  timer without holding up their own searches. A gadget starts a task, and
  its message reaches the gadget when the request ends. A gadget can
  subscribe to timers (at most 16, at least 50 ms apart). When a request
  that a key press started ends within 10 seconds of the press, and
  nothing else happened in the launcher since, the gadget can close the
  launcher or show a line in its footer, headed by the gadget's name.
- A gadget can ask the launcher to search again for its part of the
  results, so a row appears when a lookup ends without another key press.
  A gadget does this at most once per 250 ms. When that changes the
  selected row, an Enter within 400 ms is ignored and the footer says
  "Changed, press again" behind an amber warning sign, in the colour of
  the text around it; failures stay red.
- A gadget can report a problem. Settings show it under the gadget's
  switch until the gadget clears it, is turned off, crashes or starts
  again.
- For gadget authors: `Cmd::clear_problem()` (the `clear-problem` effect)
  removes the problem the gadget reported with `Cmd::report_problem`.
- A gadget's page in Settings lists the search prefixes the gadget answers
  to. A prefix that another gadget owns is listed with that gadget's name:
  a gadget that ships with Torchsnap owns it, else the one that started
  first, and the other gadget keeps its other prefixes.
- For gadget authors: the gadget API is version 0.5.0. A gadget answers
  actions, shortcuts, setting changes, scheduled tasks and settings
  actions in `gadget-events.update`, names its prefixes in
  `gadget-events.describe`, and answers stats in `gadget-events.stats`.
  The test harness answers requests (`answer_http`, `answer_command`,
  `answer_metadata`), lets time pass (`elapse`) and fires timers (`tick`).
- `just lint`, and so `just fullcycle`, runs rustdoc over the root and the
  gadget workspaces, private items included, with warnings denied
  (`just lint-workspace-docs`, `just lint-gadgets-docs`), so a broken doc
  link fails the gate.
- A gadget can list origins under `[permissions.http] local-network`, such
  as `http://nas.lan:8123`; their names may then resolve to addresses on
  the local network (a NAS, a `.local` name, a tailnet name). Each entry
  must also be in `origins`. The install review and the gadget's card
  show each as "on your local network", marked as a warning.
- The install review and the gadget's card mark an HTTP origin that names
  `localhost` or a private IP address as a warning and say where it
  points: "on this Mac" for `localhost` and loopback addresses, "on your
  local network" for other private addresses.

### Changed

- The clipboard history's retention cleanup, the website metadata cache's
  eviction and frecency's age sweep run every 30 minutes on the new recurring
  service, each on its own slot. The clipboard and the website metadata
  cleanups also run once soon after the start. Frecency deleted events older
  than 90 days only once, when Torchsnap started, so an app that ran for weeks
  kept them; now it repeats the sweep. Changing the clipboard's retention
  still deletes the expired entries at once.

- For gadget authors: every list and grid goes to the launcher as an
  excerpt, and a tree states the `total` of each, which is now required on
  `virtual_list` and `virtual_grid` (the kit's `list`, `grid`, `code` and
  `long_text` set it to the rows given). A collection short enough is one
  excerpt from offset 0 that holds all its items, so the whole mode and
  `excerpt::MAX_WHOLE_ITEMS` and `MAX_WHOLE_NODES` are gone. A collection
  the launcher has not asked about starts with the items from the top
  that the 1 000-node budget holds, up to 512, instead of 50
  (`excerpt::DEFAULT_COUNT` is gone). The SDK builds only the rows an
  excerpt sends and the one that did not fit the budget: a `RowSource`
  builder is called for a row at a time at first, then for as many rows
  as the rest of the budget holds, so it has to answer ranges of any
  length. A list with more than 4 096 sections is no longer cut to them
  (`excerpt::merge_sections` is gone); the host refuses the tree and names
  the list's path.
- A gadget marks the one area Ctrl+D and Ctrl+U scroll from the search
  field. `ui::scroll_area` no longer marks itself, so a view may hold
  several scroll areas, and one nobody marks gets no Ctrl+D or Ctrl+U. The
  mark is the `div` prop `scrolled_by_search_field` (before
  `scroll_from_field`), set with the builder method
  `.scrolled_by_search_field()`. The host refuses a second marked `div` in
  one layer, and a view may now mark one in its base layer and one inside
  an overlay; while the overlay shows, its mark counts. No component marks:
  `ui::list_with_detail` leaves a scrolling detail unmarked too, so a gadget
  that relied on the scroll area's own mark or the detail's adds
  `.scrolled_by_search_field()`. A view with no marked `div` scrolls its
  first list marked `reading` from the field, and nothing when it has none.
- A gadget has 10 seconds to save and clean up when it is turned off,
  uninstalled, updated or the app quits, where `stop` had 2 seconds and the
  quit waited 3. A turn-off waits up to 10 seconds for a call that is
  running, and the quit gives every gadget the same 10 seconds side by side,
  so it lasts as long as the slowest gadget and not as long as all of them.
  A call's time limit (60 or 120 seconds) is now wall time from its start.
  A sleep, a wait for the system's opener and a SQL statement count against
  it like any other time, and there are no 30 extra seconds for waiting in
  the host. A call stopped at its limit says "ran longer than its time limit
  of ...", and the second text about time in calls to the host is gone.

- On quit the app closes its windows and stops answering its tray icon
  before it waits for the gadgets, so the app is gone from the screen at
  once. The icon stays until the process ends, with an empty menu.

- The control socket server binds its socket directly at its path and
  sets mode 0600. It no longer binds again when the file is deleted
  while the app runs: the Control API then stays unreachable until the
  app restarts or the control channel setting is switched off and on.
  Connections from other users are still refused by the kernel-reported
  user of the peer.
- For gadget authors: a `div` look has one border colour and a set of
  sides, `ui::tokens::Style { border: Option<Color>, border_sides:
  Option<BorderSides>, .. }`, instead of `border: Edges<Option<Color>>`.
  The colour goes on all four sides unless `border_sides` names some, such
  as `BorderSides::LEFT`. A state that sets only a colour keeps the base
  look's sides. GPUI draws one border colour per element, so the old shape
  could write a colour per side that the host drew in the colour of the
  first side. A tree with a colour per side is now refused when it is read.

- A gadget manifest must declare `api` in `[gadget]`. A manifest without it
  fails to load with a message that names the key and says that
  `cargo torchsnap build` writes it. Torchsnap no longer guesses the API of a
  gadget from the names of its imports or from the text of wasmtime's link
  error. A gadget that declares the right `api` but imports another version
  of an interface fails with wasmtime's own link error, which names the
  import. Gadgets built with `cargo torchsnap build` are not affected.

- The developer console's text filter is about two and a half times
  faster, as it no longer copies every record for every keystroke. It searches
  the message, target, gadget id, field keys and field values one by one,
  so text that ran across two of them (`failed gadget.update`) no longer
  matches. `key=value` still does. Text values are searched as written,
  without the quotes the row puts around values with spaces.

- The developer console holds its records in one ring for every level, up
  to 50,000 records or 64 MiB, and drops the oldest record first. Before,
  warnings and errors had a ring of their own (2,000 records, 4 MiB) and
  the other levels one of 8,000 records and 12 MiB, so an error stayed
  after the records around it were gone. Now a flood of Debug records
  pushes an old warning out of the console as well; the log file still
  holds it.

- A console record and a line of the log file keep every field they are
  given; the cap of 16 fields is gone. A record larger than the byte
  budget of the console's buffer loses its last fields and ends with the
  field `fields_left_out=<count>`. The caps on a key (64 bytes), a text
  value (512 bytes) and a message (4 KiB) stay.

- The text of the mascot's info overlay has the full text colour instead
  of the secondary grey (contrast against the card 15.9:1 in the light
  theme, 15.2:1 in the dark one, from 5.8:1 and 8.5:1). It stays italic.

- The off track of a switch and the track of a progress bar have the colour
  of a slider's unfilled track (contrast against the window 1.9:1 in the
  light theme, 2.8:1 in the dark one, from 1.2:1 and 1.4:1), so a switch
  that is off no longer fades into the window in the light theme. The
  progress bar's fill stands off its track less (1.6:1 in the light theme,
  2.1:1 in the dark one).

- The unfilled part of a slider track is darker (contrast against the
  window 1.9:1 in the light theme, 2.8:1 in the dark one) and the thumb has
  the edge of a text field, so a slider at its minimum no longer reads as a
  lone circle in the light theme.

- The console's filter field looks like the source select beside it: the
  same height, border and focus ring, and it fills the rest of its row up
  to the counter. Text and number fields on a settings page are 24 points
  high, as the selects and small buttons are, so a settings row without a
  description is 4 points lower. A select draws its box at the full width
  it is given, where it was 4 points narrower.
- The developer console's `gadget.update` record lists the events the
  gadget took, for example `action open:42, setting manual_token=abc, tick
  refresh, completed`, and the `gadget.ui.update` record of a view does
  the same. Commands and setting values appear as written.
- The developer console and the log file no longer remove the userinfo,
  query and fragment of URLs, and the log file no longer replaces the
  values of the fields `query`, `command` and `argv` with `<hidden>`.
  Control characters are still escaped and long texts still cut.
- The update window keeps the release notes while the update downloads,
  installs or has failed. The progress or the error message stands at the
  top and the notes below it, as in the offer. A failed check has no offer
  and shows no notes.
- The launcher's footer keeps its hints on one line. Hints that do not fit
  are replaced by "… N more", and hovering or clicking it opens a list of
  the hidden hints, each of which runs its action when clicked. The keys
  work as before, hidden or not. The footer is as high as one line of
  hints, so the launcher's card and window are 24 points shorter.
- Key caps with a symbol (`⌘`, `⌥`, `⌃`, `⇧`, `↵`, `⌫`, `⇥`, the arrows) are set
  in the app's UI font, Inter, so they look the same on every platform.
  Letters, digits and names such as `Esc` stay in Geist Mono.
- The statistics on settings pages (Website Metadata, Frecency and the
  statistics of gadgets such as bangs, Calculator and Clipboard) are set in
  the size of a settings row's secondary line, 12 points, not in the 14 of a
  row's title.
- For gadget authors: `ui::facts` takes the base text size as a third
  parameter, `ui::facts(facts, layout, size)`. In rows label and value take
  `size`; in cells the value takes it and the label is one step smaller. A
  view passes `ui::tokens::TextSize::Base`, which looks as before.
  `ui::STATS_TEXT_SIZE` is the size of the statistics of a settings page,
  and the SDK's `StatsReply` uses it. A gadget that calls `ui::facts` fails
  to build until it passes a size.
- The gadget rows of the Gadgets page, the note of a settings page, the
  button line of the updates section and the path line of the Developer
  page stand in the same frame as a settings row: 16 points from the side
  and 10 above and below. They used 12 or 8 points above and below.
- For gadget authors: `ui::status_line` has no padding of its own, like
  `ui::facts`. A launcher view that wants the line inset pads it itself.

- The cancel button of a dialog (the install review, a gadget's dialog in the
  launcher, the second step of a destructive button) has a border and a fill
  like other buttons. It showed nothing until the pointer was on it.
- In the dark theme the selected row of a list and the open section of the
  settings sidebar are a warm grey (`#433931`) that stands out more from
  the window than the grey they had.
- The mascot data the app reads names its fields `ground_anchor` and
  `box_left`, and `occasions.json` names its conditions `full_moon_night`
  and `new_year`, where they were `groundAnchor`, `boxLeft`,
  `fullMoonNight` and `newYear`. The mascot set is exported again with the
  new names.

- The keys of `settings.json` are snake_case where they were camelCase,
  for example `global_shortcut`, `mascot_mode`, `updates.automatic_checks`
  and `website_metadata.cache_ttl_days`, and the bundled gadgets' keys
  below `gadgets.<id>.`: `retention_days`, `heuristic_enabled`,
  `history_enabled`, `bring_to_front_on_paste` and `manual_token`. A file
  that 0.16 wrote is renamed while it is read, with every value kept.
  After the first save by this version, 0.16 no longer finds these
  settings in the file.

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
  `not_writable` and `no_atomic_swap`.

- The copy button of the developer console's rows draws its icon at 16
  points, where it drew 14, the size of the theme's small icon step.

- A settings section and a file drop zone have corners of 12 points
  (`xl`), where they had 10, a radius that was on no step of the theme.

- For gadget authors: `ui::Icon`, `ui::Slot`, `Event`, `Surface`,
  `Effect`, `SubEntry`, `TaskWork` and `TaskKind` are no longer
  `#[non_exhaustive]`, so a `match` on them needs no `_` arm. A case added
  to one of them in a later API is a hard cut like every other change
  before 1.0.

- For gadget authors: `ui::ButtonKind` has the variants `Quiet`, `Outline`
  and `Filled(Scale)`. `Primary` and `Destructive` are gone, since they
  drew as `Filled(Accent)` and `Filled(Danger)`.

- The developer console draws its error, warning and information levels
  in steps of the theme's red, amber and blue scales instead of fixed
  colours, so they are slightly darker in light and a little different in
  dark. Debug and trace in the dark theme are the theme's text colour at
  the same transparency as before, and in the light theme debug and trace
  are two greys of the theme's neutral scale.

- A list a gadget marks `reading`, such as the lines of `code` and
  `long_text`, scrolls by pixels with the wheel, the trackpad and the
  scrollbar, and Ctrl+D and Ctrl+U move it by half its height. Lists and
  grids without `reading` keep scrolling by whole rows.

- For gadget authors: Torchsnap refuses a search answer or a published
  catalog whole when one of its rows breaks a rule, as it refuses a view's
  tree, and names the row in the console. It no longer cleans, cuts or
  drops anything of a row, and the diagnostics, the repair records and the
  test harness's `allow_repairs`, `repairs`, `Repair` and
  `Validated::diagnostics` are gone. The texts of a row (title, subtitle,
  keywords) are lines, so a text that is no line fails the decode; the
  builders (`ui::item`, `subtitle`, `keywords` and the action labels) clean
  and cut what they are given, and the SDK leaves out highlight offsets
  outside their text and sends the first 512 rows or catalog entries,
  with a warn record for the rest. A row with a key that is blank, over 128
  bytes, holds control characters or repeats another's, a title that shows
  nothing, an action over 4 096 bytes or a blank label refuses the answer.
  `publish-outcome` has no `cut` and `CatalogOutcome` no `cut`.

- For gadget authors: no WIT record ends in `props: list<prop>` any more,
  and the `prop` and `value` types of `tree` and the type-only host
  interface `props` are gone. Before 1.0 a new datum takes a typed field;
  the property lists come back in the release that freezes the API. The
  data that travelled as props has fields of its own: `collection-state`
  has `visible: option<item-range>` (`start` and `count` of the items on
  screen) and `host-state` has `images-missing: list<string>`. `ui.close`
  takes the session id alone, as `close-info` held only `props`. The
  arguments of an `extension` are `extension-arg` with an
  `extension-value`, and in the Rust model crate `Prop` and `Value` are
  `ExtensionArg` and `ExtensionValue`. Gadgets rebuild against the new
  WIT.

- For gadget authors: every limit constant says what it limits as
  `MAX_<WHAT>_<UNIT>`, and a floor as `MIN_<WHAT>_<UNIT>`. In the SDK's
  `limits` module `FILE_READ_BYTES`, `HTTP_BODY_BYTES`, `SQL_RESULT_BYTES`,
  `SQL_COLUMNS`, `TREE_NODES`, `LIST_ITEMS`, `IMAGE_BYTES`,
  `LIVE_IMAGE_BYTES`, `SECTIONS` and `COLLECTION_POINTS` take a `MAX_`
  prefix (`MAX_FILE_READ_BYTES`, and so on), and in `ui` `CARD_MIN_HEIGHT`
  and `CARD_MAX_HEIGHT` are `MIN_CARD_HEIGHT` and `MAX_CARD_HEIGHT`.

- For gadget authors: the error cases of the WIT follow one vocabulary.
  `permission-denied` is `denied` in `fs-error`, `clipboard-error`,
  `opener-error`, `http-error` and `start-error`, and `timeout` is
  `timed-out` in `http-error` and `command-error`. In the SDK that is
  `FsError::Denied`, `ClipboardError::Denied`, `OpenerError::Denied`,
  `HttpError::Denied`, `StartError::Denied`, `HttpError::TimedOut` and
  `CommandError::TimedOut`.

- For gadget authors: `filesystem::FileMetadata::modified_unix_ms` is an
  `i64`, as the WIT's `modified-unix-ms` now is (`s64`), like every other
  point in time.

- For gadget authors: `command::CommandOptions::timeout_ms` is now
  `timeout: Option<Duration>`, as `Request::timeout` of the HTTP import
  is. The `CommandBuilder::timeout` call and the host's `timeout-ms` field
  are unchanged.

- For gadget authors: when a view sends other bytes under an image key
  the host holds, the new bytes replace the old picture and the view
  shows the new one. The host writes one `gadget.ui` warning naming the
  key, once per key and session, which says that the picture was
  replaced and that a new key for each picture is better practice, as a
  key whose picture changes is decoded again.

- Muted text, hints and captions are darker and read at 5.8:1 on the
  light window; they share the grey of the secondary text. The
  placeholder of an empty text field or select keeps the fainter grey.
  Error messages are a darker red (5.1:1 on the light window), while a
  destructive button and an error banner's tint keep the bright red. The
  focus ring is a darker orange that reaches 3:1 on the light window and
  its sidebar. In the light settings sidebar the selected entry stands
  out more than the one under the pointer.
- For gadget authors: the label of a `ui::badge` on the danger scale is on
  danger step 11, the red of the host's error text.
- Text in the accent colour is a darker orange (accent step 11) where it
  reads on the window or on a faint tint of the accent: the badge, the
  active filter pill, the info banner's text and button, the operation
  number in the console, the match in a search title, a link in rendered
  Markdown, the rejected-key hint of the shortcut recorder and the
  pending-change line of the settings. In the light theme it reaches 4.4:1
  on the window surface, not yet the 4.5:1 of WCAG. Fills, borders, the
  switch and the selection keep the bright orange. For gadget authors:
  the label of a `ui::badge` on the accent scale is on accent step 11, and
  the calculator's `true` and `false` answers are drawn on it.
- For gadget authors: a `ui::badge` in a selected row is filled with step
  4 of its scale instead of step 3. In the light theme the selection
  fill is nearly step 3 of the accent, so an accent badge showed only
  its label there.
- In the console, a duration under 1 ms is written in the placeholder
  gray, a step fainter than the 1 to 10 ms band, which had the same gray
  as it.
- For gadget authors: a `text` that wraps shrinks in a row to the room
  the other children leave and wraps there, instead of keeping its whole
  line and running past the row's edge. A short label beside it breaks
  mid-word unless it is in a `div` with `shrink: 0`.
- For gadget authors: the host refuses a list or grid taller than 2^24 (16 777 216)
  points: a list's rows times its row height plus its section headers, a
  grid's cells at `2 × min_cell_width / aspect` points each.
- For gadget authors: the host refuses two scrolling `div`s, tabgroups,
  lists or grids under one key path anywhere in a view's tree, the
  dialog included, whatever their kinds. A tabgroup's
  selection, a scroll offset and a focus handle live under the key path,
  so two such nodes there shared them: a dialog's buttons could open on
  the selection of a view's group with the same key path. Two lone
  actionables may still share a key path, such as a button keyed `open`
  in each of two cards.
- For gadget authors: a gadget's JSON is snake_case throughout, in a
  view's tree as in rows: the slot `open_settings`, the icon kinds
  `hero_icon`, `data_url`, `asset_icon` and `app_icon`, and a row's
  `title_highlights` and `subtitle_highlights`. A gadget built with the
  SDK writes them; hand-written JSON with the old kebab-case names is
  refused. An action or a set of actions with a field it does not know,
  such as a misspelt slot or `destructive`, refuses the tree or the rows
  instead of dropping the action or its confirmation.
- For gadget authors: `Event::Selected` carries the key path of the
  tabgroup, list or grid the selection rests in beside the key, as
  `Event::Selected { stop_key_path, key }`; the field `stop` is now `key`.
  `Cmd::select_in(stop_key_path, key)` selects in a named stop, for a key
  that two stops hold; `Cmd::select(key)` still selects in the first stop
  that holds the key. In the WIT, `selection-changed` carries a
  `selection` record and `select` a `select-target`. The test session's
  `select(key)` names the stop that holds the key, and `select_in` names
  one.
- For gadget authors: the host refuses an `icon` whose emoji is blank,
  holds control, bidi or invisible characters or is more than one
  grapheme cluster, and one whose Heroicons name is not 1 to 64
  characters of `a-z`, `0-9` and `-`. A well-formed name the host does
  not know still draws the fallback glyph. An emoji's box clips it.
- For gadget authors: a `text`'s `highlights` must be strictly ascending,
  or the host refuses the tree; `ui::list_entry` sorts its title and
  subtitle highlights and drops repeats. The launcher draws the
  highlights of a long text in one pass over its characters.
- For gadget authors: a view's tree, an inline view and the rows of a
  search answer or a catalog hold at most 512 KiB of text in all their
  strings together (before: 2 MiB, and only for rows), the most text a
  frame lays out in about 8 ms; the host refuses a tree with more.
- For gadget authors: the SDK builds a view's tree once. A tree over the
  2 000 nodes the host takes goes as it is and the host refuses it; the
  SDK, and the host for its own views, write a warn record with its node
  count. An excerpt whose first wanted row alone is over the 1 000-node
  budget sends no row, and the warn record names the row's node count
  and the budget; a row must stay under it. A list or grid higher than
  the 2^24 points the host scrolls is warned of the same way.
- For gadget authors: the test session's `run_slot` runs nothing for a
  disabled actionable, and `stop_keys` leaves disabled actionables out
  but keeps disabled rows and cells, as the launcher does.
- For gadget authors: the host refuses a `div` with a `pressed` look
  outside every actionable, such as in a row without an actionable at its
  root or in an inline view's content: only an actionable is pressed, so
  the look never showed. A `hover` look stays allowed on any `div`.
- The emoji picker draws its emoji larger, at 36 points in their cells
  instead of 24, and the line under the grid that names the selected
  emoji in larger, 14 point text.
- A gadget view shows pulsing placeholder rows until its first tree
  arrives, and a row its list has not been sent yet shows the selection
  while the selection rests on it. A picture on its way, also a picture
  icon, pulses as a placeholder; one that does not come keeps the
  placeholder, still, with a picture glyph in its middle when the box is
  at least 48 points wide and high. A view's code that does not wrap
  never takes the search field's arrows and Return.
- Gadget lists and grids and the launcher's result list scroll by whole
  rows: a wheel moves a row per line and a trackpad's motion adds up to
  whole rows. Scrolled down, a gadget list or grid rests with its bottom
  row whole and flush with the bottom edge, scrolled up with its top row
  whole at the top, so its last row ends flush with the bottom and no
  room is left below it. A section title counts as a row. A dragged
  scrollbar or a list of another height takes it to the nearest row top.
  Their scrollbar shows only while the pointer is at the list's
  right edge, unless the system is set to show scrollbars always. The
  result list has a scrollbar now.
- Ctrl+D and Ctrl+U move a gadget's code that does not wrap by half the
  lines in view, at least one, and rest as scrolled that way: after
  Ctrl+D the bottom line is whole, after Ctrl+U the top line. They moved
  it by half its height and then to the nearest line top, which could
  leave the bottom line cut.
- Every other scroll area shows its scrollbar the same way, only while
  the pointer is at its edge and not while it scrolls: a gadget view's
  scroll areas and detail pane, the settings pages and their sidebar,
  select menus and the update notes. A system set to show scrollbars
  always still shows them always.
- A focused button of a gadget view has the focus ring round it, outside
  its edge, as the buttons of the settings window have, instead of an
  accent border on the button.
- For gadget authors: periodic work is a timer in `subscriptions`
  (`Sub::every`) instead of `[[tasks]]`, which is refused. Settings
  page `stats` and `action` items name their `id` instead of `message`.
  Shortcut and settings item ids and view names use lowercase
  letters, digits and inner hyphens. `[storage.sql]` grants the database
  by itself, and the `icon-cache` permission is now `app-icons`.
- For gadget authors: the SDK's `ui` module holds what a gadget builds
  with: the shared components, the primitives and the rows. The encoders
  and the wire text are in `model`, which promises nothing and is meant
  for the host and for tests. `Action` and `Actions` can grow: build an
  action with `Action::new` or `Action::labeled`.
- For gadget authors: the gadget API is 0.12, a new API and a hard cut
  from every older one. A gadget built for an older API is refused at
  load and must be rebuilt against the 0.12 SDK. Views, inline views and
  the rows of a settings page `stats` item are trees of layout
  primitives, which a gadget builds with the shared components of the
  SDK's `ui` module, and the launcher draws these trees and its own
  result rows with one renderer.
- For gadget authors: the host checks where a view's tab stops stand by
  the same walk the launcher's keyboard uses, and refuses a tree whose
  keys it could not serve: a list, a grid, an overlay or a tabgroup
  inside a tabgroup, a scrolling `div` as a tabgroup's child, and a
  tabgroup, a scrolling `div`, a list, a grid or an overlay inside an
  actionable or in a row or cell of a list or grid. A link inside an
  actionable or a row opens with a click, and Tab passes it.
- For gadget authors: a row or cell of a list or grid has one action. A
  row the user can select is an `actionable` at the row's root, as a
  `ui::list_entry` is, and the row's further actions go into its slots.
  The host refuses a tree with an actionable anywhere else in a row or
  cell, such as two buttons side by side in a row's `div`.
- For gadget authors: API 0.11 changed the exports. The `search` export is
  now `query`: `describe` reports the prefixes and `answer` takes a
  request record. `gadget-events.update`, `gadget-events.stats` and
  `ui.close` take request records, timers carry properties and name their
  interval `interval-ms`, and the effects `close` and `refresh-search` are
  `close-view` and `rerun-query`. In the Rust SDK `Gadget::query` and `Gadget::stats` take
  request structs (`QueryRequest`, `StatsRequest`), `testing::search` is
  `testing::query`, `Cmd::close` is `Cmd::close_view`,
  `Cmd::refresh_search` is `Cmd::rerun_query`, `SearchResponse` is
  `QueryResponse`, and the async helpers drop `_async`
  (`http::fetch`, `website_metadata::lookup`,
  `command::run(..).output()`).
- For gadget authors: the effects of a call come as one flat list
  (`effects: list<effect>` in `view-update` and `gadget-update`).
  Torchsnap drops an effect that asks for an extension it does not know
  and keeps the other effects of the call, so an action that returns
  `copy` and `dismiss` beside a future `notify` still copies and
  dismisses. One warning per call gives the count of dropped extensions
  and the first kind. The `optional` flag of an extension has no meaning
  any more. `catalog.publish` answers what the host did with the list:
  taken, how many entries it cut, or refused and why. The SDK sends a
  refused list again after the next call that may have changed it and
  tells the gadget through `Gadget::catalog_published`. In the Rust SDK
  `Cmd::into_effects` and `Cmd::into_parts` return a flat `Vec<Effect>`,
  and `Cmd::from_groups`, `Cmd::effect_groups`, `Cmd::retain_commands` and
  `Effect::required_extension` are gone. The test harness drops an
  extension the same way and writes a warning.
- For gadget authors: requests start per capability. `http.start`,
  `command.start` and `website-metadata.start-fetch` start an HTTP
  request, a command and a fetch, and `http.take`, `command.take` and
  `website-metadata.take-fetch` read the outcome. A gadget that imports
  `http` or `command` without `[permissions.http]` origins or a
  `[[permissions.command]]` rule is refused at load, and a start the host
  refuses says why with a `start-error` (`permission-denied`,
  `invalid-argument`, `busy`, `not-in-call`, `other`).
  `requests.start-sleep` takes `duration-ms`, and `http-request` names
  `max-body-bytes`. The records of `http-types` and `command-types` are
  in `http` and `command`. In the Rust SDK `http::fetch` takes a
  `http::Request` built with `Request::get` or `Request::post` and its
  builder methods, `RequestError` is non-exhaustive and holds a
  `StartError` when the host did not start the request (`Lost` when it
  kept no outcome), and neither the crate root nor the prelude exports the
  raw `logging_host`, `settings_host`, `website_metadata_host`,
  `http_types` and `command_types` any more.
- For gadget authors: every error type of the host services ends in
  `other`. `backend-failure` is folded into `other`,
  `assets-error.io-error` is `io`, `opener-error` has `invalid-path` for a
  relative path and `clipboard-error` has `permission-denied` for a rule
  the host does not enforce yet. File reads say when a file is not
  downloaded, too large or not a file. The records of HTTP, commands,
  files, website metadata and frecency carry no property list.
  `file-metadata.size` is `size-bytes`, the log duration is `duration-us`
  and `frecency-item.item-id` is `key`. A command result says when its
  output may be incomplete. `frecency.top-items` reads the result list or
  one view, and the filesystem calls are `read` and `exists`.
- For gadget authors: every capability of the Rust SDK is a module with
  its own types: `assets`, `clipboard`, `command`, `filesystem`,
  `frecency`, `http`, `logging`, `opener`, `path_resolver`, `platform` and
  `website_metadata` name their errors, results and records themselves
  (`FsError`, `HttpResponse`, `CommandResult`, `CacheEntry`,
  `FrecencyItem`, `Os`, `Level`, and so on), the error types, `Os`,
  `Arch`, `Level`, `Value`, `HttpMethod` and `Metadata` and the records of
  responses and results are `#[non_exhaustive]` (`SqlValue`, which has
  SQLite's five storage classes, and `Field` are not), and a test builds a
  record with `new`. No public
  item of the SDK is a generated type; the generated bindings stay in a
  hidden module for the macros. `Fakes::set_frecency`, `set_platform`,
  `set_website`, `finish_*` and `answer_*` take the SDK's types, a started
  HTTP request is an `http::Request` and a started command has
  `command::CommandOptions`. `sql_storage` follows with the typed SQL
  errors.
- For gadget authors: a failed SQL call says why. `sql-handle.execute`,
  `query` and `vacuum` fail with a `sql-error` (`full`, `too-large`,
  `busy`, `constraint`, `invalid-statement`, `other`) instead of text, and
  `connection` returns an error, where it ended the call before, when the
  gadget has no open database. In the Rust SDK `sql_storage` has its own
  `SqlHandle`, `SqlValue` and `SqlError`: `execute`, `query`, `vacuum`,
  `query_all` and `query_one` return `SqlError` instead of `String`, and
  `connection()` still hands out a handle, whose calls fail with the
  error the host gave. `Fakes::fail_next_sql` makes the next statement
  fail with a case a test cannot make SQLite give, such as `busy`,
  `Fakes::fail_connection` makes the connection fail, and the fake and
  the host classify a failure with the same function. SQLite's limits on
  the shape of a statement (columns, function arguments, depth) are an
  `invalid-statement`, and a text of an error is cut to 4 KiB. A key of a
  result row that starts with `view:` is no longer recorded for frecency,
  since that prefix belongs to the items of views.
- The install review and the gadget cards in Settings no longer list
  reading a gadget's own settings or usage history.
- Uninstalling a gadget also deletes the usage history Torchsnap kept
  for it, so a gadget installed later under the same id starts without
  it.

- Facts can be drawn as small labels over their values, side by side,
  wrapping into more rows when they do not fit the width
  (`FactsLayout::Cells`), as the footer of a detail pane.

- The result of a gadget's request that a key press started may show its
  line in the launcher's footer, or dismiss the launcher, up to 30 minutes
  after the key press instead of 10 seconds, as long as the launcher is
  still shown and nothing was typed or pressed since.
- A gadget's command may run for up to 30 minutes instead of 60 seconds.
- A gadget's HTTP request may ask for a timeout of up to 5 minutes
  instead of 30 seconds; without one it still gets 10 seconds.
- A gadget's database migrations may run for 5 minutes instead of 10
  seconds, and the gadget's console says when they run for more than 2
  seconds and how they ended. Turning the gadget off still stops them.
- A gadget call that runs long no longer turns the gadget off at 2
  seconds (a search or a view call) or 10 seconds (the others): the
  gadget's card in Settings shows a note while the call runs and its
  console gets a warning, the call goes on, and the gadget is turned off
  only at 60 or 120 seconds. Turning a gadget off still
  gives its `stop` and the views it closes 2 seconds each. An action's
  caller still gives up after about 12 seconds.
- The launcher skips a gadget's search while one of its calls has run for
  more than 500 ms, a search of its own included, and while the gadget
  starts, instead of waiting behind it, and searches it again for the
  query on screen once that call or the start ended; a turn-off or quit
  cuts a search that has run for more than 2 seconds at once, as it did a
  background call.
- For gadget authors: `testing::start` and `Fakes::load_manifest` read
  the manifest with Torchsnap's own rules, so a gadget's test fails where
  Torchsnap would refuse the gadget: a bad cron schedule or task id, a
  settings page it refuses, a `wasm`, icon or migration path outside the
  gadget, a bad `api`, `version` or id, an unknown permission
  key. The error reads "the host refuses <dir>/manifest.toml: " with the
  line the Gadgets page shows and the rest of the error below it. A
  gadget built for another gadget API fails to start
  with Torchsnap's version message. The fakes hold an HTTP origin in the
  form Torchsnap compares, so `HTTPS://Example.com/` grants
  `https://example.com`.
- A gadget manifest with a key that `[permissions]`, one of its tables or
  a `[[permissions.command]]` rule does not know is refused, naming the
  key. Such a key used to read as no permission.
- A gadget's `version` must be a semantic version such as `1.2.0`. An
  installed gadget with another version no longer loads and the Gadgets
  page says why in a banner. The banner has an Uninstall button: the
  archive stays as a backup until the restart, so Undo brings it back,
  and the gadget's data goes at the next start as for any uninstall.
  Installing a new version over it keeps its data and the old archive as
  the backup, so Undo restores that archive. The install review's
  "Replaces version X with Y" for versions it could not order is gone.
- A key at the top of a gadget manifest or in its `[gadget]` table that
  Torchsnap does not read puts a warning in the gadget's console, and the
  SDK's tests print the same line. The gadget loads.
- A refused gadget id names the id to use: `app.calc` reads "use
  `app-calc`", `plügin` "use `plugin`". A reverse-domain id is written
  with hyphens, such as `app-torchsnap-calculator`.
- A gadget view's long list scrolls through all of its items, also those
  the gadget has not sent yet: the launcher asks the gadget for the part
  around what shows, and the selected item stays selected when that part
  moves away from it.
- A gadget view's grid, such as the emoji picker's, shows its cells in
  rows of as many columns as fit. Up and Down keep the column, and Left
  and Right move from cell to cell while the grid has more than one
  column; with one column they move the cursor in the search field. A
  screen reader says a cell's title with its row and column.
- Tab and Shift+Tab move between the launcher's search field and the
  buttons of a notice, and back to the field. While
  such a button has focus, Return presses it and the arrows leave the
  selection alone; Escape takes focus back to the search field first, and
  the Escape hints say "Back to search" until it has.
- Tab also reaches a gadget view's links, in the order the view shows
  them, and its detail pane. Return opens the focused link, and the footer
  says where it goes: "Opens example.com". A focused link that the view
  takes away hands focus back to the search field. While a confirmation
  waits, Tab walks only its two buttons, and nothing below it takes a
  click.
- While a gadget view's detail pane, or the pane of its own content
  beside a list, holds more than it shows, Ctrl+D and Ctrl+U scroll it
  half a pane down and up from the search field, and the footer shows
  "⌃D ⌃U Scroll". A view without such a pane scrolls its code that does
  not wrap this way. Otherwise Ctrl+U deletes to the start of the field as
  before. That pane, a view's code and its scroll areas are stops of Tab;
  focused, Up and Down scroll them by a line and Page Up and Page Down by
  a page.
- A gadget view that is taller than the launcher shows a scrollbar beside
  it, which can be dragged or clicked. One step of the mouse wheel scrolls
  the view by one row of its list, or one row of cells of its grid.
- For gadget authors: the gadget API is 0.10. A view names itself for
  people with `View::TITLE` (`view-info.title`), and a gadget's Settings
  page says "Opens the Calculator view" by it instead of the view's
  internal name. A gadget's SQL handle gains `vacuum`. Gadgets built for
  API 0.9 must be rebuilt.
- For gadget authors: the gadget API is 0.9. The world gains the `ui`
  export, through which a gadget will describe and run its views, and the
  `ui-host` import; `define_gadget!` answers `ui` for a gadget without
  views, so a gadget's source needs no change. A `search-response` asks
  for another call through its `wake-gadget` field, which the SDK sets.
  Gadgets built for API 0.8 must be rebuilt.
- For gadget authors: the gadget API is 0.8, and a gadget's search
  prefixes come from its code (`Gadget::PREFIXES`, reported by
  `gadget-events.describe`). A manifest with `[gadget] prefixes` is
  refused. The prefixes of the bundled gadgets are listed in
  `gadgets/bundled.toml`, so they are reserved before those gadgets run
  and while they are off. A gadget that claims a prefix under a bundled
  one runs its start and is then refused, a gadget that describes a
  prefix but exports no `search` fails to enable, and a component without
  `gadget-events` claims no prefix. Gadgets built for API 0.7 must be
  rebuilt.
- Torchsnap matches a gadget's always-on entries without asking the gadget
  on each keystroke: the gadget sends them when they change. A gadget that
  is slow or busy no longer delays them.
- For gadget authors: the gadget API is 0.7. A gadget publishes its
  always-on entries through the new `catalog.publish` import, and
  `search.entries` and `catalog-entry` are gone. In the SDK,
  `Gadget::catalog` returns `ui::Item`s and the SDK publishes the list
  after `start` and after every call that changed it; the score and
  highlights of an entry are ignored and at most 512 entries are kept.
  `testing::catalog` fails a test whose catalog changed without being
  published or would be refused or repaired, and `testing::published`
  counts the publishes. `CatalogEntry` and `Search::entries` are gone. Gadgets built
  for API 0.6 must be rebuilt.
- A gadget's database is opened, and its migrations run, when the gadget
  is turned on, no longer while Torchsnap starts. A gadget that is off
  opens no database and no longer holds up the start, and a migration
  that runs into its 10-second limit fails the gadget's start, with the
  reason under its switch in Settings, instead of failing to load it. The
  database is closed while the gadget is off. Turning the gadget off or
  quitting while its migrations run stops them; a start turned off before
  its database opened opens none.
- The gadget API is 0.6. A gadget answers a search with a record of two
  trees, one for the rows and one for an inline view, instead of a list of
  rows. Rows that a gadget does not send are not an empty list any more:
  a gadget with no rows tree takes no part in the list and keeps the rows it
  sent before when a refresh answers with none. A row key over 128 bytes
  drops the row. Gadgets built for API 0.5 must be rebuilt.
- Gadgets are built against gadget API 0.4, which splits the WIT into
  the packages `torchsnap:host` (the services a gadget calls) and
  `torchsnap:gadget` (what it exports). A gadget needs only the
  `lifecycle` export; `setting-events`, `shortcuts`, `search`,
  `messaging` and `tasks` are optional. A gadget whose manifest declares
  tasks, shortcuts, prefixes or settings page `stats` or `action` items
  without the matching export fails to enable, and Settings show the
  missing export. Gadgets built for API 0.3 must
  be rebuilt, and Torchsnap tells the user so. `execute` and shortcut
  presses answer with effects instead of a post action.
- A gadget prefix must be 1 to 8 characters long with a first or last
  character that is neither a letter nor a digit (`=`, `:`, `gh `). A
  gadget that is not bundled may not take a prefix that starts with a
  bundled gadget's prefix. A gadget that breaks a rule fails to enable and
  Settings show the reason.
- A gadget import that Torchsnap does not know is refused when the gadget
  loads, whatever package it names.
- A gadget keeps its state in one value. It implements the SDK's `Gadget`
  trait on the type that holds the state: `start` builds the value and the
  SDK hands it to every later call, `stop` takes it back, `update`
  receives an action on a result, a setting change, a shortcut press or a
  scheduled task as a `GadgetEvent`, and `search` answers from it. The
  trait has a `stats` method, which answers the settings page's
  `stats` items, and a settings page `action` item reaches `update` as
  `GadgetEvent::SettingsAction`. `define_gadget!` wires the type, so no
  `thread_local!` is needed and nothing needs a stub for what the gadget
  does not use. A failed action returns `Cmd::show_message`: the launcher
  shows it as the action's error, and the settings page as the item's.
  The old `Lifecycle`, `Search` and `Messaging` traits still work behind
  `define_legacy_gadget!` for now, and every gadget in the
  repository uses `Gadget`.
- The SDK has a `testing` feature that answers every host service from a
  fake on the host target. `testing::start` starts a gadget on fresh fakes
  with the manifest's settings, shortcut defaults, permissions and SQL
  migrations, and `testing::query` and `update` drive it. `testing::stats`
  calls `Gadget::stats` directly. A test fails when the gadget asks for an
  effect the host would drop at that point, when an action returns a
  message next to another effect, or when a message of the gadget does not
  survive its JSON. The fakes keep to the manifest's permissions: a call
  outside the opener's schemes, the http origins or the readable paths, or
  to a service the manifest does not grant, fails as it does on the host.
  The http fake records each request whole. The fakes keep their state per
  test thread.
- An HTTP response to a gadget is capped at 16 MiB. A request's
  `max-body-bytes` can lower the cap, never raise it, and a longer body
  ends in an `http-error`.
- A gadget's `filesystem` read returns a regular file of at most 16 MiB.
  A directory, a FIFO, a device or a longer file is refused with an I/O
  error, and a FIFO no longer blocks the gadget's thread.
- Installing a gadget refuses an archive that holds a file declaring more
  than 32 MiB uncompressed (64 MiB for the gadget's component), naming the
  file. Before, the file was refused only when the gadget read it.
- The selected entry of a sidebar (the settings window's page list) has an
  orange tinted rounded background in the light theme and a brown one in the
  dark theme, and its label is medium weight. The entry under the pointer
  gets a faint grey one. Both fills used to be nearly invisible.
- The keyboard focus ring stands 2 px outside the control with the control's
  corners grown by that distance, so the surface shows between control and
  ring. It is #9c3900 in the light theme (7.0:1 on white) and #ffb86a in
  the dark theme. The ring round a text field follows the field's frame.
  The developer console's filter has room round its text for the ring. The
  console's record list fills its panel, so its ring runs along the list's
  own edge, inside the panel.
  In a gadget row that waits for a restart only the texts are dimmed, so
  the focus ring of the permissions disclosure and of Retry keeps its full
  strength.
- Muted text and placeholders in the light theme are #6e7787 (4.51:1 on
  white), the dark theme's placeholder is #818490 (4.57:1) and the light
  theme's error red is #e7000b (4.77:1 under white text). The dark
  theme's muted text is white at 45 % (4.45:1 on the window surface). The
  white label of the orange primary button and the dark theme's error
  colour keep their contrast; the tests in `theme/colors.rs` list the
  pairs below 4.5:1.
- Decoding a website's favicon waits at most ten seconds. A favicon that
  takes longer is left out of a gadget's website lookup, which no longer
  waits for it. One that hung the decoder is never decoded again until
  Torchsnap restarts, and its site has no favicon. One that only waited
  for a busy decoder is fetched again by a later lookup.
- A favicon wider or taller than 1024 pixels is stored as downloaded and
  not converted, and the launcher shows the fallback icon for it. An SVG
  favicon is stored while the decoder is busy.
- A result icon that the launcher could not load because the decoder was
  busy shows the fallback icon and is requested again, instead of staying
  failed.
- A gadget's `open_path` and `reveal_path` refuse a path that is not
  absolute with the error `backend-failure("relative path")` and open
  nothing. A relative path used to resolve against the working directory of
  Torchsnap, and a string shaped like a URL (`https://...`, `file://...`,
  `zoommtg:...`) was opened as a URL past the gadget's `schemes` list.
- Control API in the GPUI build: `windows` lists all five window kinds
  (`devtools`, `main`, `settings`, `update`, `welcome`) at all times,
  each with `open`, `focused` and `title`. `open` replaces the `visible`
  field of 0.16.0, which is gone; `status.visible` still says whether
  the launcher shows. `title` is the title the app gives the window,
  also while it is closed.
- A refused command call tells a gadget which argument (by number) or that
  its working directory is refused, without quoting the value, and the
  record of a command that ran no longer names the command. The values reach
  neither the developer console message nor `torchsnap.log`. The same holds
  for a refused file path of a gadget (the text says "must be absolute" or
  "outside the paths the gadget may use", without the path), an unparsable
  URL of the opener, an install input that is no `.torchsnap` file and a
  URL that is not a file when macOS opens one with the app (the scheme only).
- The Control API and Developer console switches are on the Developer page
  of Settings, no longer in the Advanced section of General, which is gone.
- Key caps, code in the update notes and the Developer Tools console are
  set in Geist Mono, which the app embeds, instead of the system font
  Menlo. The licence text ships as `licenses/GeistMono-OFL.txt`.
- The Developer Tools console shows the fields of a record dimmer than its
  message: keys in the muted text tone, values one step above.
- `settings.json` is readable by its owner only.
- The launcher fades in over about 80 ms and out over about 100 ms
  instead of appearing and vanishing at once. Typing works from the
  first moment, and nothing fades when macOS Reduce motion is on. The
  app follows that setting while it runs: switching it on or off
  applies to open windows and to a launcher opened from the tray or the
  control channel, without a restart. A launcher shown again while it
  fades out is replaced by a new window, which draws its mascot anew.
- Errors keep their causes. The log lines, the copied details of failed
  installs and updates, and the load failure of a gadget name each step
  with the underlying reason, and errors the app used to drop (a login
  item that cannot be read, an unreadable crash report, an icon that does
  not decode, a failed cleanup of a leftover file) leave a warning or
  debug record. The sentences the windows show are unchanged.
- The launcher chooses its mascot when it opens, not after the previous
  dismiss, so a seasonal or full-moon costume matches the time of opening.
  Opening takes a few milliseconds more for decoding the image.
- The GPUI app bundle ships the mascots as one file, `mascots.pack`,
  instead of 1878 WebP files and three data files. The pack is a zip with
  uncompressed entries, built from `assets/mascot/` by
  `just stage-mascot-pack` and read through a memory map, so only the
  images on screen are loaded. `tools/verify-bundle` checks that the pack
  matches `mascots.json`. Debug builds outside a bundle read
  `assets/mascot/` directly.
- The GPUI build does not port the dev builds' mascot debug panel. Each
  mascot draw writes one debug record to the developer console instead,
  with the time, the chosen pool and its share, the character, the
  variant, the conditions that held and the recent list.
- On a small work area the GPUI launcher keeps the card 16 points above
  the bottom of the work area. It shows fewer than 8 result rows when
  they do not fit, scrolls the rest, and PageUp/PageDown move by the
  visible rows.
- A choice with a few options (a segmented control) in the GPUI build is
  one Tab stop on the shown option, and the arrow keys, Home and End
  move to another option and choose it.
- The settings sidebar in the GPUI build is one Tab stop on the shown page,
  so Tab reaches the page in one press however many gadgets are listed.
  The Up and Down arrow keys, Home and End move focus between the
  entries, and Enter or Space opens the focused one.
- An action with a confirmation question in the GPUI build moves focus to
  the confirm button when the question appears and back to the first
  button when it ends, so Enter or Space answers it without a Tab.
  Escape takes the question back. Assistive technology reads the two
  buttons as a group named by the question.
- The Undo and Uninstall buttons of a gadget row in the GPUI build show
  their tooltip while they have keyboard focus, Escape hides it, and
  assistive technology reads its text as the button's description. The
  source badge of a row (Bundled, User, ...) is a labelled item whose
  description is its tooltip text.
- In the GPUI build the settings page and the update window's release
  notes are named scroll areas, and the options of an open select list
  know their place ("2 of 4") for assistive technology.
- Links in the release notes of the GPUI update window are keyboard
  reachable: each is a Tab stop in reading order, Enter or Space opens it,
  the focused link is tinted and the notes scroll to it. Assistive
  technology reads each link by its text, and each version's notes as a
  document named by the version.
- The VoiceOver cursor sits on the text of a link in the release notes.
  A link that wraps over two lines gets its first line. A link that takes
  focus and is not fully in view scrolls its line to the top of the notes,
  also when VoiceOver moves the focus, and a link already in view no longer
  moves the notes.
- While the gadget install review is open in the GPUI settings window,
  assistive technology reads the review as a modal dialog and cannot
  reach the sidebar and page behind it.

- Gadget API 0.3.0 (WIT package and Rust SDK): the
  `logging` interface writes flat records with typed fields and takes no
  spans. The Rust SDK offers `trace!`, `debug!`, `info!`, `warn!` and
  `error!` with `key = value; "format {}"` syntax, and `logging::op` for
  something that takes time. `log_info!` and its siblings, `span_start`
  and `span_end` are removed. Gadgets built against 0.2.0 no longer load
  and have to be rebuilt.
- Gadget API 0.3.0, shortcut presses: a pressed `[shortcuts]` entry
  calls the new export `lifecycle.shortcut-pressed(id)` instead of
  sending the message `shortcut_pressed`, and the returned `post-action`
  is carried out (`open-settings` opens the gadget's settings). The
  names starting with `shortcut_` are no longer reserved. `post-action`
  moved to the `types` interface. The Rust SDK's new `Lifecycle` trait
  replaces `LifecycleGuest` in gadgets and gives `shortcut_pressed` a
  default, so a gadget without shortcuts adds nothing.
- Gadget API 0.3.0, logging: `logging.enabled` takes the level of the
  record. A release build answers yes only for warn and error, so
  gadgets format no `trace!`, `debug!` or `info!` record there. The SDK
  macros keep their signatures.
- The developer console collects records only while it is turned on,
  and then from the start of the process. Host records about a gadget
  carry the gadget's id, and records written while one call into a
  gadget ran share an operation id.
- The calculator uses evalexpr 11.3.1, the last MIT-licensed release,
  because evalexpr 12.0.0 and later are AGPL-3.0-only. Binary (`0b101`)
  and octal (`0o17`) literals, which evalexpr 13 added, are not
  supported. Hexadecimal literals (`0xff`) work as before.
- Torchsnap needs macOS 11.0 or newer. The bundle's `LSMinimumSystemVersion`
  says so, where the Tauri build said 10.13. The update feed carries the
  minimum of the newest release as `min_macos`, and a Mac below it gets
  no download. The update window says which macOS the update needs.
- The GPUI windows follow the system's light or dark appearance and switch
  when it changes. The Theme choice of Settings, Appearance is gone.
- Settings, Appearance in the GPUI build has one choice, Show Snappy,
  with Off, Full and Sidekick, in place of the switches "Show Snappy
  mascot" and "Snappy is only a Sidekick". The stored `mascotMode` keeps
  its values: `off`, `center` for Full and `sidekick`.
- Torchsnap fetches and installs updates with its own client instead of
  the Tauri updater. It reads the same feed at
  `https://torchsnap.app/updates/latest.json`, checks the signature of
  the archive and the version it names, and then replaces the app.
- The shortcut recorder shows punctuation keys as their character (`,`
  instead of `Comma`), as the launcher's key hints do. A screen reader
  says `Escape`, `Page Up`, `Page Down` and `Comma` for those keys.
- `just doctor` lists ripgrep and git as required tools, which `just lint`
  needs. A test in `tools/tests/` fails when a tool that `just fullcycle`
  calls is missing from the doctor list.
- Quitting no longer calls `disable()` of a gadget that is not running, and
  does not wait for gadgets that have nothing to disable. A gadget whose
  `enable()` is still running is waited for before its `disable()` runs.
- A gadget that is turned off or quit while a call blocks, in a loop, a
  wait for the system or an SQL statement, is cut. Turning a gadget off
  waits for its running call for at most 3 seconds, then stops it and waits
  1 second more. A call that has run for more than 2 seconds is not waited
  for. While a gadget's call has run for more than 2 seconds, searches skip
  that gadget.
- The text of a settings action that fails shows as a red error under the
  item and stays until the next run.
- For gadget authors: a gadget's website lookup of a domain that is not
  cached answers `pending` and starts no fetch; `lookup` fetches.
- Open-url shows a row for a bare domain whose site the host does not know
  yet once the lookup has answered, without another key press. A URL typed
  with a scheme shows its row at once with the domain as title, and the
  page title follows.
- Bangs answers from the bundled list at the first start and replaces it
  with the DuckDuckGo list when the download succeeds. A failed download
  at the first start is a warn record named `refresh` in the log file and
  the developer console. A failed "Refresh bang database" shows under the
  bangs switch in Settings until a later refresh succeeds, and is a warn
  record as well.
- Awake and ZeroTier no longer wait for the host inside a search; they
  answer from their last status or network list and refresh it in the
  background.
- A failing Awake start or stop and a failing ZeroTier join, leave or
  forget no longer show the error text on the action: the launcher closes
  first and the failure goes to the developer console and the log file.
  Without an auth client, ZeroTier still shows "ZeroTier auth not
  configured".
- Gadgets run on wasmtime 51 and may still use the wide-arithmetic
  proposal's 128-bit integer instructions. Installed gadgets are compiled
  again once on the first start.
- `cargo test` builds the test executables of the workspace crates, except
  `torchsnap-app`'s, with `split-debuginfo = "off"`, so the rustc wrapper
  kache runs no `dsymutil` on them. Their backtraces show no file and line
  for the tested crate's own code.
  `CARGO_PROFILE_TEST_SPLIT_DEBUGINFO=unpacked` brings split debug info
  back for a build.
- `just test`, and so `just fullcycle`, builds every gadget and stages the
  bundled ones before the root workspace's tests, and those tests fail
  instead of skipping when a gadget has no build
  (`TORCHSNAP_REQUIRE_GADGET_BUILDS=1`). A gadget build from before a WIT
  change no longer fails the gate after a rebase. `just coverage` does the
  same.
- A gadget request with `origins = ["*"]` and a URL Torchsnap cannot
  parse fails at start with `invalid-url`, and one with a scheme other
  than `http` or `https` fails at start with `permission-denied`.
- Gadget HTTP requests ignore the proxy environment variables
  (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, their lowercase forms, and
  `NO_PROXY`).
- The emoji picker shows emoji as a grid behind `:` instead of result
  rows. The selected emoji's shortcode and name show on a line below the
  grid, with the letters the query matched marked, and Enter, a click or
  Cmd+C copy it. With nothing typed, the grid starts
  with the emoji used most once two are recorded; an emoji used often
  also ranks higher for a typed query.

- An update installs only by one atomic swap of the app. When your account
  may not change the folder the app is in, or the disk cannot replace an
  app in one step, the update window now offers the download of the new
  version. Torchsnap no longer asks for an administrator password to
  install an update, and no longer moves the old app aside in two steps on
  a disk without the swap.

### Removed

- For gadget authors: the `[schedules.<id>]` table of the manifest, the
  `scheduled` event of `gadget-events` (`GadgetEvent::Scheduled` in the SDK)
  and the console thread `task:<name>`. A manifest that still has the table
  is refused, and the message points to `Sub::every`. Periodic work is a
  timer in `Gadget::subscriptions`, for example
  `Sub::every("retention-cleanup", Duration::from_secs(30 * 60), Msg::CleanUp)`,
  handled in `update`. A timer fires while the gadget is on, with no view
  open and the launcher hidden. A time of day is an interval the gadget
  computes to the next occurrence. The calculator and the template use
  timers now.
- The Undo button on the Gadgets page. An install, update or uninstall
  still takes effect after a restart, and a change that waits can no
  longer be taken back. Installing the old archive again reverts an update
  or an uninstall. A gadget with a waiting change shows Uninstall like any
  other, and one removed on restart shows no button. Replacing or
  uninstalling a gadget no longer leaves a `.<id>.torchsnap.prev` file in
  the gadgets folder.
- For gadget authors: the `nodes` case of the WIT's property `value`,
  which nothing used.
- For gadget authors: the `sql-storage`, `settings` and `frecency`
  permission keys. Every gadget may read its own settings and usage
  history.
- For gadget authors: the `root` field of a tree, whose first node is the
  root; `gadget-events.describe` and `gadget-info`, since the prefixes come
  from `query.describe`; and the SDK's `command::run_async` with raw
  options, which the command builder replaces.
- For gadget authors: `command-error.permission-denied` and
  `http-error.invalid-url`; both were only given when a start was refused,
  which `start-error` now reports.
- For gadget authors: `command-result.timed-out`, which was never set; a
  command that runs too long ends with `command-error.timeout`.
  `website-metadata-error.permission-denied` goes too, since a gadget
  without the grant is refused at load.

- For gadget authors: the gadget interfaces `types`, `setting-events`,
  `shortcuts`, `messaging` and `tasks` and the `execute` function of
  `search` are gone from the gadget API. Actions, settings actions,
  setting changes, shortcuts and scheduled tasks reach a gadget through
  `gadget-events.update`, and an icon is the SDK's `Icon`. The SDK's
  `Lifecycle`, `Search` and `Messaging` traits, the guest traits of the
  removed interfaces, `EntryIcon`, `ScoredEntry`, `PostAction`, the
  `Gadget::handle_message` hook, `testing::message` and the macros
  `define_legacy_gadget!`, `impl_noop_messaging!` and `impl_noop_tasks!`
  are gone too.
- The WIT types `post-action`, `custom-ui` and `inline-ui` are gone from
  the gadget API.
- The developer console has no tree view and no span rows any more. It
  lists one flat row per record.
- The Tauri build and its React windows are gone; `just start` runs the
  GPUI app, and building Torchsnap or a gadget needs no bun.
- Gadget settings are the pages the host draws; ZeroTier has none.
- For gadget authors: the TypeScript SDK `@torchsnap/gadget-sdk` and the
  `frontend/` folders are removed. `[frontend]` tables in a manifest
  are ignored. The messages `stats`, `clear_history` and `refresh` are
  gone; a settings page names each `stats` and `action` item by an `id`
  and the gadget answers by that id.
- For gadget authors: the blocking `http::fetch`, `command::run(..).invoke()`
  and `website_metadata::lookup_blocking` are gone, with the `http` and
  `command` host interfaces and the `lookup-mode` argument of
  `website-metadata.lookup`. A gadget starts a task and awaits
  `http::fetch`, `command::run(..).output()` or
  `website_metadata::lookup`. A gadget that imports one of the
  removed interfaces does not load.
- ZeroTier's settings-panel message `forget`; the Forget row action covers
  it.
- For gadget authors: the fields `sections` and `section_height` of
  `VirtualGridProps`. A grid has no sections, and a tree that sets either
  field on a `virtual_grid` is refused as an unknown field.

### Fixed

- A letter typed while Tab has put the focus on a stop of a launcher view
  goes to the search field, as the spec says. Before, it was lost. The
  first letter cannot start a dead-key or IME composition; the next key can.
- Tab, Shift+Tab or a click that focuses another list, grid or tabgroup of
  a launcher view, also on its empty area or frame, counts as the user
  moving the selection, as an arrow does: the view's
  `selection-changed` carries the move's stamp and the entry's
  `query_preview` shows in the search field.
- A grid, such as the emoji picker's, no longer cuts its last row at the
  bottom edge. It shows as many whole rows as fit and spreads the spare
  height between them, while each cell keeps its square.
- A selected result at the bottom of the launcher card, where no footer
  follows it (an entry with no action and no hint), follows the card's
  rounded corners. Its selection fill and accent bar no longer stick out
  square past them.
- The launcher mascot's info overlay covers the card fully. The search
  field's placeholder, icon and caret no longer show through behind the
  text.
- The Source title in the console's column header stands over the source
  names of the rows, not over the dot before each name.
- On a system set to show scrollbars always, a scrolling area gives each
  of its scrollbars a strip of its own, as the Mac does. The closing brace
  of a code block and the last line of a long text no longer lie under a
  bar, and the rows of a list, a settings page, the settings sidebar, a
  select menu and the launcher's results end beside the bar. The strip
  appears only on an axis whose content is larger than the area. Where
  the system hides idle scrollbars nothing changes: the bar still lies
  over the content.
- The warning badge is readable in the light theme: "Stale" and "Broad
  access" are dark amber text on a stronger amber tint, where they were
  pale yellow on pale yellow. The dark theme is unchanged.
- The selected row at the top or bottom of a rounded group stays inside the
  group's corner. Its fill and accent bar used to stand out of the curve.
  For gadget authors: the host rounds the first and last child of any
  `div` with a radius at the corners they fill, with the radius less the
  border. A child takes a corner when the `div` is a flex line that does not
  wrap, stretches its children and has no padding at that corner, and the
  child fills the `div` across the axis. A `div` that scrolls, a grid and
  a hover or pressed look with a radius of its own are left out.
- The statistics and a view item on a settings page stand in the same
  inset as the rows. The status line of a view item lines up with its
  buttons.
- The note under a settings row, such as "Found 170 applications" after a
  rescan or a refused value, has the space of a row above and below its
  text. It used to sit right under the divider.
- A user gadget can no longer take the display name of a bundled gadget
  that failed to load. The name stayed free in that case, so two gadgets
  could look alike in Settings and the launcher. The user gadget now fails
  to load with the name in its reason, and the install review refuses the
  name too.

- The Calculator reads its history 2,000 entries at a time. A history of
  more than about 85,000 entries went past the 16 MiB the host allows one
  database result and the view showed an error instead of the list.

- Tab and Shift+Tab stay inside the dialog of a gadget's view while it
  shows. They used to walk on to the search field, the footer and the
  controls behind the dialog, and Return then acted on whatever had
  taken the focus.

- A command that exits with its output still unread no longer reports
  `output-incomplete` with a short or empty output when the machine
  stalls for about the half second the app waits for the pipes to close.
  The readers get another tenth of a second to be polled before the app
  gives up on them. A background process that holds a pipe still ends the
  wait, now after 0.6 seconds instead of 0.5.

- Reduce Motion now also reaches GPUI's own flag, so animations the app
  does not check by hand stand still when the system setting is on.

- For gadget authors: a `glob` constraint of a `[[permissions.command]]`
  rule now matches like the globs of `[permissions.filesystem]`. `*` and
  `?` stay within one path segment and `**` crosses segments, where `*`
  used to match `/` as well. A rule `refs/heads/*` accepted
  `refs/heads/a/../../etc` before and accepts only one segment now. A rule
  that relied on `*` spanning directories needs `**`.

- A gadget archive survives an app stop between the two steps of a replace
  or an uninstall. The next start puts the archive back instead of deleting
  it as a stale backup, so the gadget no longer disappears without a
  trace. A replace whose copy fails puts the old archive back at once.

- Blobs of the clipboard history, the icon cache and the favicon store are
  written to a temporary file and moved into place, so a crash or power
  loss while saving no longer leaves a truncated file that later loads as
  valid.

- In the launcher, the highlighted letters of an app or settings pane
  whose name holds an invisible or bidi control character are the
  matched ones, not their neighbours.

- Undoing a gadget replace or uninstall no longer reports "The change
  was not undone" when the restored archive's manifest cannot be read.
  The files were already back by then, so the undo had happened. Undoing
  a replaced pending install, which must read that manifest to record the
  first install, now reads it before moving any file and fails without
  changing anything.

- In a gadget's view, scrolling the list with the arrow keys no longer
  hands the selection back to the row under the mouse pointer. The
  pointer selects a row only when it moves onto it, as in the result
  list.

- A gadget in the user's gadgets directory can no longer take over the id
  of a bundled gadget. When a bundled gadget failed to load, its id was
  free: a copy with the same id loaded under it with the bundled gadget's
  data, settings and switch, could be installed, and deleted that data
  when uninstalled. The ids of `gadgets/bundled.toml` are now reserved: such
  a copy does not load and shows as failed, an install of it is refused,
  and a leftover archive with that id cannot be uninstalled from the
  Gadgets page.
- For gadget authors: `ui::progress` with a fraction that is no number,
  such as 0/0, or infinite shows an empty track; the host refused the
  whole view before.
- A gadget's picture that changes at the same place in a new tree, such
  as a cell that shows another photo, shows the new picture in the first
  frame instead of the old one until something else redrew the view, and
  a picture the launcher already holds no longer waits for an unrelated
  redraw. The same holds for a search's inline view.
- A gadget's picture whose shape differs from its box, such as a square
  photo in a wider cell, keeps the box its placeholder had once it is
  decoded. Before, it laid out as large as its shape asked for, such as
  80 by 80 points in an 80 by 60 cell, and drew past its box.
- For gadget authors: a `div`'s `pressed` look inside an actionable shows
  while the actionable is pressed also when the `div` has no `hover`
  look, and a `div` inside a disabled actionable no longer takes its
  `hover` or `pressed` look under the pointer, as its texts and icons
  keep their colour.
- An unchanged picture of a search's inline view draws in the first frame
  of the gadget's next answer, also when its bytes come in a new buffer,
  instead of showing the placeholder while it is decoded once more. The
  launcher knows a decoded picture by its bytes' content, so equal
  pictures under two keys are decoded once.
- In a gadget's view, an unkeyed node that appears above a scrolling
  `div`, a list, a grid or a tabgroup, such as a banner, no longer resets
  its scroll offset or takes its focus away.
- For gadget authors: a grid child's `span` and `start` count along the
  grid's columns or rows only: `span: 2` in three columns is two columns
  of one row, no longer also two rows, and `start: 3` is the third
  column of the next row, no longer the third row. Under an `actionable`
  or a pulsing `animate`, a `div`'s `grow`, `span`, `start`, shares of
  the parent and minimum sizes take effect, as they do without them.
  A sliding `animate`'s child takes its share of the track it slides
  along, so an indeterminate `ui::progress` shows its bar, which had no
  width.
- For gadget authors: the `hover` and `pressed` colours of a `text`'s,
  `time`'s or `icon`'s `color_in` take effect under the pointer; a
  disabled actionable keeps its leaves in their disabled colour.
- Tab under a gadget view's dialog no longer reaches the list or the
  buttons behind it.
- Cmd+, in the launcher runs the selected entry's "Open settings"
  action when it has one, once per press, as the footer says. It opened
  Torchsnap's settings instead. Without such an action it still opens
  Torchsnap's settings.
- A gadget's list or grid follows its selection only when the selection
  moves by key: resting the pointer on a row the edge cuts selects it
  without scrolling the list, and a new query that leaves the selection
  on the first row brings the list back to the top. A tabgroup in a
  scrolling `div` scrolls the member the arrows select into view.
- A gadget's grid no longer draws every one of its cells in the frame
  before it knows its width, and a list or grid laid out at a width of 0
  no longer redraws the view in every frame.
- A gadget's code that does not wrap scrolls sideways to the end of a
  line wider than the pane, and a wider line that scrolls into view
  widens the scroll range in the next frame.
- A long gadget list or grid no longer builds an entry for each of its
  rows in every frame, and a row far down the list lies where its index
  puts it.
- In a gadget's view with two lists, or a list and a grid, the one Tab put
  the focus on is the one everything goes by: the gadget hears its
  selection, its row's slot keys run (Cmd+Backspace on a row of the second
  list deleted nothing), a grid takes Left and Right, and the way back
  returns to its row.
- Escape under a gadget's dialog closes it wherever the focus is, also on
  the search field or after the button that had the focus went away; it
  did nothing there. While a dialog shows, VoiceOver reads only the
  dialog, as under the launcher's own confirmation, Ctrl+D and Ctrl+U no
  longer scroll the detail behind it and the footer no longer offers
  Scroll for it.
- A gadget's dialog over a list no longer loses the list's selection:
  after Cancel the row it was asked about is selected again, and the
  gadget's next excerpt and the way back keep it.
- A disabled button or row of a gadget's view runs nothing: Return, the
  slot keys and the footer leave it alone. Tab and the arrows pass a
  disabled button, and a group of disabled buttons is no tab stop. A
  disabled row can still be selected.
- A key held down in the launcher runs its action once. A held Return
  whose press opened a gadget's dialog no longer confirms the dialog,
  and with "Confirm destructive actions" off a held Cmd+Backspace no
  longer deletes again on every key repeat. Under a dialog, the host's
  confirmation or a gadget's, a held Return or Space presses no button,
  and the slot keys (Return, Cmd+Return, Cmd+C, Cmd+Shift+R,
  Cmd+Backspace, Cmd+,) run once per press. Letters and Backspace in
  the search field still repeat.
- The icons of applications that gadgets show are sharp and in the colours
  Finder shows them. They were scaled up from 64 pixels and drawn more
  saturated.
- A gadget's SQL cannot index an internal table of a full-text table, such
  as `notes_data` of the FTS5 table `notes`. An FTS5 rebuild over an
  expression index there recursed without end and aborted the app. A
  database that already holds such an index does not open, and the gadget's
  console says why. A statement that makes a table such an internal table,
  as a rename of a full-text table can, fails the same way and ends the
  database's use until the gadget starts again.
- A picture in a view that is not 4:3, such as a portrait photo, was cut
  off at the bottom of its box and stood off centre. It now stands whole
  and centred in its box, with the box's tint in the margins.
- An image next to a text in a horizontal stack of a view took the whole
  row, so the text ran down a sliver one letter per line. An image in a row,
  and a stack or group with an image in it, now takes at most a third of the
  row and at most 240 points, stays at the top, and the text beside it wraps
  in the rest.
- A picture box that the launcher's room caps is narrower than its column
  and now takes its place from the align of the stack it stands in.

- For gadget authors: an image a view shows that does not fit the 32 MiB
  of image bytes the host holds for a view writes a warning in the
  gadget's console when it starts to wait, instead of showing its
  placeholder without a trace.
- An action that runs longer than the launcher waits for it no longer
  loses its answer: the launcher says "the gadget is still working on
  it", and when the action answers, its footer line or dismiss still
  reaches the launcher if it is shown and nothing was done in it since.
  The gadget's console names what was applied and what was dropped.
- A view's footer line that the launcher held back, since a view gets
  one line per 2 seconds, is no longer dropped without a trace: the
  gadget's console gets a warning with its text, at most one per 2
  seconds.
- A command rule's `timeout-ms-max`, `max-output-bytes` and
  `max-stdin-bytes` apply: they cut a gadget's timeout and output cap,
  and a call with more stdin is refused. Before, only the host's own
  ceilings applied.
- A gadget view that Torchsnap refuses because it nests too deep, holds
  too many nodes or needs a required node it cannot draw now says where
  in the tree and why in the gadget's console, instead of a table index
  or no cause.
- A link in a gadget view whose host is a number other than a plain
  dotted quad, such as `127.1`, `0x7f.1` or `2130706433`, keeps its text
  without a target, as does one with a label such as `xn--apple-.com`.
  A URL parser reads these as other hosts than the footer's "Opens
  <host>" would show.
- The calculator's error, such as for `=s`, reads as a sentence in normal
  text behind a red error icon instead of a large red headline.
- Text a gadget's view shows above or below its list, such as the
  calculator's hint behind `=`, starts 16 points from the window's edge,
  where an inline answer's text starts, and keeps room from the search
  field, instead of sitting in the corner.
- Text a gadget draws in the warning tone reads in the normal text colour,
  since the amber was hard to read on the light theme; warning icons
  stay amber.
- A command that exited is no longer reported to the gadget as timed
  out when a process it started still held its output pipes 500 ms
  later, or the machine was too busy to read them in time. The gadget
  gets the command's exit status and the output read so far, and the
  log records a warning on `gadget.cap.command`. A command that runs
  past its own timeout still ends with `Timeout`.
- A gadget's SQL call with many statements in its text, such as 100 000
  times `SELECT(1);`, no longer crashes Torchsnap; it fails with "Multiple
  statements provided" like a call with two, and the gadget's database
  goes on.
- Opening a link or a file from a Torchsnap window gives up after 30
  seconds when macOS does not finish it, and logs a warning. Opening or
  revealing an app and opening a System Settings pane from the launcher
  give up after 30 seconds too, and the launcher shows the action as
  failed.
- The Open URL row ranks by how often and how recently each domain was
  opened again. Before, every opened URL counted toward one shared row, so
  opening github.com raised whatever domain was typed next.
- A bang whose query names its own service, such as `!g Google`,
  highlights the service name at the end of its row instead of the
  query.
- A ZeroTier network whose name holds an emoji or another character
  outside the Basic Multilingual Plane highlights the letters the query
  matched, instead of letters before them.
- A gadget icon or website icon whose file declares a huge picture is no
  longer decoded: a raster picture wider or taller than 4096 pixels (1024
  for a website icon), or one
  whose decoding would take more than 64 MiB, is refused from its header
  before memory is allocated for it, and the icon falls back as for any
  picture that does not decode. Before, a file of a few KB could make the
  app allocate hundreds of MiB.
- A gadget or website whose icon or picture makes the image decoder hang no
  longer stops the icons of every other gadget and website. Each gadget decodes
  two pictures at a time and each website one, and a decode that has
  itself run for 15 seconds makes way for the next picture of someone
  else. A gadget with one such decode goes on with the other; with two, it
  gets no pictures until one of them ends or it is turned off and on, and
  its card in Settings and its console say which of the two it is. Time a
  picture spends waiting for its turn does not count toward the 15
  seconds. All icons of one website share its turn, however many icon
  files the site serves.
- The SDK's test fakes hold a gadget's tests to the host's size limits. A
  file read over 16 MiB fails with the host's `too-large` error, an HTTP body
  over the request's `max-body-bytes` or 16 MiB reaches the gadget as the
  host's `http-error`, and the SQL fake refuses a value over 16 MiB, more
  than 2 000 columns and a result over 16 MiB. Before, such a test passed
  while the host refused the same call. The limits are in
  `torchsnap_gadget_ui::limits`.
- The SDK's SQL fake holds a gadget's tests to the host's SQL rules. It
  refuses `ATTACH`, the pragmas and functions a gadget's connection
  refuses, the `dbstat` table, and a denied function in a default, a
  CHECK or a trigger with the host's "<name>() is not allowed in a
  gadget's SQL". A function call takes at most 127 arguments, a statement
  at most 1 MiB of SQL and 16 384 instructions, and triggers fire each
  other at most 16 levels deep; a migration's statement may compile to
  32 768 instructions and be 32 MiB long, as on the host. Before, such a
  test passed while the host refused the statement. The rules are in the
  crate `torchsnap-gadget-sql`, which the host uses as well.
- A gadget built for a newer gadget API gets "<Gadget> needs a
  newer version of Torchsnap. Update Torchsnap." in Settings and in the
  install review even when its manifest uses something this version does
  not know, such as a new kind of argument rule or schedule. Before, it
  failed to load with a manifest error. Of such a manifest Torchsnap reads
  only the `[gadget]` table.
- A result action that answers with more than one `show-message`, or
  with a message beside a dismiss or a view request, writes one warning
  with the count to the gadget's console. Before, each such message
  wrote a line to the log file that did not name the gadget.
- A gadget that crashes, is stopped at its time limit, fails to start or is
  turned off between its own `BEGIN` and `COMMIT` no longer leaves its
  database inside that transaction. Torchsnap rolls the transaction back
  and writes a warning to the console. Before, the gadget's next start
  found the half-done writes, could not begin a transaction of its own,
  and lost every later write when Torchsnap quit.
- Security: a gadget manifest whose `[[permissions.command]]` rule names
  an opener (`open`, `xdg-open` or `start`, bare or as a path in any
  directory, in any case) is refused. Such a rule let the gadget start any
  application with any file or URL; a gadget that opens files uses
  `[permissions.opener] open-path = true`. A command whose program is a
  symbolic link to an opener under another name is refused when the
  gadget runs it, and a command runs the file that was checked, so a link
  changed between the check and the start cannot swap in another program.
- Installing a gadget from something that is not a regular file, such as
  a named pipe or a folder, fails with "the gadget archive is not a
  regular file". A named pipe had hung the install.
- A gadget whose shutdown panics while the app quits no longer keeps the
  gadgets after it from being turned off. The panic is written as an
  error with the console target `gadget.disable`.
- A Torchsnap that stopped answering and was taken over by a newer start
  no longer removes the newer one's single-instance socket when it quits
  at last. Before, the next launch started a third instance instead of
  reaching the running one.
- A link in release notes is opened only when its target has no user-info
  part (`https://apple.com@evil.example/`), a plain ASCII host name or
  IPv6 address and a valid port. Before, only the scheme was checked.
- A gadget icon whose path has a `..` segment is dropped with a warning
  instead of being passed on to the archive check.
- A file read refuses a path with a symlink in any directory, such as one
  swapped in after the path was checked. Before, only a symlink at the
  file's own name was refused.
- The focus ring of a sidebar entry in the settings window shows whole
  where the list scrolls the entry to its top or bottom edge, and no
  longer runs under the scrollbar. The entries end 14 px from the
  sidebar's right edge to leave room for the scrollbar, and an entry that
  the arrow keys bring to an edge stops 4 px short of it. The list has
  8 px of room under its last entry at the end of the scroll.
- Quitting after a failed settings write no longer writes the older value
  of a setting over one that another part of Torchsnap stored just before
  (the updater, a gadget turned off after a crash).
- In the GPUI developer console, the `s` and `o` keys keep the selected
  record in view when the filter leaves a long list. The list had jumped
  to its end and left the record out of sight.
- Quitting Torchsnap right after it starts, or while the control channel
  binds a socket that went missing again, no longer leaves the control
  server or its socket file behind. A quit also no longer removes the
  control socket of a successor that took the path over while the
  control server was binding its own. An instance that starts while the
  previous one still runs no longer goes without a control server when
  the previous one binds its socket again at that moment.
- The developer console lists the hint "Only this operation" only for a
  selected record that has an operation, since the key does nothing for
  one without.
- The welcome and the developer console windows keep their keys when the
  control that has keyboard focus goes away: focus returns to the window,
  so Tab and the window's shortcuts keep working until the next click.
  The console's operation chip, which goes away when pressed, hands focus
  to the record list, so the arrow keys and the list's other keys work
  at once.
- On the last page of the welcome window keyboard focus starts on the
  page heading, which Tab skips, so that a second Return does not open
  the launcher and finish the welcome before the shortcut was tried.
- The last page of the welcome window no longer asks you to press a
  shortcut that does not work. When the launcher shortcut has a problem
  or none is set, the page says why and offers "Go back to choose another
  shortcut", which leads to the shortcut page with the Change button
  focused. "Open the launcher" stays. In that case the page is headed
  "Almost set" instead of "You're set", and a screen reader hears the
  same.
- The welcome window shows why launch at login did not change when macOS
  refuses it, as the General settings page does: "Launch at login could
  not be changed: ..." below the switch. The line goes with the next
  change.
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
- A panic that Torchsnap recovers from (a gadget that panics in its
  settings handler, a task on the runtime) no longer counts as a crash. It
  no longer writes `crash.log`, no longer replaces the report of a real
  crash and no longer shows "Torchsnap crashed" in the developer console.
  It is an error record with its stack, in the log file as well. A crash
  report lists the panics that came before it.
- A gadget call that never returns now leaves a "still running" line in
  `torchsnap.log` after 5 s, also with the developer console off.
- A shortcut that macOS refuses when a shortcut recording ends no longer
  disables the shortcuts after it, and Settings shows the reason next to
  the refused shortcut. Each shortcut registers on its own, in the order
  of the list.
- Cmd+Backspace in the launcher runs the Delete action of the selected
  entry. The text field's own Cmd+Backspace took the key and deleted
  the query text instead, whether or not the entry had a delete action.
- A gadget action that panics no longer closes Torchsnap. The launcher
  footer shows "<title> failed: a background task failed". The same holds
  for an icon whose reading or decoding panics: the row shows the
  fallback icon. Actions run on a thread with a Tokio runtime, which the
  gadget host requires.
- The welcome window's launch-at-login switch ignores a click while the
  system is still changing the setting, so two quick clicks can no longer
  leave the system opposite to the switch.
- A gadget action that finishes after the launcher was hidden no longer
  closes the launcher shown next or clears the query a hide kept.
- A panic in the system call that opens a link or a file, or shows one in
  Finder, no longer closes Torchsnap. This covers the update window's
  links, the links of settings pages and the launcher's "Show file" for
  a damaged settings file. The failure goes to the log. The emblem link
  and the Acknowledgements button of the General page no longer wait for
  the system on the main thread.
- A shortcut change while the app is busy no longer marks every shortcut
  as refused in Settings. When the app does not answer in time, shortcuts
  that did not change keep their state, a changed or new one shows that
  it may not be registered, and the registration is tried once more.
  The wait no longer holds one of the background workers that search and
  settings changes run on.
- Opening the launcher no longer logs a `RefCell already borrowed`
  error in the developer console. The launcher's placement and show now
  run outside the app update, so the window callbacks AppKit makes
  during them are no longer lost.
- Torchsnap starts on default settings when `settings.json` cannot be
  parsed as a flat JSON object, instead of quitting at every launch. The
  damaged file is kept as `settings.json.broken-<date>-<time>` next to
  the new one, the launcher shows "Settings were damaged and reset" with
  a "Show file" button until it is dismissed, and the welcome window does
  not open again.
- A start that fails writes the reason to the log file and shows an
  alert, "Torchsnap could not start", instead of quitting without a trace.
- Keyboard focus no longer gets lost when the focused button or dialog
  disappears. In the update window, Escape, Return and Tab keep working
  after the phase changes. In the settings window, Tab keeps working
  after Retry turns into a notice, and closing the install review
  returns focus to the control that had it.
- An open dropdown list closes when keyboard focus leaves its control
  (Tab, Shift+Tab, the window losing focus) instead of staying drawn over
  the page. A control that gets disabled while its list is open stays
  closed when it is enabled again.
- The log file of a release build now holds the warnings and errors the
  app itself records about gadgets (a trap with its backtrace, a failed
  capability call, a compile or enable failure), also with the developer
  console off. They were lost before.
- Every line of the log file is one line. A gadget's message, a field and
  a `log` record are cut to 4 KiB (1 KiB for a gadget's own lines and for
  the host's records of its capability calls), URL
  credentials and queries are removed, and control characters are
  escaped. For its own lines, and again for the host's records of its
  capability calls, a gadget can write 600 lines and 320 KiB per minute
  to the file, and the file says when it dropped more.
- The failure texts of a gadget's search and command no longer carry the
  query or the command line in the log.
- The website metadata cache no longer deletes its favicon files when
  its database cannot be queried for the keys still in use. The cleanup
  waits for the next round.
- A gadget with a long name no longer runs out of its entry in the
  Settings sidebar. The name is cut to one line with an ellipsis, and
  hovering the entry shows the full name.
- A gadget that opens SQL storage handles without end no longer crashes
  Torchsnap. Its call fails with "too many open SQL handles" and only
  that gadget is affected.
- A system clock set before 1970 no longer crashes Torchsnap. The
  frecency ranking reads it as time 0.
- A gadget request that accepts invalid TLS certificates fails with a
  transport error, instead of crashing Torchsnap, when the HTTP client
  cannot be built.
- The launcher's text cursor shows with the window instead of a while
  after it. Typing already worked at once.
- The GPUI launcher leaves the screen at once when it hides. AppKit's
  default window animation faded it out over about 170 ms, which was
  most of why it seemed slower to close than the Tauri build (median
  185 ms from the hide request to the window being gone, now 32 ms).
- A built-in gadget whose registration fails no longer stops the GPUI
  app from starting. The failure goes to the log and to the notice about
  gadgets that did not load, and the other gadgets start. This happens
  when the host cannot name a directory the gadget needs, as the
  clipboard gadget does for its data.
- Tiling window managers such as yabai manage the windows of the GPUI
  build again. The app starts as an Accessory app, which yabai never
  attaches to, so its windows had no accessibility reference and stayed
  unmanaged. The app now shows itself as a regular app for a moment at
  launch, as the Tauri build did.
- The sidebar of Settings scrolls when the window is too short for all its
  entries, and a selected or keyboard-focused entry that is out of view is
  scrolled into view.
- A setting's long description no longer runs out of its row in Settings.
  The row grows with the wrapped text and keeps its switch or control
  centred. Rows of statistics grow the same way when a label wraps.
- Every window of the GPUI build uses the Inter typeface, as the Tauri
  build did. Settings, the welcome window, the update window and the
  developer console had drawn their text in the system font.
- A click on the transparent part of the mascot picture now dismisses the
  launcher like a click anywhere else beside the card. Only the figure
  itself catches clicks, and only a double click on it opens its info.
- The launcher footer of the GPUI build no longer draws its hints into
  each other. Hints that do not fit on its one line are left out and
  listed under "… N more".
- Italic text in the GPUI build is drawn italic. The build embeds Inter
  Italic, since GPUI does not slant an upright face: the launcher mascot
  info overlay, the "waiting" hint of the shortcut recorder and
  emphasis in the update notes were upright before. Inter Medium and
  Inter SemiBold Italic are embedded too, so text set in those weights
  no longer falls back to Regular or to an upright face.
- In the GPUI build, the launcher no longer jumps while you type. Its
  window resized with every change of the result count, and macOS keeps
  a resized window's bottom edge, so the mascot and the search row moved
  for a frame. The window now keeps one size while it shows, room for a
  full page of results as in the Tauri build, and only the card inside
  changes. A click in the empty area below a short card dismisses the
  launcher, as one beside the card does.
- In the GPUI build, the mascot's info text (a double click on the
  mascot) wraps over several lines again and covers the whole card,
  search row included, as in the Tauri build. A long text ran past the
  card's edges on one line, and the search row was drawn over it.
- In the GPUI build, gadget icons draw everything the icon protocol
  allows. A manifest `icon` of `emoji:<character>` shows the character,
  and a `data:image/...;base64,` icon, also of a result entry, shows
  the image. A result entry's relative `AssetIcon` path shows the file
  from the gadget's archive; a path that is absolute or leaves the
  gadget shows the default icon. Icons, also website favicons, can be
  PNG, WebP, ICO, JPEG, GIF (first frame) or SVG, at most 1 MiB, and for
  the pixel formats at most 1024 pixels a side. A `data:` icon may be
  base64 or percent-encoded. Before, these icons showed the default icon.
- In the GPUI build, the Check for Updates menu action opened an update
  window that did not check. It starts a manual check now, and the
  window comes up with it.
- In the GPUI build, "Check for Updates" in the settings General page did
  nothing. It starts a manual check and opens the update window now.
- In the GPUI build, "Developer Tools..." never showed in the tray menu.
  It shows while the developer console is on, also when the app starts
  with the console on, and hides when it is switched off.
- In the GPUI build, Enter or Space on a focused settings sidebar item,
  banner button or disclosure header ran its action twice, once on the
  key down and once on the key up. It runs once now.
- The control socket server no longer replaces a socket that another
  process bound at its path while the server was binding it again after
  the file went missing.
- The control socket server removes the `.control-<pid>.tmp` directories
  that crashed runs under other pids left in the data directory.
- Control API: in the GPUI build, `show` before the launcher is ready is
  queued and runs once the launcher registers, as the keyboard shortcut
  does, instead of answering error `-1`.
- A gadget whose component cannot be compiled, including after a corrupt
  compile cache, fails to start with "<name> could not be compiled:
  <reason>" on the Gadgets page and in the launcher notice in the GPUI
  build.
- A gadget whose manifest names an image file as its icon shows that image
  in the settings sidebar and on the Gadgets page in the GPUI build. A
  file over 1 MiB or 1024 pixels, or one that is no PNG, WebP or ICO
  image, keeps the default icon.
- The update window names the step that failed (check, download, verify,
  unpack, install or restart), "Copy details" copies the full error
  including its technical cause, and "Try Again" after a failed download
  or install runs the install again for the same update instead of
  checking again. The control API's `update.status` answers a failure
  with `step` and `detail`.
- The control socket and the single-instance socket close a connection
  from another user before reading anything from it, and log the
  refusal. Their file mode kept other users out before, except where an
  inherited macOS ACL entry let them connect.
- A gadget that panics while handling a setting change no longer stops
  every other settings reaction until the next restart. The panic is
  logged with the gadget's id, and later changes still reach the other
  gadgets, the shortcut reactor and the control channel, frecency and
  website metadata settings. When more than 256 changes pile up unread,
  every setting is applied again with its current value instead of
  dropping the missed ones.
- A WASM gadget's `[shortcuts]` manifest section registers its global
  shortcuts. The manifest was parsed but the host never registered it.
  A press reaches the gadget as the `shortcut_pressed` message with the
  payload `{"id": "<shortcut id>"}`.
- The install review lists every file read a gadget can use on this
  Mac. A pattern such as `${home}/.ss\h/**` could reach `~/.ssh` while
  the review set it aside under "+N for other systems", and so could
  reads below `/etc`, `/var/lib` and `/usr/share`. A backslash in a
  filesystem pattern now matches a backslash and escapes nothing, and
  only Windows drive paths and the Linux-only `/proc`, `/sys` and `/run`
  are set aside.
- A gadget can no longer stop Torchsnap or show images from your disk
  through an icon URL. An icon of the form `torchsnap-favicon://...`
  that the website metadata service did not issue is dropped with a
  warning in the log. Before, a short key crashed the app each time the
  row showed, and a key with `..` made the launcher draw any image file.
  A stray file in a cache folder no longer crashes the cache cleanup.
- A gadget's open and reveal calls can no longer pass options to
  `open(1)`. A URL or path that started with `-`, such as `-a`, was read
  as an option. Torchsnap now runs `/usr/bin/open` instead of the first
  `open` on the `PATH`, puts `--` before the value and gives it no
  standard input.
- A crafted gadget archive can no longer stop Torchsnap from starting.
  Reading a file out of an installed `.torchsnap` archive had no limit
  on its decompressed size, so a few kilobytes of compressed data could
  fill memory on every launch, and the sizes an archive declares were
  trusted. Files are now refused above 32 MiB, the WASM component above
  64 MiB, `manifest.toml` above 1 MiB, and an icon above its 1 MiB limit
  while it is read. The archive's own size claim no longer sizes a
  buffer. Installing an archive whose WASM component is over its limit
  or missing fails at once instead of when the gadget first runs. A
  gadget in directory form has the same limits, and a pipe in its folder
  is refused instead of blocking the read.
- The shortcut recorder in Settings takes a combination at the press of
  its key, as the shortcut fields of System Settings do, instead of
  waiting for the key to be released. Holding the key down does not
  trigger the app's own binding for the combination just recorded.
- Cmd+W closes the open Settings window and Cmd+M minimizes it. Both
  keys did nothing there.
- The fallback directory of the control socket (for a user name of more
  than 17 bytes, and for a test profile) and of the single-instance
  endpoint (more than 33 bytes, and a test profile) is `ts-<hash>/` below
  the user's temporary directory instead of a guessable name in the
  shared `/tmp`. Another account can no longer keep Torchsnap from
  starting by creating that directory, or point its sockets elsewhere
  with a symbolic link. A directory that is a link, not a directory,
  belongs to another user or lets others in is refused. The control
  server prepares its directory again before it binds a socket file that
  went missing, and a second start sends its arguments only to a primary
  of its own user. `/tmp` stays as the last resort, with a warning in the
  log, when the system names no usable temporary directory. The control
  socket of a test profile moves with it (`info.socketPath` reports the
  path); an instance of an older build and one of this build do not see
  each other's endpoint.
- A settings change that cannot be written to `settings.json` is shown
  for every setting, not only for shortcut fields. The Settings window
  shows a banner with the cause and a Retry button, and the launcher
  shows a notice with Retry and Dismiss. While a Retry runs, both say
  "Retrying to save the settings..." and Retry cannot be pressed again.
  VoiceOver announces the failure again when a Retry fails again, and,
  at most every 30 seconds, when another change cannot be saved either.
  Torchsnap tries again
  with the next change, on Retry and when it quits; changes that still
  cannot be saved are lost at quit. Quit used to skip the save when nothing was
  queued, so settings from an earlier failed save were lost even when the
  disk had recovered.
- "Check for Updates" while another check runs shows that check's result
  in the update window, also when it is a failure, instead of an empty
  window. Choosing "Check for Updates" or "Update to X..." while an update
  waits brings that update up and keeps it, where it started a new check
  that could replace it. A second Install press, or a check that ends
  during a download, no longer starts a second install or puts the window
  back on the Install button.
- Torchsnap installed on an external or second internal drive (a folder
  under `/Volumes`) updates itself. Only a copy that runs from a
  read-only volume is told to move to the Applications folder. The
  mounted disk image keeps its own sentence; another read-only volume,
  such as a network share, gets "Torchsnap runs from a read-only volume.
  Move it to Applications to update."
- Switching a gadget off while it starts no longer runs its `disable()`
  during its `enable()`. Quitting while a gadget starts no longer leaves it
  enabled without its `disable()` having run.
- A gadget that does not answer no longer holds up turning it off or
  quitting Torchsnap for 30 seconds or more.
- The update window and the developer console draw in the system's light
  or dark appearance and follow it when it changes. Opened from the menu
  bar after the system switched between light and dark, they could draw
  in the appearance Torchsnap had seen last.
- On macOS, an interrupted wait in wasmtime's handler for gadget crashes
  could abort Torchsnap. Gadgets run on wasmtime 51, which resumes the
  wait instead.
- A wrapped text in a detail pane, such as a copied paragraph in the
  clipboard history, scrolled in a strip of three lines while the pane
  below stayed empty. The text now fills the pane down to the facts and
  scrolls inside it when it is taller than that.
- For gadget authors: the test fake of `path_resolver::resolve` reports an
  unterminated variable as the host does, with the text from the `${`
  on. It reported the whole template.

### Security

- wasmtime 51.0.0 brings the fixes for the wasmtime advisories published
  after 49.0.5: GHSA-2674-w29h-wqvj, GHSA-43j2-gcp4-m22g,
  GHSA-5m8g-xhq4-4h93, GHSA-f8mm-ggr3-89wh, GHSA-hj27-mpw9-ff4c,
  GHSA-rc4p-x33f-vpr2, GHSA-wvgq-g5hf-6gm6, GHSA-xrvr-8678-5wp8 (fixed in
  49.0.6) and GHSA-f2pq-268w-886c (fixed in 49.0.7).
- A gadget's HTTP request that is redirected to an origin its manifest
  does not list fails with `permission-denied` naming that origin. Before,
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
  `permission-denied`.
  On an IPv6 network, a device's global address counts as public: another
  device on the network, the router or a service on the Mac that listens
  on all addresses stays reachable that way. VPN tools that answer names
  with addresses from `198.18.0.0/15` (fake-IP mode) resolve names
  themselves, so the check does not hold under them.
- A gadget's asset path with a backslash, or with a colon before its first
  `/`, is refused like an absolute path, so a path stays inside the
  gadget's own files without resting on the check at read time alone.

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
