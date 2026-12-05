# torchsnap-settings

The settings of Torchsnap: the key-value store behind `settings.json`, the
table of the host's typed keys, the notifier that tells subsystems about a
change, and the console's start from its setting.

## How it works

`FileSettingsStore` reads and writes one flat JSON object. Its keys are
dotted names such as `control_channel.enabled` or `gadgets.<id>.<key>`.
`SettingsStore` is the trait the rest of the host takes, so a test can hand
in another store.

`keys` is the one table of the host's own keys. A key implements
`SettingKey`: its name, its value type and the value it has while unset. A
missing key reads as its default, and so does a value of the wrong type,
which `read` reports so the caller can log it. Gadget keys
(`gadgets.<id>.*`, `enabled.<id>`) are not in the table and are read and
written raw.

`SettingsNotifier` keeps one `tokio::sync::watch` channel per full key. A
caller that changed a setting reads the new value and calls `notify`.
Subsystems such as the control server watch their key and follow it.
`CoalescingDispatcher` serializes the change dispatch of one gadget and
keeps only the latest value of a key that changed several times while a
callback ran.

`console_start` builds the console collector from the stored
`dev_console.enabled` and keeps it in step with the setting.

The `test-support` feature adds `memory::MemorySettings`, a store in
memory that counts saves and can be told to fail one. Only
dev-dependencies enable it.

## Getting started

1. Open the store. A damaged file can be recovered with
   `FileSettingsStore::open_or_recover`.

   ```rust
   FileSettingsStore::open(path).map(|store| (store, None))
   ```

2. Watch a key and react when it changes.

   ```rust
   let enabled_watch: SettingsWatch<bool> =
       notifier.watch_with_initial("control_channel.enabled", Value::from(initial_enabled));
   ```

3. Add a key of the host by adding it to the table in `keys.rs`, with its
   name, its type and its default.
