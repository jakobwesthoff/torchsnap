# torchsnap-gadget-services

What Torchsnap's host gives a gadget, one module per job:

- `host_api`: the contract between the host and its gadgets.
- `gadget_source`: where a gadget's files come from and how its paths and
  command arguments are checked, without the WASM engine.
- `caps`: the capabilities of a gadget, what it may open, fetch, read, run
  and store.
- `images`: the decode pool, the icon cache and the icons of installed
  applications.
- `network`: an HTTP client that guards where a request may go, and the
  website metadata service that gadgets share.

The `test-support` feature adds the test seams of every module (listed in
each section below) for the tests of crates that depend on this one. Only
dev-dependencies enable it.

## The contract: `host_api`

A gadget (native or WASM) implements `Gadget`. The program that embeds the
host implements `HostServices`. Everything that crosses between them is
defined here.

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
`gadget_status::notes_of` and `QueuedEvent::into_ui`.

## Gadget sources: `gadget_source`

A gadget loads from one of two backing stores. `DirectorySource` reads a
plain directory, which development uses to avoid zipping on every change.
`ArchiveSource` reads a `.torchsnap` zip archive, which production uses.
Both implement `GadgetSource`: the parsed manifest and the bytes of any file
of the gadget. The rest of the host does not care which one loaded a gadget.
`GadgetSourceKind` records where the gadget came from, so the UI can badge it
and decide whether it can be uninstalled. `source_registry` maps gadget ids to
their sources for the asset requests.

`discovery` lists the search roots and the gadget entries below them. The
system root holds the bundled gadgets, the dev root is the `gadgets/`
directory of the checkout in debug builds, and the user root is
`<app_data_dir>/gadgets/`. Within a root an archive shadows a directory with
the same stem.

`path_safety` answers "is this candidate path inside this root?". It
canonicalizes the deepest existing ancestor, so a symlink cannot lead out,
and it rejects a dangling link. `argv_matcher` is the security-critical core
of the `command` capability: it compiles the `[[permissions.command]]` rules
of a manifest and finds the single rule that accepts an observed binary and
argument list.

The `test-support` feature adds `test_helpers`: manifest TOML and
`.torchsnap` archive builders.

## Capabilities: `caps`

Each capability is a type that holds both its implementation and its
permission rules, so permission checking happens inside it and a caller never
pre-checks.

`ProvisionedCaps` bundles the capabilities of one gadget instance. A field is
`Some` when the gadget asked for the capability and `None` when it did not,
and the accessors (`caps.http()`, `caps.opener()` and so on) panic with a clear
message on an absent one, since the host provisions every capability a
gadget requests.

The capabilities are `OpenerCap` (URLs and paths), `HttpCap`, `FilesystemCap`
(read-only), `CommandCap`, `ClipboardCap`, `SqlStorageCap`,
`WebsiteMetadataCap`, `IconCacheCap`, `SettingsCap`, `FrecencyCap` and
`PathResolverCap`. The permission tables come from the manifest: a
`CapRequest` carries the manifest crate's own `OpenerPermissionsDef`,
`HttpPermissionsDef`, `FsPermissionsDef` and `CommandPermissionDef` rules,
and the capability builds from them as they are. `SqlStorageConfig` is the
one request type of its own, since it holds the migration files' contents
where the manifest names their paths.

`FilesystemCap` expands the `${...}` substitution variables of its patterns,
compiles them into a glob set and matches the canonical path of a request, so
a symlink that leads out of the allowed locations is refused. With
`with_file_picker` the cap also lets a gadget ask the user for one file
(`start_pick`): the host's file panel opens through `HostServices::pick_file`,
the extension of the choice is checked, and the gadget gets a reader for
exactly that file. One panel per gadget stays marked as open until the user
answers it, whether or not the gadget still waits. `CommandCap`
matches the requested binary and argument list against the compiled rules of
the manifest (`gadget_source::argv_matcher`), runs the process with a
minimal environment and enforces its timeout and output cap. The blocking
calls run inside `tokio::task::block_in_place`, so one gadget's call does
not stop the others.

Each capability's error has a `guest_message()`, the text a gadget reads.
The mapping of these errors to the WIT errors of a gadget lives in
`torchsnap-gadget-runtime`'s WASM host (`runtime/host/`).

The `test-support` feature adds `FilesystemCap::below_root`, which reads below
a test root, `CommandCap::with_search_path`, which gives the command cap a
search path of a test, and a few more constructors the host's tests use.

## Pictures: `images`

