# How the host runs gadgets

This page explains what Torchsnap's gadget host does with a gadget once it
has found one. It covers how the host turns gadgets on and off, how a query
reaches them and how their answers become one list. It also covers how
setting changes and shortcuts reach a gadget, and how the host hands out
clipboard copies. You'll want it when you work on `torchsnap-gadget-host`,
`torchsnap-gadget-runtime` or `torchsnap-gadget-services`, or when you wonder
why the launcher behaves the way it does.

The page leaves out what other docs already explain. The gadget API, from
the manifest to every host service, is documented for gadget authors on
[docs.torchsnap.app](https://docs.torchsnap.app). The crates' READMEs give
each crate's shape. "One search through the crates" in
[development.md](development.md#one-search-through-the-crates) follows one
keystroke from the launcher into a gadget's database. This page fills in
the rules the host follows along that way.

A gadget is a WebAssembly component that the runtime runs. The host reaches
it through a `WasmGadgetBridge`, which implements the `Gadget` trait of
`torchsnap_gadget_services::host_api`.

The host keeps each gadget in a slot, a `GadgetSlot` in the host's
`lifecycle/slot.rs`. The slot holds the gadget and a flag that says whether the host
uses it. It also holds a queue of changes for the gadget, such as its start
or a new setting value, and hands them over one at a time. Most sections
below come back to the slot, starting with how the slots get filled.

## Where gadgets come from

At startup, `loading/loader.rs` fills the slots. It looks for gadgets in up
to three directories, in this order:

1. The gadgets that ship with the app, in the app's resource directory.
2. In debug builds only, the checkout's `gadgets/` directory.
3. The user's own gadgets, in `<app_data_dir>/gadgets/`.

A gadget comes either as a `.torchsnap` archive or as a plain
directory. When one directory holds both forms under the same name, only
one of them loads. In the app's and the user's directory the archive wins.
In the checkout the directory wins, since it's the working copy that
`just build-gadget` writes. `loading/discovery.rs` in
`torchsnap-gadget-host` has these rules.

Two directories can also offer the same gadget id. The earlier directory
owns the id, even when its copy fails to load. Settings then shows the
failure, and no later copy takes its place.

The ids in `gadgets/bundled.toml` belong to the gadgets that ship with the
app. A gadget in the user's directory with one of those ids doesn't load,
even when the bundled gadget is missing or broken. The id decides which
home directory, database, settings and usage history a gadget gets, so a
user's gadget under it would run on the bundled gadget's data. The display
names of the bundled gadgets are protected in the same way.

A gadget in the user's directory under the old id of one of Torchsnap's
gadgets, such as `calculator` for `app-torchsnap-calculator`, doesn't load
either. Every start moves what the profile keeps under an old id to the new
id, so a user's gadget under the old id would hand its state to Torchsnap's
gadget. `renamed_gadgets.rs` in `torchsnap-base` holds the table.

A manifest can limit its gadget to some systems with `platforms`. On any
other system the loader skips the gadget, and Settings doesn't list it.

Once the app has started, the slots stay as they are. That's why
installing, replacing or removing a gadget takes effect only after a
restart. [torchsnap-install's README](../crates/torchsnap-install/README.md)
covers how those changes wait for it.

## What a gadget may use

A gadget reaches the clipboard, the network or its database through a
capability. [torchsnap-gadget-services' README](../crates/torchsnap-gadget-services/README.md)
explains what a capability is and how to add one. This section covers how
a gadget gets the ones it may use.

Only the host builds capabilities, and it builds them before the gadget
exists. The loader hands `GadgetHost::register_with_caps` a list of
`CapRequest`s. Each request names one capability, and some also carry its
permission rules or its configuration. `build_provisioned_caps` turns the
list into the gadget's `ProvisionedCaps`, in which everything the gadget
didn't ask for is `None`. The gadget's constructor then receives the
finished bundle.

What the capabilities are built from, such as the app's directories, the
settings store and the icon cache, is in the `ProvisioningContext`. The
app creates it once at start, and no gadget ever sees it.

Some capabilities need the app to act for them, for example to open a URL
or to quit. `GadgetHost::new` takes two sets of services for that.
`SystemServices` reaches the operating system, and `ShellServices` reaches
the app's windows, launcher and shortcuts. A capability gets only the one it
calls.

### Where the requests come from

`WasmGadgetBridge::cap_requests_from_manifest` reads them from the manifest,
from `[permissions]` and `[storage.sql]`. It always adds the gadget's own
settings and usage history, which need no permission because both are limited
to the gadget's id.

`inline-view` is a permission without a capability. The bridge reads it
from the manifest and drops an inline view the gadget may not show.

### When it happens

The host builds the capabilities of every gadget while the app starts,
also of those that are turned off. That's why the database capability
only remembers its path and its migrations. The database opens when the
gadget starts.

When this fails, for example because a migration file is missing or a
command rule doesn't compile, the gadget gets no slot. Settings lists it
with the error.

A second check follows when a gadget starts, before any of its code
runs. The interface gate (`interface_gate.rs` in the runtime) compares
the component's imports with its capabilities. A gadget that imports
`clipboard` without the permission for it doesn't start, and the error
names the interface. The gate also refuses an interface it doesn't know.

The gate is the one check for a missing capability. The imports behind it
take their capability through the accessors of `ProvisionedCaps`, which
panic when it isn't there.

### Paths in permission rules

A manifest can use variables such as `${home}` and `${xdg-config}` in
its rules. `GadgetPaths` holds their values for one gadget, and the host
uses it in two places:

- While it builds the filesystem and the command capability, it replaces
  the variables in their rules. The gadget needs no permission for that
  and doesn't notice it.
- With `path-resolver = true`, the gadget can ask for the values itself
  through the `path-resolver` import. It needs them to build a command
  argument that a `path-under` rule accepts.

## How a gadget reaches back to the host

A gadget has things to tell the host on its own, such as that it crashed.
For that its constructor receives, beside the capabilities, the gadget's
`HostLinks`:

- The crash hook tells the host that the gadget crashed.
- The notes put a line on the gadget's card in Settings, for example while
  a call runs long. They also carry the console that the gadget's records
  go to.
- The effect sink takes what the gadget asks of the host in a background
  call, one that answers no query and no action, such as a timer tick. It
  can ask the host to search again, for example. Through the sink the host
  also hears that the gadget's catalog, the entries it keeps ready for the
  search, changed.

### What a new part needs

The parts inside a gadget get what they need the same way, when they are
built. A gadget's instance, the one running copy of its component,
receives in one value what it works with, such as its database connection,
the gadget's files and the places it reports to. When a new part needs
something from outside, we recommend you pass it to the constructor too.
With a field that stays empty until a later call fills it, every reader of
the field has to handle the time before that call.

The exception is two parts that need each other. An instance reports to its
lane, the queue that feeds events to the gadget one call at a time, such as
actions, setting changes and timer ticks. The lane in turn calls the
instance. So both are built first, and the instance learns of the lane
afterwards.

## Turning a gadget on and off

Every gadget has a switch, the setting `enabled.<id>`, and the host owns
it. A gadget's own settings live under `gadgets.<id>.`, so a gadget can
neither read nor change its switch. Settings shows the switch to the user,
except for the gadgets that are [always on](#gadgets-that-are-always-on).

The switch records what the user wants. Whether the host uses the gadget
is the slot's flag, and we call a gadget with that flag set active.
Searches, shortcuts and actions reach a gadget only while it's active.
Usually the flag follows the switch. The next two sections cover what
happens when a gadget can't run: a failed start and a crash.

The host keeps what it has to say about each gadget in one `GadgetStatus`
record: why it doesn't run, what it reported itself and the host's own
notes. A start that is under way counts as a reason not to run until it
ends, and Settings lock the gadget's switch for that long.
`GadgetHost::status` hands out a receiver of all records, which Settings and
the launcher notice follow.

### When a start fails

A start that fails clears the slot's flag and leaves the switch on. The
host keeps the error in the gadget's `GadgetStatus`, and Settings shows it
on the gadget's page with a Retry button. Retry calls
`GadgetHost::retry_enable`, which starts the gadget the same way turning the
switch on does. When the user turns the gadget off instead, the error goes.

### When a gadget crashes

A gadget crashes when one of its calls runs past a limit or traps, which is
how WebAssembly ends a call after an error it can't go on from, such as a
panic. The gadget's instance, its running copy with its memory, is gone then.
The host starts the gadget again, so a fault that happens once costs the user
little. It does so at most three times within an hour, counted by `CrashLimit`
in `lifecycle/crash.rs`. The launcher notice and the gadget's status don't report such
a crash, and the gadget stays active, so its shortcuts stay registered.

The host learns of the crash through a callback, the crash hook. It may run
on a thread that is still inside the gadget's call, so it only asks for the
restart. The restart goes through the slot's queue as a
`SlotChange::Restart`, and a gadget the user turned off meanwhile stays off.

The fourth crash within the hour turns the gadget off until the user clicks
Retry or Torchsnap starts again. The stored switch stays on, as it is the
user's choice. The hook queues a `SlotChange::Restart` after this crash too,
which starts nothing. Its delivery takes the gadget's inline view off the
screen and gives up its place in the start order.

The host keeps the cause in the gadget's `GadgetStatus`. The launcher says
that the gadget crashed, and the gadget's page in Settings shows the same with
a Retry button. Retry starts the gadget with a count of zero crashes, and
turning the gadget off removes the message.

### Gadgets that are always on

Some parts of Torchsnap are gadgets the user would miss, such as the one
that puts **Quit Torchsnap** into the launcher. The `always_on` list in
`gadgets/bundled.toml` names them. The ids of that list are bundled ids, so
a gadget of the user's can't take the place of one.

The loader hands the list to the host, and `initialize` switches
these gadgets on, also when the settings hold them as off. Settings shows
**Always on** where the switch and the source badge of other gadgets are.

The gadget, its manifest and the gadget API know nothing about the list.

### Starting at launch

At launch, `start_gadgets` starts every gadget whose switch is on. The
starts run side by side on the blocking pool, the threads the async
runtime keeps for work that may block. Each start goes through the slot's
queue as a `SlotChange::Start`. A switch the user flips during a slow start
therefore waits behind it instead of racing it. That holds for turning the
gadget off too. Only [quitting the app](#quitting-the-app) cuts a running
start short.

### Stopping a gadget

A gadget may still be running a call when the switch goes off, so the bridge
stops it in steps (`tear_down_by` in `bridge/teardown.rs`).

First the bridge lets go of the gadget's instance, and the instance's
lane closes. Closing it drops the queued events, stops the timers, ends the
clipboard subscription and cancels the requests the gadget started. The
gadget's prefixes stop routing at the same moment.

A call that already runs then gets time to end:

- It gets up to 10 seconds (`TEARDOWN_LIMIT` in the runtime's
  `limits.rs`).
- A call that has already run for more than 2 seconds gets no wait. The
  bridge cuts it at once.
- After a cut, the bridge waits one more second for the call to stop.

When the gadget went quiet without a cut, the bridge closes the views the
gadget has open, its own screens in the launcher or in Settings. Then it
calls the gadget's `disable`. A gadget whose call was cut stays off without
its `disable`, and its console shows the warning "Turned the gadget off
although it did not stop in time". The
[runtime's README](../crates/torchsnap-gadget-runtime/README.md) explains
what happens to the instance and its compiled component.

### Quitting the app

At quit, `disable_all` stops every gadget at once. It doesn't go through
the slots' queues. Instead it marks every slot as shutting down, so no
queued change runs from then on. Then it asks the gadgets to begin their
shutdown. That cuts a running start and closes the gadget's lane.

Only then does the quit wait. All gadgets share one deadline of 10 seconds
(`QUIT_TIMEOUT`), and each one stops on a thread of its own. A slow gadget
therefore doesn't add its wait to the next one's.

## A search inside the host

The launcher asks the host for results on every keystroke, in two calls.
`GadgetHost::begin_search` takes a `ResultSink`, a callback that takes one
`SearchMessage` per call, and makes the new search the current one.
`GadgetHost::run_search` then answers the query. It doesn't hand back the rows
in one piece, so a search calls the sink several times.

The launcher's adapter makes the first call on the thread that takes the
keystrokes and the second in a task of its own. The runtime may drive the
tasks of two searches in either order. The search that was begun last is the
current one all the same.

A search without a prefix shows why. The host first sends the rows of the
catalogs, the entry lists gadgets keep ready, as one message. Then, as each
gadget answers, it sends that gadget's rows as a message of their own. The
launcher merges each batch into its list when it arrives, so the list grows
while the user looks at it. A last message says that the search is over.

A search sends these messages:

- `SearchResults` carries one batch of rows, either from the catalogs or
  from one gadget.
- `Inline` names the inline view that wins, or none. An inline view is the
  small card a gadget can show above the rows, such as the calculator's
  result.
- `Note` carries a line for the launcher's footer, when the host refused
  something a gadget sent.
- `Refreshed` carries the new rows of one source that was asked again,
  see [When rows are out of date](#when-rows-are-out-of-date). It can
  arrive after `Done`.
- `Done` ends the search.

A batch of rows travels as `Hits`: the rows of one source for one query,
best first. For a gadget's answer it holds the rows themselves. For the
catalogs it points into the published lists, so a match copies no entry,
and it marks the matched letters of a title only when the row is read.

The host never cancels a search. The next keystroke starts the next
search, and the older one runs to its end. What the host holds about the
current search stands in one place, `CurrentSearch`, behind one lock: the
rows as they were sent, so a row's action can be found when the user runs it,
the inline view, the sink, and what each source was asked. Each search gets a
generation number, a new one replaces all of it in one step, and whatever
arrives for an older generation is dropped.

Before the host asks anyone, it decides where the query goes.

### Where a query goes

A gadget can claim prefixes, short strings at the start of a query. A
search prefix, such as the template gadget's `tpl:`, sends the query to
that gadget alone. A view prefix, such as the emoji picker's `:`, opens
one of the gadget's views in the launcher. `route_of` picks one of three
routes:

- `Route::Plain`: no prefix matches. The catalogs and every gadget that
  answers queries without a prefix get the query.
- `Route::Search`: the query starts with a search prefix, and only the
  gadget that owns it answers.
- `Route::View`: the query starts with a view prefix. The launcher shows
  that view, and the host only sends `Done`.

The longest matching prefix wins. Search prefixes and view prefixes
compete in the same pool, and only active gadgets claim any. An empty query
never gets this far: the host answers it with `Done` and nothing else.

Two active gadgets can claim the same prefix. `prefix_owners` gives it to
a gadget that ships with the app first, and otherwise to the gadget that
started first. Gadgets that start at launch count in the order the
loader registered them, no matter which start finishes first. A gadget
the user turns on later counts after every gadget that already runs. The
gadget that loses keeps its other prefixes.

### Behind a prefix

Behind a search prefix, only the gadget that owns it answers. The host
calls its `search` on the blocking pool, with the query minus the
prefix and with the prefix itself. Then it adds frecency to the rows'
scores, the bonus a row earns when the user runs it often and recently.

The host sends the rows as one `SearchResults` batch. Then it offers the
gadget's inline view and sends `Done`. No catalog is searched.

### Without a prefix

Without a prefix, the search runs in two phases: the catalogs first, then
the gadgets.

A catalog is a list of entries a gadget keeps ready, such as the app
launcher's applications. The host matches the query with `ui::Matcher`,
the matcher gadgets rank their own rows with, so the catalog's scores and
a gadget's sort together. An entry's title and each of its keywords score
on their own, and the best wins, a keyword one point below the same match
on the title. When none of them holds every word of the query, all of them
joined score once more. A keyword that matches is scored but not
highlighted.

No gadget code runs for this. A gadget publishes its catalog again
whenever the list changes, and the bridge keeps the last list it
accepted.

The catalog rows of all gadgets go out as one batch. The host sends it
even when it's empty, because the launcher takes the first message of a
search as the signal to replace the old rows.

Then every active gadget gets a `search` call, all of them at once
on the blocking pool. A gadget whose manifest sets `[query] root = false`
answers only behind its prefixes. It gets no call, and nothing waits for
it. Each answer goes out as its own batch as soon as it arrives, so a slow
gadget doesn't hold back the fast ones. An answer that offers only an
inline view and no list sends no batch. After the last answer the host sends `Done`.

A fault in one gadget's call doesn't stop the search of the others. A gadget
that traps or runs past a limit crashes, as
[When a gadget crashes](#when-a-gadget-crashes) describes, and answers
nothing in that search. When the host's own code panics inside a gadget's
call, the host leaves the gadget out of that search, records the panic on the
gadget's console and delivers the other gadgets' answers. The gadget stays
on.

### The order of the rows

The host sorts each batch before it sends it. A catalog batch and a
gadget's batch without a prefix use `cmp_sort_key`: score, highest first,
then the gadget id, then the entry's id. Strings compare by code point.
Behind a prefix, the host sorts by score alone and keeps equal scores in
the gadget's order. The frecency bonus is already part of the score at
that point.

The launcher merges the batches into one list (`apply_batch` in
`windows/launcher/results.rs`). The list holds one place per match, the
batch and the row within it, and builds a row from the batch's `Hits` when
it draws or runs it. The places are sorted by score, gadget id, batch and
row, with the batches in the order they arrived. Rows of one gadget with
equal scores therefore keep the host's order, and behind a prefix the
gadget's own order reaches the screen. A batch that replaces a gadget's
rows, such as a refresh, keeps the place of the batch it replaces. A
gadget whose rows an empty batch removed arrives behind the others when it
sends rows again.

Without a prefix, one difference to the host's order remains. A catalog
row and a query row of the same gadget with equal scores go by batch, not
by entry id, so the catalog row comes first.

### The inline view

Every gadget's answer can offer an inline view, but only one shows. The
host collects the offers of a search in an `InlinePool` and picks a winner
after each answer (`InlinePool::winner`). The highest score wins, then a
gadget that ships with the app, then the lower gadget id. The host sends
`Inline` only when the winner changes.

The host refuses a view whose tree fails its checks. The gadget then
offers nothing, and the launcher gets a `Note` for its footer instead. The
notes are limited to one per gadget every 2 seconds (`NOTE_WINDOW`), so a
refused view doesn't flood the footer while the user types.

While the user types, the launcher keeps the previous search's card,
marked stale. It drops the card only when the new search says something
about its inline view. So every search sends one definitive `Inline`. When
none has gone out by the time the gadgets allowed to offer a view have
answered, `finish_inline` sends `Inline(None)`. And when a gadget stops
while its card is on screen, `withdraw_inline` takes its offer out and
sends the next winner.

### When rows are out of date

The rows on screen come from sources. Each gadget that answered the query
is one source, and the catalogs of all gadgets together are one more. A
source's rows can become out of date while the user looks at them. The
host then asks that one source again for the same query and sends the
answer as `Refreshed`, and the launcher replaces the source's rows with
it.

A gadget makes its own rows out of date with the `rerun-query` effect. An
effect is a request to the host, such as opening Settings or closing the
launcher, that a gadget returns when it handles an event. It asks for a
rerun when, for example, a lookup it started has finished. The host then
runs that gadget's search again. An answer without any rows leaves the
gadget's rows as they are, and an empty list of rows removes them.

A published catalog makes the catalog rows out of date, so the gadget asks
for nothing. The host matches every catalog against the query again. A
search behind a prefix and an empty query match no catalog, so a publish
changes nothing on screen then.

`search/refresh.rs` keeps the refreshes from flooding the launcher:

- A source is asked at most once every 250 ms (`REFRESH_WINDOW`). An ask
  inside that window runs once, when the window ends.
- While a source answers a keystroke, its refresh waits, because the
  keystroke's batch is newer.
- A refresh of a search the user has typed past is dropped.

A refresh can change the row under the user's selection. The launcher
then refuses to run that row for 400 ms (`CHANGE_DELAY`) and shows
"Changed, press again" in its footer. A key press that quick was meant for
the row that was there before. Once the user types, moves the selection or
points at another row, the launcher runs the row at once.

### A gadget that is busy

A gadget answers one call at a time. A search that waits behind a
long call holds a thread of the blocking pool for as long as it waits. So
the bridge skips the search in two cases:

- One of the gadget's calls has run for more than 500 ms
  (`BusyTimes::skip_search` in `bridge/mod.rs`).
- The gadget is still starting.

A skipped search answers nothing, and the bridge notes that it owes one.
When the busy call or the start ends, the bridge asks the host for a
refresh, just as a gadget can. The gadget then answers the query on
screen.

Shorter calls are waited for, so searches can pile up behind one. The
instance then skips every search that a newer one has overtaken
(`newest_search` in the runtime's `instance.rs`). The order that counts is
the host's. Each call carries a `SearchOrder` with its generation and a
sequence number, so a late call of an older search is the one that gets
skipped.

### Older searches

The host never cancels a search. A gadget's call can't be stopped halfway
without losing the gadget: a call that the host stops poisons the
component's store and ends the instance (ADR 111). So an older search runs
to its end, and the newer one keeps its rows apart by generation.

`CurrentSearch` drops its rows and its inline view for their old
generation. Its batches don't reach the launcher either. When the next search
starts, the launcher drops the old search's handle, and the old sink
refuses every message from then on. The host also forgets the old search,
so a later refresh can't reach it.

A closed sink doesn't stop the host's search. It still collects every
gadget's answer before it ends.

## Running an action

A row carries its actions in a few action slots, such as primary, copy or
open settings. When the user runs one, the launcher sends the row's
address and the action slot. The address is the gadget id and the row's
entry id.

`GadgetHost::execute` looks the row up in the entry store and takes the
command in that action slot. When the store doesn't hold the row, nothing
runs. That can happen when a refresh takes the row away just before the
key press, so the gadget's console only gets a `debug` line. An action slot
without an action runs nothing either, but it's logged as an error, since
the launcher should only offer filled slots. In both cases the launcher
hears that nothing ran and why.

The host records the use for frecency before the command runs, so a use
counts even when the action fails. Opening a row's settings inspects the
row rather than using it, so it isn't recorded.

The command then goes to the gadget's `execute`. The gadget
gets it as an `action` event on its lane, in a call of its own. The
gadget answers with effects, such as `open-view`, and the host carries out
its own share of them, such as opening Settings. The launcher gets one
answer: keep open, dismiss, open a view, or that nothing ran, as the entry is
gone or has no action in that slot. A `fail` is the action's failure, and the
launcher gets it as an error with the gadget's text, as it does when the call
itself failed.

Every call that the user started ends in `EffectHandler::finish`, in
`effects.rs` of `torchsnap-gadget-host`: the action of a row or of the inline
view, the press of a shortcut and an action of a settings page. It carries out
the effects and writes one warning when the call failed, with what the user
asked for and the reason. A failure is therefore in the log also when the
launcher has closed, or when the gadget was off and never got the call.

Other calls have nobody who waits for them, such as a timer tick or the end of
a request that an action started. `EffectHandler::apply` takes their effects.
It carries out what concerns the gadget as a whole, such as `rerun-query`. When
the call descends from something the user did in the last 30 minutes, the gadget
may also dismiss the launcher or show a failure in its footer. These two reach
the launcher through `ShellServices::ask_launcher`, and it does them only while
it is on screen and the user has done nothing since.

A message can also come too late for anybody to see it: the launcher is
hidden, the user has typed on, or the view that sent it is closed. The code
that drops the message then writes a warning with its text. In the app,
`services/unseen_messages.rs` does that for the launcher and the settings
pages. In the runtime and the host it is `record_dropped` in
`dropped_effects.rs` of `torchsnap-gadget-runtime`, which writes one warning per
kind of effect that one call lost, with the count and, for a `fail`, what the
first one said.

### Opening, copying, app commands and system actions

Some calls of a gadget act on the user's desktop: it opens a URL or a
path, reveals a path, writes to the clipboard, runs an app command, starts
a system action or opens an application or a settings pane. An app
command is something Torchsnap does when a gadget asks, such as `quit` or
`open-settings`, and the bundled Torchsnap Commands gadget builds its entries
from them. The `app-commands` interface in
`gadgets/gadget-sdk/wit/deps/host/host.wit` lists them all.

A gadget may run only the commands its manifest names under
`[permissions] app-commands`. The interface gate asks whether the manifest
names any, and `AppCommandsCap` checks the name on every call.

A system action is something the computer does, such as going to sleep or
emptying the trash. The `system-actions` interface names them, and a gadget
may start those its manifest names under `[permissions] system-actions`,
which `SystemActionsCap` checks on every start. The interface's `available`
lists what this computer offers, whatever the manifest grants.

The system may ask the user for consent before it acts, so a start returns at
once with a request, as an HTTP fetch does, and the outcome arrives as a
`completed` event. Turning the gadget off drops the wait, not the action,
which the system may still carry out. The host runs each action on a thread
of its own, so quitting Torchsnap doesn't wait for one. While an action runs,
a second start of it by the same gadget fails with `busy`.

Each of these calls also has to follow a user action. The gadget's call
carries the stamp of the key press or click that caused it, and so do the
results of its HTTP requests, commands and system actions. The call works
only while that stamp is at most 30 seconds old
(`UserStamp::ACTIVATION_WINDOW`), which `GadgetState::require_user_action`
checks in the host imports.

Without a recent stamp the call fails with `denied`, and the gadget's console
gets a warning. A timer, a sleep, a setting change and a copy have no
stamp, so a gadget can't open browser tabs or quit Torchsnap while nobody uses it (ADR 169).

### Dark mode

A gadget can read whether the computer is in dark mode and turn it on or off.
Its manifest asks for both with `[permissions] dark-mode = true`, and the
interface is called `dark-mode`.

Reading asks the system on each call and returns the answer at once. A change
is a request, as a system action is, because the system may ask the user for
consent first. While a change runs, `DarkModeCap` refuses a second one of the
same gadget with `busy`.

> [!NOTE]
> Setting dark mode is the exception to the 30 seconds above. It needs the
> permission but no user action, so a gadget can switch by the time of day
> (ADR 179).

### Pictures

A gadget can read what a picture's file says and write the picture in another
format or a smaller size. It holds the picture as a blob and needs no
permission for this, and the interface is called `images`.

`info` answers within the call, as it reads the header of the file and decodes
no pixels. A transformation can take seconds, so it is a request. It runs on
the image pool that also decodes the pictures of views, which keeps it off the
gadget's lane.

A turn-off of the gadget ends the wait for a transformation. A job that no
thread has taken never runs. A running one stops before its next step, but a
decode or an encode that has begun runs to its end (ADR 204).

### Applications and settings panes

A gadget can list the applications and the pages of the system settings, the
two kinds of launchable, and open one of them. Its manifest names the kinds
under `[permissions] launchables`, and the interface is called `launchables`.
`LaunchablesCap` checks the kind on every call.

A list is a request, as a system action is. Each one reads the system again,
and one gadget can have one list of each kind under way. The answer comes
before the icons are drawn. A row shows a glyph until its picture is there,
and each picture that arrives has the host match the catalog the gadget
published again (ADR 180).

The gadget gets no system name to act on. Each entry has an `id`, a hash of
the system's name for it, and a reference for its icon. `PlatformLaunchables`
in `torchsnap-app` remembers what stands behind the ids and references of the
last list of each kind, and refuses any other.

Opening follows a user action, like the calls above.

## Setting changes

A setting change reaches a gadget only after the settings store announces
it. Writing a value alone tells nobody, which keeps the defaults written
at startup quiet. Most changes come from the app's settings model. It
collects the user's changes, writes them in batches and has the store
announce each key.

### From the store to the slot

`spawn_settings_dispatch` in `settings_dispatch.rs` listens to the
announcements on a thread of its own and applies them in order. It hands
each key to three stages:

1. The `SettingsNotifier` feeds the `SettingsWatch` channels of the parts
   outside the gadgets, such as frecency and the control server.
2. `GadgetHost::queue_setting_change` queues the key's change in its
   gadget's slot. The blocking pool applies it, so a slow start or stop of
   one gadget doesn't delay the changes after it.
3. The shortcut reactor hears about the key when it's one the reactor
   watches. "Global shortcuts" below explains which keys those are.

Each stage catches its own panic, so a panic in one stage doesn't keep the
next from hearing about the key. When the thread falls so far behind that
the channel drops announcements, it applies the current value of every key
in the store instead.

`route_setting_key` turns a key into a gadget id and a `SlotChange`. The
key `enabled.<id>` becomes `SlotChange::Enabled`. A key
`gadgets.<id>.<key>` becomes `SlotChange::Setting` with the key relative
to the gadget. The id ends at the first dot, so a gadget's own key may
contain dots. Every other key belongs to no gadget.

### The slot's queue

The queue of a slot is a `CoalescingDispatcher`. It holds changes such as
the start at launch, the switch or a gadget's own setting. Changes that pile
up while the slot applies an earlier one collapse to the latest value per
key, and different keys keep their order. A burst of writes to one key then
reaches the gadget once, with the final value.

Several callers hand changes to a slot, such as the start at launch or
the dispatch thread. These two only queue the change and leave the rest to
the blocking pool. A Retry applies the queue on its own thread, as it waits
for the result. Whichever caller starts draining the queue applies every
change in it, the others' too. The others return at once. One drain
applies one change at a time, so a gadget never sees a setting change while
its start or stop still runs.

The slot catches a panic per change and logs it. Without that, the
queue's drain flag would stay set, and the gadget would never hear of a
change again.

A running gadget gets a setting change as a `setting-changed` event on its
lane. The bridge queues the event and returns without waiting for the
gadget.

The slot drops a change for a gadget that doesn't run, because a gadget
reads its settings when it starts. A change that lands during the start
isn't lost: it waits in the queue and arrives once the gadget runs.

## Global shortcuts

Gadgets can declare global shortcuts, and the user can change each
shortcut's key combination in Settings. The combinations are settings,
which is why the shortcut reactor listens to the settings dispatch.

The reactor (`run_shortcut_reactor`) waits for a signal and then registers
every shortcut again. The dispatch signals it when a watched key changes:
the launcher's own shortcut, a gadget's switch or one of a gadget's
shortcut keys. Only an active gadget's shortcuts count, so three more things
signal it: a switch the slot applied, a failed start and a crash that turns a
gadget off. Signals that arrive during a round fold into one more round.

A round (`register_all_shortcuts`) plans before it touches anything:

1. It lists the launcher's shortcut first, then the shortcuts of every
   active gadget. The order decides who wins a collision.
2. `plan_shortcuts` checks each request on its own. A combination that is
   missing, doesn't parse or is already taken becomes a problem for that
   shortcut only.
3. The accepted shortcuts go to `ShellServices::register_shortcuts`. A
   combination the system refuses comes back as a problem for that
   shortcut.
4. The new problems replace the old ones, and Settings shows each one next
   to its shortcut.

Sometimes the registration doesn't come back at all, for example when the
thread that registers doesn't answer in time. Then nobody knows which
shortcuts the system holds. Shortcuts that didn't change since the last
answered round keep their state, and changed ones show the failure. The
reactor then tries once more.

On Linux the app registers no shortcuts. There a keyboard shortcut of the
desktop runs `torchsnap --trigger <gadget id>/<shortcut id>`, and
`GadgetHost::trigger_shortcut` does what a key press does: it looks for the
shortcut among the active gadgets and hands it to `dispatch_shortcut`.

No launcher is open when a shortcut runs, so nobody waits for its answer. When
the gadget asks for a view, the host shows the launcher on it. A failure,
which is an error of the call or a `fail` of the gadget, goes to the
log.

## Settings page calls

A gadget's settings page can show rows the gadget computes, the `stats`
items. It can also show buttons that run something in the gadget, the
`action` items. Both reach the gadget outside of any search.

Settings calls `GadgetHost::stats` or `GadgetHost::settings_action` on the
blocking pool. It gives the call 10 seconds (`MESSAGE_TIMEOUT` in the
app's `models/gadgets.rs`). After that the item shows "The gadget did not
answer in time". The host refuses the call when the gadget isn't active.

A gadget answers `stats` from its `stats` export, which the bridge
calls on the lane. The host checks every stats tree as a display-only tree
before Settings sees it.

A settings action reaches a gadget as a `settings-action` event on its
lane, in a call of its own that carries the stamp of the click. Its effects
end in `EffectHandler::finish`, as those of a row's action do. The first
`fail` is the action's failure, and the page shows the gadget's text
alone. When the call itself failed, the page says what did not work and why,
such as "Could not run the action: the database is locked".

## Watching the clipboard

The host can tell gadgets of each copy the user makes. This section follows one
copy from the system's clipboard to the gadgets that want it.

A gadget with `clipboard-watch = true` under `[permissions]` asks for copies
by listing `clipboard` among its subscriptions, next to its timers. The host
keeps what runs for that list in a `SubscriptionSet`. It subscribes when the
entry appears, and ends the subscription when the entry leaves the list or
the gadget is turned off.

`ClipboardWatchService` in `torchsnap-gadget-services` keeps one watch of the
system's clipboard for all its subscribers, the gadgets that asked to hear of
copies. It asks for the watch through `SystemServices::watch_clipboard`, which the
app implements over `torchsnap-platform`.

The first subscription opens the watch, and the end of the last one closes it.
Both can block, so they run on the blocking pool. If the watch can't start, each
subscriber gets a note in Settings that says why, and the next subscription
tries again.

For each copy, the service tells every subscriber, and the gadget's lane
queues a `clipboard-changed` event. The event itself is empty. While the
gadget handles it, it takes the copy with `take-change` and gets each format
as a blob. The blobs share their bytes with the queue, so nothing is copied.

Each copy goes into one queue, so the host holds it once, however many
gadgets need it. Two kinds of copy stay out: those an app marked as secret,
and those Torchsnap or a gadget wrote with the mark `own_write`. A copy waits
until every gadget that was subscribed when it arrived is done with it. That
is the case when:

- the gadget has taken the copy,
- the call that got its event has returned, or
- the gadget's subscription has ended.

The second case is why a gadget that ignores its event leaves nothing behind.
After the call, `GuestTarget::update` tells the service the number of the
newest copy the call had an event for, and the service drops the gadget's
claim on all copies up to it (`settle`). A copy that arrived during the call
has a higher number, so it waits for its own event.

A busy gadget must not let waiting copies fill the memory, so together they hold
at most 512 MiB. Past that the oldest one goes, and the log names the gadgets
that miss it.

> [!IMPORTANT]
> Turning a gadget off must not wait for a copy that is being delivered. Before
> you change the service, read the comment on `ClipboardWatchService`. It says
> what may happen under which lock.

## Further reading

- The module comment of `search/refresh.rs` explains the refresh rules in
  more detail.
- [crates/torchsnap-gadget-runtime/README.md](../crates/torchsnap-gadget-runtime/README.md)
  covers the bridge, the lane and the limits of a gadget's calls.
- [Search](https://docs.torchsnap.app/development/search/) and
  [Exports](https://docs.torchsnap.app/development/interfaces/exports/) on
  docs.torchsnap.app describe what a gadget author sees of these rules.
- "The log file" in [development.md](development.md#the-log-file) covers
  how the host and gadgets log.
