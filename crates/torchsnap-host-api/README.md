# torchsnap-host-api

The contract between Torchsnap's host and its gadgets. A gadget (native or
WASM) implements `Gadget`. The program that embeds the host implements
`HostServices`. Everything that crosses between them is defined here.

## How it works

- `gadget_contract`: the `Gadget` trait with its supertrait `ErasedSearch`,
  the gadget's metadata and shortcuts, and the sink a gadget reports effects
  through.
- `commands`: the entries a search returns (`CatalogEntry`, `Action`,
  `EntryActions`, `NativeOutcome`) and how a search scores them.
- `sinks`, `entry_store` and `inline_pool`: `ResultSink` takes the results
  of one search. `EntryStore` holds the scored entries of the latest search,
  so `execute` can look an entry up by its source and id, and drops inserts
  of an older search. `InlinePool` keeps the latest inline offer of every
  gadget and picks the winner.
- `views`: the sessions of a view a gadget shows. The host mints a
  `SessionId`, the gadget's lane opens the view and feeds it the user's
  events, and every finished call comes back as a `ViewMessage`. `native`
  runs a view written in Rust (`ViewHost`).
- `host`: `HostServices`, what the host needs from the embedding program
  (the app's directories, opening URLs and paths, the clipboard, windows,
  global shortcuts) and the `HostError` it answers with.
- `shortcuts`: the host decides which global shortcuts it can register
  before it touches the operating system, checks each one on its own and
  keeps the problems per settings key for the settings UI.
- `frecency`: `FrecencyStore` keeps how often and how recently an entry was
  chosen in a SQLite database. `GadgetFrecency` binds it to one gadget.
- `gadget_status`: the notes the settings UI shows about a gadget
  (`EnableFailures`, `CrashNotes`, `ProblemNotes`, `HostNotes`).
- `gadget_name`: the rule a gadget's display name must pass, so no name
  passes for "Torchsnap", for a bundled gadget or for another installed one.
- `user_stamp`: the stamp of a user interaction, which a call a gadget runs
  for the user and the requests that call starts carry.

The `test-support` feature adds `host::testing::RecordingHost`, the notes
view of `views::native::testing`, `FrecencyStore::for_tests`,
`gadget_status::notes_of` and `QueuedEvent::into_ui`, for the tests of
crates that depend on this one. Only dev-dependencies enable it.

## Getting started

1. Implement `Gadget` for a gadget and `Search` for what it searches.

   ```rust
   pub trait Gadget: ErasedSearch {
       // ...
   }
   ```

2. Implement `HostServices` in the embedding program, and call the host
   with it. `torchsnap-app` does this over `torchsnap-platform`.

3. Test against `RecordingHost` instead of a real program.

   ```rust
   let host = RecordingHost::rooted_at(dir.path());
   ```