Pictures that a gadget or a website supplied are decoded by code that can
run for a very long time on a hostile input, and a thread cannot be
interrupted. `image_pool::ImagePool` runs these jobs on threads of its own,
so a decode that never ends holds one of few threads and no thread that a
gadget call needs. Each source of pictures gets a share of the pool: places
for its running jobs (two for a gadget, one for a website) and a short
queue. A job that runs far longer than any picture needs counts as hung, and
the pool starts another thread in its place, up to `MAX_HUNG` such threads.
A gadget whose places all hold hung jobs loses its queue, and its card says
so through the `Pictures` host note of `host_api`.

`icons::IconCache` is a disk cache of processed icons. Each gadget scopes its
icons under its own subdirectory, files are sharded by the first two hex
characters of the key and a source modification time marks an icon stale.
`process_icon` is the one place that resizes an icon and encodes it as WebP.
`AppIconResolver` turns a bundle identifier into the path of a cached icon.
It asks the cache's `AppLookup` where the application lives and what its
icon looks like. The embedding application implements `AppLookup` over the
operating system, so this crate contains no platform code.

The `test-support` feature adds `ImagePool::mark_job` and `running_ids`, for
tests of a hang.

## The network: `network`

`Http` hides `reqwest` behind a synchronous API. It bridges to the async
client through the process runtime of `torchsnap-base`, because
`reqwest::blocking` panics inside a tokio runtime, where the host calls it.
A response wraps a live stream: `read_chunk` hands out the body piece by
piece, so a caller can stop early, and `bytes`, `text` and `json` read it to
the end. The types in its API are owned primitives (`u16`, `String`,
`Vec<u8>`) so that they map onto the WIT records of the WASM host.

`destination` decides which addresses count as private (`is_private`) and
supplies a DNS resolver for `reqwest` (`GuardedResolver`) that hands the
connector only the public answers for a name. `reqwest` connects to exactly
the addresses its resolver returns, so the check holds for the address the
connection goes to, also when a name answers differently from one lookup to
the next. A literal IP in a URL never reaches a resolver, so callers check
literals with `is_private`.

`website_metadata::WebsiteMetadataService` fetches, caches and serves the
title, description and favicon of a website. `lookup(domain, mode)` has two
modes. `LookupMode::Blocking` waits for an answer, and `LookupMode::CacheOnly`
answers from the caches or returns `Pending` and fetches nothing. Page
metadata is cached in SQLite with a configurable TTL, favicons as files
(`FaviconStore`), and a domain that cannot be reached is remembered in
memory for 30 minutes.

The `test-support` feature adds the builders that point the service at a test
server (`with_url_builder`, `with_favicon_store`) and a `Debug` for
`LookupResult`.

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

4. Open a gadget archive and read the manifest and a file.

   ```rust
   let source = ArchiveSource::open(path)?;
   ```

5. Build an archive for a test, with a manifest of your own.

   ```rust
   use torchsnap_gadget_services::gadget_source::test_helpers::archive_with_manifest;
   ```

6. Check a path a gadget names against its root before touching it, with
   `gadget_source::path_safety`.

7. Build a capability from the manifest's rules and the paths of the
   gadget, call it, and show a failure to the gadget with its guest
   message. A refusal comes back as the capability's own error.

   ```rust
   let cap = FilesystemCap::new(&["${xdg-config}/*.dat".into()], &ctx)?;
   let bytes = cap.read_file(path, false)?;
   let text = error.guest_message();
   ```

8. Use the pool of the process for decode jobs. `ImagePool::new(threads)`
   builds one of its own for a test.

   ```rust
   let pool = ImagePool::shared();
   ```

9. Build the icon cache over a directory and hand it the platform's
   answers, then resolve the icon of an application for a gadget.

   ```rust
   let cache = IconCache::new(cache_dir.join("icons")).with_app_lookup(app_lookup);
   let resolver = AppIconResolver::new(Arc::new(cache));
   let path = resolver.resolve("test-gadget", "com.apple.finder");
   ```

10. Build an HTTP client, as the HTTP capability does. The grant of a
    gadget limits its redirects and its addresses.

    ```rust
    let mut builder = Http::builder()
        .accept_invalid_certs(accept_invalid_certs)
        .redirect_check(Arc::new(hop_check(&settings.grant)));
    ```

11. Start the website metadata service once, with the settings notifier
    that carries the TTL.

    ```rust
    let metadata_service = Arc::new(
        WebsiteMetadataService::new(cache_dir.join("website-metadata"), &notifier, ttl_days)?,
    );
    metadata_service.start_retention(&RecurringWork::system());
    ```
